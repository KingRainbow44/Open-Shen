//! A big world and one dungeon scene from the real plugins, players entering through the handshake.

use std::sync::Arc;
use std::time::Duration;

use open_shen_ecs::persist::{WorldRole, needs_save, snapshot};
use open_shen_ecs::prelude::*;
use open_shen_lua::mlua::{Table, Value};
use open_shen_lua::{LuaError, SandboxSpec, ScriptCache, Vm, VmLimits, host};
use open_shen_proto::Command;
use open_shen_proto::game::{
    DungeonCandidateTeamInfoNotify, EnterSceneDoneReq, EnterSceneDoneRsp, EnterSceneReadyReq,
    EnterSceneReadyRsp, PostEnterSceneReq, PostEnterSceneRsp, SceneAvatarInfo, SceneInitFinishReq,
    SceneInitFinishRsp,
};
use open_shen_resources::{
    AbilityTables, AvatarSkillDepotRow, AvatarSkillRow, AvatarTables, BuffRow, ConstValueRow,
    ConstValues, DropTables, DungeonChallengeRow, DungeonLevelEntityRow, DungeonPassCond,
    DungeonPassRow, DungeonRow, DungeonTables, GadgetTables, ItemTables, LevelEntity, MonsterRow,
    MonsterTables, MultiTable, NpcTables, PinballLevelRow, ResourcePack, ScenePoint,
    ScenePointKind, ScenePoints, SceneRow, SceneTables, SceneTagRow, ServerBuffType,
    Table as ResourceTable, WeaponTables,
};
use open_shen_types::{
    AvatarId, ClientSeq, DropId, DungeonId, ElementType, FightProp, GadgetId, GroupId, Guid,
    ItemId, LifeState, MonsterId, PointId, QuestId, SceneId, SceneType, SkillDepotId, SkillId, Uid,
    UnixMillis, Vec2, Vec3,
};
use open_shen_world_ability::set_server_global_value;
use open_shen_world_combat::{
    BuffId, DieInfo, FightProps, HpGuards, Life, refresh, set_life_state,
};
use open_shen_world_group::group::GroupOrigin;
use open_shen_world_group::load::{GroupLoadConfig, load_group};
use open_shen_world_group::scripts::{MemberLevels, load_scene_scripts};
use open_shen_world_group::{ScriptInputs, VmInstallers};
use open_shen_world_scene::aoi::{VisionLevel, VisionSpec, VisionTable};
use open_shen_world_scene::enter::{
    Arrival, ArrivalFrom, Entering, LoginEnter, LoginEnterKind, TransferDest, TransferReason,
    begin_arrival, begin_login_enter,
};
use open_shen_world_scene::ids::SceneTagId;
use open_shen_world_scene::scene::{SceneLayout, SceneLayouts, scene_entity};
use open_shen_world_scene::team::entities::TeamEntity;

use crate::revive::points::StoryRevive;
use crate::{
    CandidateTeamChanged, DungeonLeft, DungeonScene, DungeonSettled, DungeonStarted,
    DungeonStatueClaimed, EnterPlan, TowerEnterFailed, TowerTeamSetUp,
    enter::candidate::CandidateTeamStarted,
    enter::candidate::{CandidateMember, CandidateTeam, MemberState},
};

pub(crate) const OWNER: Uid = Uid(1);
pub(crate) const GUEST: Uid = Uid(2);
pub(crate) const BIG_WORLD: SceneId = SceneId(3);
pub(crate) const DUNGEON_SCENE: SceneId = SceneId(20007);
pub(crate) const SECOND_SCENE: SceneId = SceneId(20008);
pub(crate) const QUEST: QuestId = QuestId(99902);
/// Single player, passed by `QUEST`, five revives ten seconds apart, 20 s fail countdown.
pub(crate) const FIGHT: DungeonId = DungeonId(6);
/// Co-op, passed by `QUEST`, no revive, success countdown 10 s, `forbiddenRestart` set.
pub(crate) const DAILY: DungeonId = DungeonId(7);
/// A plot dungeon with a 60 s `InTime` beside `QUEST`.
pub(crate) const PLOT: DungeonId = DungeonId(8);
/// A dynamic level trial avatar dungeon passed by `QUEST`, one revive.
pub(crate) const TRIAL: DungeonId = DungeonId(9);
/// Co-op from level 10, passed by `QUEST`, three revives.
pub(crate) const COOP: DungeonId = DungeonId(10);
/// Co-op, and a candidate team of two at most.
pub(crate) const CHESS: DungeonId = DungeonId(11);
/// A tower level in `DUNGEON_SCENE`, passed by `QUEST`.
pub(crate) const TOWER: DungeonId = DungeonId(12);
/// The next tower level, in its own scene `SECOND_SCENE`, passed by `QUEST`.
pub(crate) const TOWER_NEXT: DungeonId = DungeonId(13);
/// A daily domain in `SECOND_SCENE` with a level revise of 46, passed by `QUEST`.
pub(crate) const REVISED: DungeonId = DungeonId(14);
/// A plot dungeon passed by `QUEST` whose `passJumpDungeon` is `REVISED`.
pub(crate) const JUMP: DungeonId = DungeonId(15);
/// As `JUMP`, a daily domain open to a team.
pub(crate) const TEAM_JUMP: DungeonId = DungeonId(16);
/// A foggy maze in `SECOND_SCENE` with `PLOT`'s pass rule.
pub(crate) const FOGGY: DungeonId = DungeonId(17);
/// As `FIGHT`, with `isBanDieOptionReviveAfterSettle`.
pub(crate) const BANNED: DungeonId = DungeonId(18);
/// Co-op: an invitee its activity check refuses is listed as invalid.
pub(crate) const HACHI_DUNGEON: DungeonId = DungeonId(19);
/// As `FIGHT`, an Imaginarium Theater act with `DUNGEON_FORBID_MP_ACTIVITY`.
pub(crate) const THEATER: DungeonId = DungeonId(20);
/// As `DAILY`, open to a team, with `DUNGEON_FORBID_MP_PLOT`.
pub(crate) const PLOT_FORBIDDEN: DungeonId = DungeonId(21);
/// As `FIGHT`, picking level config `LEVEL_SET` at weight 100 and the unknown 404 at 0.
pub(crate) const LEVELLED: DungeonId = DungeonId(22);
/// As `FIGHT` in `SECOND_SCENE`, with the Lower Difficulty offer.
pub(crate) const LOWERABLE: DungeonId = DungeonId(23);
/// The quest's bird pinball of level `PINBALL_LEVEL`.
pub(crate) const PINBALL: DungeonId = DungeonId(24);
pub(crate) const PINBALL_LEVEL: u32 = 1001;
/// Level configs `FIRE_LEVEL` then `WATER_LEVEL`.
pub(crate) const LEVEL_SET: u32 = 1000;
/// Level config `MONTHLY_LEVEL`.
pub(crate) const MONTHLY_SET: u32 = 2209;
pub(crate) const FIRE_LEVEL: &str = "LevelEntity_ElementAddHurt_Fire";
pub(crate) const WATER_LEVEL: &str = "LevelEntity_ElementAddHurt_Water";
pub(crate) const MONTHLY_LEVEL: &str = "LevelBuff_TowerBuff_FallingAttackUp";
/// `SECOND_SCENE`'s group: one `SLIME` at script level 1, config id 1.
pub(crate) const MONSTER_GROUP_ID: GroupId = GroupId(8);
pub(crate) const SLIME: MonsterId = MonsterId(20010101);
/// Team buffs that never run out, as 7.2's tower blessings.
pub(crate) const BLESSING: BuffId = BuffId(9_001);
pub(crate) const FEAST: BuffId = BuffId(9_002);
/// `DUNGEON_SCENE`'s default look, and the one a later phase takes on.
pub(crate) const FIRST_LOOK: SceneTagId = SceneTagId(1);
pub(crate) const LATER_LOOK: SceneTagId = SceneTagId(2);
/// Scene 3's dungeon entrance, its `tranPos` at (100, 0, 50) facing 90.
pub(crate) const ENTRANCE: PointId = PointId(10);
pub(crate) const ENTRANCE_TRAN_POS: Vec3 = Vec3::new(100.0, 0.0, 50.0);
pub(crate) const WAY_POINT: PointId = PointId(1);
pub(crate) const SLIP_POINT: PointId = PointId(2);
pub(crate) const SLIP_TRAN_POS: Vec3 = Vec3::new(20.0, 0.0, 20.0);
pub(crate) const LATER_WAY_POINT: PointId = PointId(3);
/// An entrance inside the dungeon, with an exit beside it.
pub(crate) const INNER_ENTRANCE: PointId = PointId(4);
pub(crate) const INNER_EXIT_POS: Vec3 = Vec3::new(90.0, 0.0, 91.0);
/// Where a quest's transmit set the revive, far off every point of the scene.
pub(crate) const STORY: StoryRevive = StoryRevive {
    pos: Vec3::new(600.0, 5.0, 600.0),
    rot: Vec3::new(0.0, 230.0, 0.0),
};
pub(crate) const SETTLE_GROUP_ID: GroupId = GroupId(7);
/// Out of view at arrival, and listed by `WAY_POINT` and `SLIP_POINT`.
pub(crate) const REFRESH_GROUP_ID: GroupId = GroupId(9);
/// The value `SETTLE_GROUP_ID` leaves on the teams as it loads.
pub(crate) const RUN_VALUE: &str = "SGV_Test_Run";
pub(crate) const ORIGINAL_RESIN: ItemId = ItemId(106);
pub(crate) const CONDENSED_RESIN: ItemId = ItemId(220_007);
/// `FIGHT` and `DAILY`'s statue drop, at 20 original resin for `FIGHT` and 40 for `DAILY`.
pub(crate) const STATUE_DROP: DropId = DropId(3001);
pub(crate) const FIRE_DEPOT: SkillDepotId = SkillDepotId(301);
pub(crate) const ICE_DEPOT: SkillDepotId = SkillDepotId(302);
pub(crate) const START: UnixMillis = UnixMillis(1_700_000_000_000);
pub(crate) const AVATAR_HP: f32 = 1000.0;

/// Group 7 records `settle <param1>`, `statue <param1>` and `slip <param1> <param2> <param3>`.
///
/// Its load sets `RUN_VALUE` on every team in the scene.
const SETTLE_GROUP: &str = r#"
variables = { { config_id = 1, name = "x", value = 0 } }
triggers = {
    { config_id = 1, name = "settle", event = EventType.EVENT_DUNGEON_SETTLE, source = "", action = "action_settle", trigger_count = 0 },
    { config_id = 2, name = "statue", event = EventType.EVENT_DUNGEON_REWARD_GET, source = "", action = "action_statue", trigger_count = 0 },
    { config_id = 3, name = "slip", event = EventType.EVENT_DUNGEON_AVATAR_SLIP_DIE, source = "", action = "action_slip", trigger_count = 0 },
    { config_id = 4, name = "load", event = EventType.EVENT_GROUP_LOAD, source = "", action = "action_load", trigger_count = 0 },
}
init_config = { suite = 1 }
suites = { { triggers = { "settle", "statue", "slip", "load" }, rand_weight = 100 } }
function action_load(context, evt) MarkTeams(context) end
function action_settle(context, evt) Record(context, "settle " .. evt.param1) end
function action_statue(context, evt) Record(context, "statue " .. evt.param1) end
function action_slip(context, evt)
    Record(context, "slip " .. evt.param1 .. " " .. evt.param2 .. " " .. evt.param3)
end
"#;

/// Group 9 records `refresh <suite>` on each refresh, and a next or random pick lands on suite 1.
const REFRESH_GROUP: &str = r#"
monsters = { { config_id = 1, monster_id = 20010101, pos = { x = 900, y = 0, z = 900 }, level = 1 } }
triggers = {
    { config_id = 1, name = "refresh", event = EventType.EVENT_GROUP_REFRESH, source = "", action = "action_refresh", trigger_count = 0 },
}
init_config = { suite = 1 }
suites = {
    { monsters = { 1 }, triggers = { "refresh" }, rand_weight = 100 },
    { monsters = { 1 }, triggers = { "refresh" }, rand_weight = 0 },
}
function action_refresh(context, evt) Record(context, "refresh " .. evt.param1) end
"#;

const MONSTER_GROUP: &str = "
monsters = { { config_id = 1, monster_id = 20010101, pos = { x = 10, y = 0, z = 10 }, level = 1 } }
init_config = { suite = 1 }
suites = { { monsters = { 1 }, rand_weight = 100 } }
";

const DUNGEON_BLOCK: &str = "
groups = {
    { id = 7, pos = { x = 10, y = 0, z = 10 } },
    { id = 9, pos = { x = 900, y = 0, z = 900 } },
}
";

const DUNGEON_SCRIPT: &str = "
scene_config = {
    begin_pos = { x = 0.0, z = 0.0 },
    size = { x = 1000.0, z = 1000.0 },
    vision_anchor = { x = 0.0, z = 0.0 }
}
blocks = { 1 }
block_rects = { { min = { x = 0.0, z = 0.0 }, max = { x = 1000.0, z = 1000.0 } } }
";

/// Probe lines and recorded event names, interleaved in delivery order.
#[derive(Resource, Debug, Default)]
pub(crate) struct Sequence(pub Vec<String>);

#[derive(Resource)]
pub(crate) struct Recorded<E: Send + Sync + 'static>(pub Vec<E>);

fn record<E: Event + Clone>(world: &mut World, event: &E) {
    if !world.contains_resource::<Recorded<E>>() {
        world.insert_resource(Recorded::<E>(Vec::new()));
    }

    world.resource_mut::<Recorded<E>>().0.push(event.clone());

    let name = std::any::type_name::<E>()
        .rsplit("::")
        .next()
        .unwrap_or_default();
    world.resource_mut::<Sequence>().0.push(name.to_owned());
}

const TEST_PLUGIN: Plugin = Plugin {
    name: "test-world-dungeon",
    api: 1,
    build: |r| {
        r.add(crate::PLUGIN);
        r.on_event(record::<DungeonSettled>);
        r.on_event(record::<DungeonStarted>);
        r.on_event(record::<DungeonLeft>);
        r.on_event(record::<DungeonStatueClaimed>);
        r.on_event(record::<CandidateTeamStarted>);
        r.on_event(record::<TowerEnterFailed>);
        r.on_event(record::<TowerTeamSetUp>);
        r.on_event(team_info);
        r.on_event(field_tower_team);
    },
};

/// The seam's quest team lock, so a tower team change reaches the field.
fn field_tower_team(world: &mut World, set_up: &TowerTeamSetUp) {
    let index = world.resource::<GuidIndex>();
    let avatars: Vec<Entity> = set_up
        .guids
        .iter()
        .filter_map(|guid| index.get(*guid))
        .collect();
    let player = world.resource::<PlayerIndex>().get(set_up.uid);

    if let (Some(player), Some(&current)) = (player, avatars.first()) {
        crate::tower::field_team(world, player).unwrap();
        world
            .entity_mut(player)
            .insert(ActiveTeam { avatars, current });
    }
}

/// The seam's info notify, so tests can see where it lands among the team's packets.
fn team_info(world: &mut World, _: &CandidateTeamChanged) {
    let notify = DungeonCandidateTeamInfoNotify::default();
    send(world, Recipient::Players(Vec::new()), notify);
}

fn install_probes(vm: &mut Vm) -> Result<(), LuaError> {
    let record = vm
        .lua()
        .create_function(|_, (context, tag): (Table, String)| {
            let group: u32 = context.get("group_id")?;
            host(&context, |world: &mut World| {
                world
                    .resource_mut::<Sequence>()
                    .0
                    .push(format!("{group} {tag}"));
            })
        })
        .map_err(|error| LuaError::Runtime { path: "probe".into(), message: error.to_string() })?;
    vm.install_global("Record", Value::Function(record))?;

    let mark_teams = vm
        .lua()
        .create_function(|_, context: Table| host(&context, mark_teams))
        .map_err(|error| LuaError::Runtime { path: "probe".into(), message: error.to_string() })?;
    vm.install_global("MarkTeams", Value::Function(mark_teams))
}

fn mark_teams(world: &mut World) {
    let teams: Vec<Entity> = world
        .query_filtered::<Entity, With<TeamEntity>>()
        .iter(world)
        .collect();
    for team in teams {
        set_server_global_value(world, team, RUN_VALUE, 1.0);
    }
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

fn point(kind: ScenePointKind, tran_pos: Vec3) -> ScenePoint {
    ScenePoint {
        kind,
        tran_pos,
        tran_rot: Vec3::new(0.0, 90.0, 0.0),
        ..ScenePoint::default()
    }
}

fn scene_tables(dungeon_subtype: &str) -> SceneTables {
    let scenes = vec![
        SceneRow {
            id: BIG_WORLD,
            scene_type: SceneType::World,
            ..SceneRow::default()
        },
        SceneRow {
            id: DUNGEON_SCENE,
            scene_type: SceneType::Dungeon,
            subtype: dungeon_subtype.into(),
            ..SceneRow::default()
        },
        SceneRow {
            id: SECOND_SCENE,
            scene_type: SceneType::Dungeon,
            ..SceneRow::default()
        },
    ];
    let entrance = point(ScenePointKind::DungeonEntry, ENTRANCE_TRAN_POS);
    let world_points = ScenePoints { points: [(ENTRANCE, entrance)].into() };
    let refreshing = |kind, tran_pos| ScenePoint {
        group_ids: vec![REFRESH_GROUP_ID],
        ..point(kind, tran_pos)
    };

    let inner_exit = ScenePoint {
        entry_point_id: INNER_ENTRANCE,
        ..point(ScenePointKind::DungeonExit, INNER_EXIT_POS)
    };

    let dungeon_points = ScenePoints {
        points: [
            (
                WAY_POINT,
                refreshing(ScenePointKind::DungeonWayPoint, Vec3::new(40.0, 0.0, 40.0)),
            ),
            (
                SLIP_POINT,
                refreshing(ScenePointKind::DungeonSlipRevivePoint, SLIP_TRAN_POS),
            ),
            (
                LATER_WAY_POINT,
                point(ScenePointKind::DungeonWayPoint, Vec3::new(80.0, 0.0, 80.0)),
            ),
            (
                INNER_ENTRANCE,
                point(ScenePointKind::DungeonEntry, Vec3::new(90.0, 0.0, 90.0)),
            ),
            (PointId(5), inner_exit),
        ]
        .into(),
    };

    let look = |tag: SceneTagId, is_default_valid| SceneTagRow {
        id: tag.0,
        scene_id: DUNGEON_SCENE,
        is_default_valid,
        is_skip_loading: true,
        ..SceneTagRow::default()
    };
    let looks = vec![look(FIRST_LOOK, true), look(LATER_LOOK, false)];

    SceneTables {
        scenes: ResourceTable::from_rows("SceneExcelConfigData.json", scenes).unwrap(),
        scene_tags: ResourceTable::from_rows("SceneTagConfigData.json", looks).unwrap(),
        points: [(BIG_WORLD, world_points), (DUNGEON_SCENE, dungeon_points)].into(),
        ..SceneTables::default()
    }
}

fn dungeon(id: DungeonId, dungeon_type: &str, involve_type: &str) -> DungeonRow {
    DungeonRow {
        id,
        scene_id: DUNGEON_SCENE,
        dungeon_type: dungeon_type.to_owned(),
        involve_type: involve_type.to_owned(),
        pass_cond: 1,
        settle_countdown_time: 10,
        fail_settle_countdown_time: 20,
        quit_settle_countdown_time: 3,
        settle_shows: vec!["SETTLE_SHOW_TIME_COST".into(), "SETTLE_SHOW_NONE".into()],
        ..DungeonRow::default()
    }
}

fn dungeon_tables() -> DungeonTables {
    let cond = |cond_type: &str, param: u32| DungeonPassCond {
        cond_type: cond_type.to_owned(),
        param: vec![param, 0, 0],
    };

    let quest = || cond("DUNGEON_COND_FINISH_QUEST", QUEST.0);
    let passes = vec![
        DungeonPassRow {
            id: 1,
            conds: vec![quest()],
            ..DungeonPassRow::default()
        },
        DungeonPassRow {
            id: 2,
            logic_type: "LOGIC_AND".to_owned(),
            conds: vec![quest(), cond("DUNGEON_COND_IN_TIME", 60)],
        },
    ];
    let dungeons = vec![
        DungeonRow {
            scene_id: SECOND_SCENE,
            difficulty_type: "DUNGEON_DIFFICULTY_TYPE_REDUCE_1".to_owned(),
            ..dungeon(LOWERABLE, "DUNGEON_FIGHT", "INVOLVE_ONLY_SINGLE")
        },
        DungeonRow {
            revive_max_count: 5,
            revive_interval_time: 10,
            statue_cost_id: ORIGINAL_RESIN,
            statue_cost_count: 20,
            statue_drop: STATUE_DROP,
            ..dungeon(FIGHT, "DUNGEON_FIGHT", "INVOLVE_ONLY_SINGLE")
        },
        DungeonRow {
            forbidden_restart: true,
            statue_cost_id: ORIGINAL_RESIN,
            statue_cost_count: 40,
            statue_drop: STATUE_DROP,
            ..dungeon(DAILY, "DUNGEON_DAILY_FIGHT", "INVOLVE_SINGLE_MULTIPLE")
        },
        DungeonRow {
            pass_cond: 2,
            ..dungeon(PLOT, "DUNGEON_PLOT", "INVOLVE_ONLY_SINGLE")
        },
        DungeonRow {
            play_type: "DUNGEON_PLAY_TYPE_TRIAL_AVATAR".to_owned(),
            revive_max_count: 1,
            is_dynamic_level: true,
            ..dungeon(TRIAL, "DUNGEON_ACTIVITY", "INVOLVE_ONLY_SINGLE")
        },
        DungeonRow {
            revive_max_count: 3,
            revive_interval_time: 10,
            limit_level: 10,
            ..dungeon(COOP, "DUNGEON_FIGHT", "INVOLVE_SINGLE_MULTIPLE")
        },
        dungeon(PINBALL, "DUNGEON_BIRD_PIN_BALL_PLOT", "INVOLVE_ONLY_SINGLE"),
        dungeon(CHESS, "DUNGEON_CHESS", "INVOLVE_SINGLE_MULTIPLE"),
        dungeon(HACHI_DUNGEON, "DUNGEON_HACHI", "INVOLVE_SINGLE_MULTIPLE"),
        DungeonRow {
            level_revise: 23,
            ..dungeon(TOWER, "DUNGEON_TOWER", "INVOLVE_ONLY_SINGLE")
        },
        DungeonRow {
            scene_id: SECOND_SCENE,
            ..dungeon(TOWER_NEXT, "DUNGEON_TOWER", "INVOLVE_ONLY_SINGLE")
        },
        DungeonRow {
            scene_id: SECOND_SCENE,
            level_revise: 46,
            ..dungeon(REVISED, "DUNGEON_DAILY_FIGHT", "INVOLVE_SINGLE_MULTIPLE")
        },
        DungeonRow {
            pass_jump_dungeon: REVISED,
            ..dungeon(JUMP, "DUNGEON_PLOT", "INVOLVE_ONLY_SINGLE")
        },
        DungeonRow {
            pass_jump_dungeon: REVISED,
            ..dungeon(TEAM_JUMP, "DUNGEON_DAILY_FIGHT", "INVOLVE_SINGLE_MULTIPLE")
        },
        DungeonRow {
            scene_id: SECOND_SCENE,
            pass_cond: 2,
            play_type: "DUNGEON_PLAY_TYPE_FOGGY_MAZE".to_owned(),
            ..dungeon(FOGGY, "DUNGEON_FIGHT", "INVOLVE_ONLY_SINGLE")
        },
        DungeonRow {
            revive_max_count: 5,
            revive_interval_time: 10,
            is_ban_die_option_revive_after_settle: true,
            ..dungeon(BANNED, "DUNGEON_FIGHT", "INVOLVE_ONLY_SINGLE")
        },
        DungeonRow {
            forbid_mp_type: "DUNGEON_FORBID_MP_ACTIVITY".to_owned(),
            ..dungeon(THEATER, "DUNGEON_ROLE_COMBAT", "INVOLVE_ONLY_SINGLE")
        },
        DungeonRow {
            forbid_mp_type: "DUNGEON_FORBID_MP_PLOT".to_owned(),
            ..dungeon(
                PLOT_FORBIDDEN,
                "DUNGEON_DAILY_FIGHT",
                "INVOLVE_SINGLE_MULTIPLE",
            )
        },
        DungeonRow {
            level_config_map: [(LEVEL_SET, 100), (404, 0)].into(),
            ..dungeon(LEVELLED, "DUNGEON_FIGHT", "INVOLVE_ONLY_SINGLE")
        },
    ];
    let pinball = PinballLevelRow { level_id: PINBALL_LEVEL, dungeon_id: PINBALL };
    let level =
        |id: u32, name: &str| DungeonLevelEntityRow { id, level_config_name: name.to_owned() };
    let levels = vec![
        level(LEVEL_SET, FIRE_LEVEL),
        level(MONTHLY_SET, MONTHLY_LEVEL),
        level(LEVEL_SET, WATER_LEVEL),
    ];
    let timed = DungeonChallengeRow {
        id: 1,
        challenge_type: "CHALLENGE_KILL_COUNT_IN_TIME".to_owned(),
        ..DungeonChallengeRow::default()
    };

    DungeonTables {
        dungeons: ResourceTable::from_rows("DungeonExcelConfigData.json", dungeons).unwrap(),
        passes: ResourceTable::from_rows("DungeonPassExcelConfigData.json", passes).unwrap(),
        challenges: ResourceTable::from_rows("DungeonChallengeConfigData.json", vec![timed])
            .unwrap(),
        level_entities: MultiTable::from_rows("DungeonLevelEntityConfigData.json", levels),
        pinball_levels: ResourceTable::from_rows("PinballLevels.json", vec![pinball]).unwrap(),
        ..DungeonTables::default()
    }
}

/// The 7.2 stand-in rows: condensed 220007 and transient 107012 resin replace 20 original resin.
fn const_values() -> ConstValues {
    let row = |name: &str, slots: &[&str]| ConstValueRow {
        name: name.to_owned(),
        value: slots.iter().map(|slot| (*slot).to_owned()).collect(),
    };
    let rows = vec![
        row(
            "CONST_VALUE_CONDENSE_RESINRE_PLACE_RESIN_COUNT",
            &[&CONDENSED_RESIN.0.to_string(), "20"],
        ),
        row("CONST_VALUE_TIMING_RESIN_PARAM", &["107012", "20"]),
        row("CONST_VALUE_DUNGEON_RESTART_INVITE_VAILD_TIME_SEC", &["10"]),
        row(
            "CONST_VALUE_RESIN_PARAM",
            &["2000", "200", "8", "60", "50,100,100,150,200,200"],
        ),
    ];

    ConstValues::from_rows("ConstValueExcelConfigData.json", rows).unwrap()
}

fn avatar_tables() -> AvatarTables {
    let depot = |id, energy_skill| AvatarSkillDepotRow {
        id,
        energy_skill,
        ..AvatarSkillDepotRow::default()
    };

    let skill =
        |id, cost_elem_type| AvatarSkillRow { id, cost_elem_type, ..AvatarSkillRow::default() };
    let depots = vec![
        depot(FIRE_DEPOT, SkillId(10301)),
        depot(ICE_DEPOT, SkillId(10302)),
    ];
    let skills = vec![
        skill(SkillId(10301), ElementType::Fire),
        skill(SkillId(10302), ElementType::Ice),
    ];

    AvatarTables {
        skill_depots: ResourceTable::from_rows("AvatarSkillDepotExcelConfigData.json", depots)
            .unwrap(),
        skills: ResourceTable::from_rows("AvatarSkillExcelConfigData.json", skills).unwrap(),
        ..AvatarTables::default()
    }
}

fn pack(dungeon_subtype: &str) -> ResourcePack {
    let mut pack = ResourcePack::for_tests("7.2.0");
    let level = |name: &str| (name.to_owned(), LevelEntity::default());
    pack.set_ability(AbilityTables {
        level_entities: [level(FIRE_LEVEL), level(WATER_LEVEL), level(MONTHLY_LEVEL)].into(),
        ..AbilityTables::default()
    });

    pack.set_avatar(avatar_tables());
    pack.set_weapon(WeaponTables::default());
    let team_buff = |id: BuffId| BuffRow {
        server_buff_id: id.0,
        server_buff_type: ServerBuffType::Team,
        time_s: -1.0,
        ..BuffRow::default()
    };

    let buffs = vec![team_buff(BLESSING), team_buff(FEAST)];
    pack.set_item(ItemTables {
        const_values: const_values(),
        buffs: ResourceTable::from_rows("ServerBuffExcelConfigData.json", buffs).unwrap(),
        ..ItemTables::default()
    });

    pack.set_scene(scene_tables(dungeon_subtype));
    pack.set_gadget(GadgetTables::default());
    let slime = MonsterRow {
        id: SLIME,
        monster_type: "MONSTER_ORDINARY".to_owned(),
        equips: vec![GadgetId(0), GadgetId(0)],
        ..MonsterRow::default()
    };

    pack.set_monster(MonsterTables {
        monsters: ResourceTable::from_rows("MonsterExcelConfigData.json", vec![slime]).unwrap(),
        ..MonsterTables::default()
    });

    pack.set_npc(NpcTables::default());
    pack.set_drops(DropTables::default());
    pack.set_dungeon(dungeon_tables());

    pack
}

fn sources() -> Vec<(String, Vec<u8>)> {
    let scene = DUNGEON_SCENE.0;
    let tower = SECOND_SCENE.0;
    let files = [
        (
            format!("Scene/{tower}/scene{tower}.lua"),
            DUNGEON_SCRIPT.to_owned(),
        ),
        (
            format!("Scene/{tower}/scene{tower}_block1.lua"),
            "groups = { { id = 8, pos = { x = 10, y = 0, z = 10 } } }".to_owned(),
        ),
        (
            format!("Scene/{tower}/scene{tower}_group8.lua"),
            MONSTER_GROUP.to_owned(),
        ),
        (
            format!("Scene/{scene}/scene{scene}.lua"),
            DUNGEON_SCRIPT.to_owned(),
        ),
        (
            format!("Scene/{scene}/scene{scene}_block1.lua"),
            DUNGEON_BLOCK.to_owned(),
        ),
        (
            format!("Scene/{scene}/scene{scene}_group7.lua"),
            SETTLE_GROUP.to_owned(),
        ),
        (
            format!("Scene/{scene}/scene{scene}_group9.lua"),
            REFRESH_GROUP.to_owned(),
        ),
        (
            "Scene/groups_replacement.lua".to_owned(),
            "replacements = {}".to_owned(),
        ),
    ];

    files
        .into_iter()
        .map(|(path, source)| (path, source.into_bytes()))
        .collect()
}

fn layout(size: f32) -> SceneLayout {
    SceneLayout {
        begin: Vec2::new(0.0, 0.0),
        size: Vec2::new(size, size),
        born_pos: Vec3::new(10.0, 0.0, 10.0),
        born_rot: Vec3::ZERO,
        die_y: -500.0,
    }
}

pub(crate) struct Harness {
    pub world: World,
    registry: Arc<Registry>,
    react: Schedule,
    tick: Schedule,
    unread: Vec<Outbound>,
}

impl Harness {
    /// The owner logged in at scene 3's born point with a fire and an ice avatar.
    pub fn new() -> Self {
        Self::with_dungeon_subtype("")
    }

    /// As `new`, with the dungeon scene's subtype `SCENE_SUB_TYPE_PERSISTENT_DUNGEON`.
    pub fn persistent() -> Self {
        Self::with_dungeon_subtype("SCENE_SUB_TYPE_PERSISTENT_DUNGEON")
    }

    fn with_dungeon_subtype(dungeon_subtype: &str) -> Self {
        let cache = ScriptCache::preload(sources());
        let sandbox = SandboxSpec {
            constants: [
                open_shen_world_group::consts::SANDBOX_TABLES,
                open_shen_world_gadget::SANDBOX_TABLES,
            ]
            .concat(),
        };

        let mut startup = Vm::new(cache.clone(), &sandbox, VmLimits::default()).unwrap();
        let config = GroupLoadConfig::default();
        let scripts = load_scene_scripts(
            &mut startup,
            &[DUNGEON_SCENE, SECOND_SCENE],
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
            data: Arc::new(pack(dungeon_subtype)),
            now: START,
        };

        let layouts = [
            (BIG_WORLD, layout(2000.0)),
            (DUNGEON_SCENE, layout(1000.0)),
            (SECOND_SCENE, layout(1000.0)),
        ];
        let parts = registry.new_world(&init, &|world| {
            world.insert_resource(vision_table());
            world.insert_resource(inputs.clone());
            world.insert_resource(scripts.clone());
            world.insert_resource(config);
            world.insert_resource(VmInstallers(vec![install_probes]));
            world.insert_resource(Sequence::default());
            world.insert_resource(SceneLayouts(Arc::new(layouts.into())));
        });

        let mut harness = Self {
            world: parts.world,
            registry,
            react: parts.react,
            tick: parts.tick,
            unread: Vec::new(),
        };

        harness.restore(OWNER, WorldRole::Owner);
        harness.give_team(OWNER);
        let player = harness.player(OWNER);
        let login = LoginEnter { kind: LoginEnterKind::Fresh };
        begin_login_enter(&mut harness.world, player, login).unwrap();
        harness.arrive(OWNER);

        harness
    }

    fn restore(&mut self, uid: Uid, role: WorldRole) {
        self.restore_saved(uid, &SaveEnvelope::default(), role);
    }

    pub fn restore_saved(&mut self, uid: Uid, envelope: &SaveEnvelope, role: WorldRole) {
        self.registry
            .restore_player(&mut self.world, uid, envelope, role)
            .unwrap();
    }

    pub fn snapshot(&mut self, uid: Uid) -> SaveEnvelope {
        let player = self.player(uid);
        let registry = self.registry.clone();

        snapshot(&mut self.world, registry.persist(), player)
            .unwrap()
            .envelope
    }

    pub fn needs_save(&self, uid: Uid) -> SaveNeed {
        needs_save(&self.world, self.registry.persist(), self.player(uid))
    }

    /// The guest joined at scene 3's born point.
    pub fn add_guest(&mut self) -> Entity {
        self.add_guest_as(GUEST)
    }

    pub fn add_guest_as(&mut self, uid: Uid) -> Entity {
        self.restore(uid, WorldRole::Guest);
        self.give_team(uid);
        let player = self.player(uid);
        let arrival = Arrival {
            dest: TransferDest::Born { scene_id: BIG_WORLD },
            reason: TransferReason::TeamJoin,
            from: ArrivalFrom::Elsewhere,
        };

        begin_arrival(&mut self.world, player, arrival).unwrap();
        self.arrive(uid);

        player
    }

    /// A fire and an ice avatar at full HP, the fire one current, and the game clock buffs read.
    fn give_team(&mut self, uid: Uid) {
        let player = self.player(uid);
        let avatars: Vec<Entity> = [(1, FIRE_DEPOT), (2, ICE_DEPOT)]
            .into_iter()
            .map(|(n, depot)| self.avatar(uid, n, depot))
            .collect();
        let team = ActiveTeam { current: avatars[0], avatars };
        let clock = PausableClock::new(0, START);
        self.world.entity_mut(player).insert((team, clock));
    }

    fn avatar(&mut self, uid: Uid, n: u32, depot: SkillDepotId) -> Entity {
        let player = self.player(uid);
        let guid = Guid::new(uid, n);
        let avatar = spawn_object(&mut self.world, player, guid).unwrap();
        let info = SceneAvatarInfo {
            uid: uid.0,
            avatar_id: 10000000 + n,
            guid: guid.0,
            skill_depot_id: depot.0,
            ..SceneAvatarInfo::default()
        };

        let mut entry = self.world.entity_mut(avatar);
        let mut props = FightProps::default();
        {
            let mut sources = entry.entry::<PropSources>().or_default().into_mut();
            let base = PropMap(vec![(FightProp::BaseHp, AVATAR_HP)]);
            PropSources::set(&mut sources, PropSource::Base, base);
            refresh(&mut props, &sources);
        }

        entry.insert((
            Avatar { avatar_id: AvatarId(10000000 + n) },
            AvatarSceneInfo(info),
            props,
            Life::ALIVE,
            HpGuards::default(),
        ));

        avatar
    }

    pub fn player(&self, uid: Uid) -> Entity {
        self.world.resource::<PlayerIndex>().get(uid).unwrap()
    }

    pub fn dungeon_scene(&self) -> Option<Entity> {
        scene_entity(&self.world, DUNGEON_SCENE)
    }

    pub fn instance(&self) -> &DungeonScene {
        let scene = self.dungeon_scene().unwrap();
        self.world.get::<DungeonScene>(scene).unwrap()
    }

    pub fn entering(&self, uid: Uid) -> Option<Entering> {
        self.world.get::<Entering>(self.player(uid)).copied()
    }

    /// Runs the four handshake requests of the transfer in progress.
    pub fn arrive(&mut self, uid: Uid) {
        let token = self.init_scene(uid);
        self.finish_scene(uid, token);
    }

    /// The first two handshake requests.
    ///
    /// The player joined the scene, `EnterSceneDoneReq` unsent.
    pub fn init_scene(&mut self, uid: Uid) -> u32 {
        let token = self.ready_scene(uid);
        self.init_ready(uid, token);

        token
    }

    /// The second handshake request, sent once `ready_scene`'s client has loaded.
    pub fn init_ready(&mut self, uid: Uid, token: u32) {
        let init = SceneInitFinishReq {
            enter_scene_token: token,
            ..SceneInitFinishReq::default()
        };

        let init: SceneInitFinishRsp = self.request(uid, init);
        assert_eq!(init.retcode, 0);
    }

    /// The first handshake request: the player left its old scene and loads.
    pub fn ready_scene(&mut self, uid: Uid) -> u32 {
        let token = self.entering(uid).expect("a transfer in progress").token.0;
        let ready = EnterSceneReadyReq {
            enter_scene_token: token,
            ..EnterSceneReadyReq::default()
        };

        let ready: EnterSceneReadyRsp = self.request(uid, ready);
        assert_eq!(ready.retcode, 0);

        token
    }

    /// The last two handshake requests of `init_scene`'s transfer.
    pub fn finish_scene(&mut self, uid: Uid, token: u32) {
        let done = EnterSceneDoneReq {
            enter_scene_token: token,
            ..EnterSceneDoneReq::default()
        };

        let done: EnterSceneDoneRsp = self.request(uid, done);
        assert_eq!(done.retcode, 0);
        let post = PostEnterSceneReq {
            enter_scene_token: token,
            ..PostEnterSceneReq::default()
        };

        let post: PostEnterSceneRsp = self.request(uid, post);
        assert_eq!(post.retcode, 0);
    }

    /// `uid` enters `dungeon` alone and arrives.
    pub fn enter(&mut self, uid: Uid, dungeon: DungeonId) -> Entity {
        self.enter_together(&[uid], dungeon)
    }

    /// One plan takes `uids` in, the first the creator, as a candidate team would, and all arrive.
    pub fn enter_together(&mut self, uids: &[Uid], dungeon: DungeonId) -> Entity {
        let team = uids.len() > 1;
        if team {
            self.form_team(uids, dungeon);
        }

        let plan = EnterPlan {
            dungeon_id: dungeon,
            entry_point: Some((BIG_WORLD, ENTRANCE)),
            arrival: None,
            players: uids.iter().map(|uid| self.player(*uid)).collect(),
        };

        let scene = crate::enter(&mut self.world, plan).unwrap();
        if team {
            *self.world.resource_mut::<CandidateTeam>() = CandidateTeam::default();
        }

        self.settle();
        for uid in uids {
            self.arrive(*uid);
        }

        scene
    }

    /// A ready candidate team of `uids` for `dungeon`, each with avatar 1 chosen.
    pub fn form_team(&mut self, uids: &[Uid], dungeon: DungeonId) {
        let members = uids
            .iter()
            .map(|uid| CandidateMember {
                uid: *uid,
                avatars: vec![Some(Guid::new(*uid, 1))],
                state: MemberState::Ready,
            })
            .collect();
        *self.world.resource_mut::<CandidateTeam>() = CandidateTeam {
            dungeon_id: Some(dungeon),
            members,
            ..CandidateTeam::default()
        };
    }

    /// Runs the registered request handler as `uid` sent it, settles, and decodes the response.
    pub fn request<Q: Command, P: Command>(&mut self, uid: Uid, req: Q) -> P {
        let ctx = HandlerCtx {
            uid,
            player: self.player(uid),
            client_seq: ClientSeq(1),
            sent_ms: None,
        };

        let registry = self.registry.clone();
        let Some(Handler::Request(handler)) = registry.handler(Q::KIND) else {
            panic!("no request handler for {:?}", Q::KIND);
        };

        let packet = handler(&mut self.world, &ctx, req.into());
        self.settle();

        P::try_from(packet).unwrap_or_else(|_| panic!("the response is not the one asked for"))
    }

    /// `group` of `scene`, loading it when the arrival did not.
    pub fn group(&mut self, scene: Entity, group: GroupId) -> Entity {
        if let Some(loaded) = open_shen_world_group::find_group(&self.world, scene, group) {
            return loaded;
        }

        let loaded = load_group(&mut self.world, scene, group, GroupOrigin::Block).unwrap();
        self.settle();

        loaded
    }

    pub fn load_settle_group(&mut self) -> Entity {
        let scene = self.dungeon_scene().unwrap();
        if let Some(group) = open_shen_world_group::find_group(&self.world, scene, GroupId(7)) {
            return group;
        }

        let group = load_group(&mut self.world, scene, GroupId(7), GroupOrigin::Block).unwrap();
        self.settle();

        group
    }

    /// Every field avatar of `uid` dead, as the last hit leaves them.
    pub fn kill_team(&mut self, uid: Uid) {
        let player = self.player(uid);
        for avatar in open_shen_world_scene::team::on_field(&self.world, player) {
            set_life_state(&mut self.world, avatar, LifeState::Dead, DieInfo::default()).unwrap();
        }
        self.settle();
    }

    pub fn hp(&self, avatar: Entity) -> f32 {
        self.world.get::<FightProps>(avatar).unwrap().cur_hp()
    }

    /// One tick of the world, which loads the groups around the players.
    pub fn tick(&mut self) {
        self.tick.run(&mut self.world);
        self.settle();
    }

    pub fn log_out(&mut self, uid: Uid) {
        let registry = self.registry.clone();
        registry.extract_player(&mut self.world, uid).unwrap();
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

    pub fn events<E: Event + Clone>(&self) -> Vec<E> {
        self.world
            .get_resource::<Recorded<E>>()
            .map(|recorded| recorded.0.clone())
            .unwrap_or_default()
    }

    pub fn sequence(&mut self) -> Vec<String> {
        std::mem::take(&mut self.world.resource_mut::<Sequence>().0)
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
}
