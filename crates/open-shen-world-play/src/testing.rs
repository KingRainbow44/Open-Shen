//! Scene 3 and a second world scene from the real plugins, players entering through the handshake.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use open_shen_ecs::persist::WorldRole;
use open_shen_ecs::prelude::*;
use open_shen_lua::mlua::{Table, Value};
use open_shen_lua::{LuaError, SandboxSpec, ScriptCache, Vm, VmLimits, host};
use open_shen_proto::Command;
use open_shen_proto::game::{
    EnterSceneDoneReq, EnterSceneDoneRsp, EnterSceneReadyReq, EnterSceneReadyRsp,
    PostEnterSceneReq, PostEnterSceneRsp, SceneAvatarInfo, SceneInitFinishReq, SceneInitFinishRsp,
};
use open_shen_resources::{
    AbilityGroup, AbilityGroupTable, AbilityTables, ActivityAbilityGroupRow, ActivityTables,
    AvatarTables, CharAmusementLevelRow, CharAmusementStageRow, CharAmusementTables,
    ChessCardEffectRow, ChessCardEffectType, ChessCardQuality, ChessCardRow, ChessCardTag,
    ChessCardTarget, ChessCardType, ChessGearRow, ChessLevelRow, ChessMapRow, ChessTables,
    CoinCollectLevelRow, CoinCollectSkillRow, ConstValueRow, ConstValues, DropTables, DungeonRow,
    DungeonTables, EntityAbility, FleurFairDungeonRow, GadgetRow, GadgetTables, GalleryRow,
    HideAndSeekBasicRow, HideAndSeekCamp, HideAndSeekMapRow, HideAndSeekSkillRow, HideAndSeekSlot,
    HideAndSeekTables, IrodoriChessCardEffectRow, IrodoriChessCardEffectType, IrodoriChessCardRow,
    IrodoriChessCardTarget, IrodoriChessGearRow, IrodoriChessMapRow, IrodoriChessTables,
    ItemTables, MatchRow, MechanicusMapPointRow, MonsterTables, MpPlayAbilityGroupRow,
    MpPlayGroupRow, MpPlayMatchRow, MpPlayReward, MpPlayScoreRow, NpcTables, ResourcePack,
    SceneRow, SceneTables, Table as ResourceTable, TrialAvatarRow, VintageHuntingMonsterRow,
    VintageHuntingRow, WeaponTables,
};
use open_shen_types::{
    AvatarId, ConfigId, DropId, DungeonId, FightProp, GadgetId, GroupId, Guid, LifeState,
    MonsterId, PlayerDieType, SceneId, SceneType, Uid, UnixMillis, Vec2, Vec3,
};
use open_shen_world_combat::{AvatarDied, FightProps, HpGuards, Life, refresh};
use open_shen_world_group::group::{Group, GroupOrigin, MemberKind};
use open_shen_world_group::load::{GroupLoadConfig, load_group};
use open_shen_world_group::scripts::{MemberLevels, load_scene_scripts};
use open_shen_world_group::{ScriptInputs, VmInstallers, member};
use open_shen_world_scene::aoi::{VisionLevel, VisionSpec, VisionTable};
use open_shen_world_scene::enter::{
    Arrival, ArrivalFrom, Entering, LoginEnter, LoginEnterKind, TransferDest, TransferReason,
    begin_arrival, begin_login_enter, begin_transfer,
};
use open_shen_world_scene::scene::{SceneLayout, SceneLayouts, scene_entity};
use open_shen_world_scene::world::{WorldMode, set_mode};

use crate::gallery::GalleryId;

pub(crate) const OWNER: Uid = Uid(1);
pub(crate) const GUEST: Uid = Uid(2);
pub(crate) const BIG_WORLD: SceneId = SceneId(3);
pub(crate) const OTHER_SCENE: SceneId = SceneId(5);
pub(crate) const CONTROL_GROUP: GroupId = GroupId(9);
/// Group 9's `points` entry 901, the revive point of `TIMED`.
pub(crate) const REVIVE_POS: Vec3 = Vec3::new(30.0, 5.0, 40.0);
pub(crate) const REVIVE_ROT: Vec3 = Vec3::new(0.0, 180.0, 0.0);
pub(crate) const SEAL_CONFIG: ConfigId = ConfigId(91);
pub(crate) const SEAL_POS: Vec3 = Vec3::new(10.0, 0.0, 10.0);
/// Scene play 2 (Aster's id) with entry 2 on control group 9, centred on the born point.
pub(crate) const SCENE_PLAY: u32 = 2;
pub(crate) const SCENE_PLAY_ENTRY: u32 = 2;
/// `SCENE_PLAY`'s reward column per world level, 0 to 2.
pub(crate) const SCENE_PLAY_DROPS: [u32; 3] = [500, 501, 502];
/// Entry 2's single prepare, one more than the count period so the two never fire together.
pub(crate) const SINGLE_PREPARE: Duration = Duration::from_secs(6);
/// Scene play 3, entry 3: `SCENE_PLAY` with born point 902 and safe point 901 of group 9.
pub(crate) const MOVING_PLAY: u32 = 3;
/// Scene 3, 60 s, client-interruptible, group 9's point 901 as its revive point.
pub(crate) const TIMED: GalleryId = GalleryId(1001);
/// Scene 3, a ten second single prepare, no duration, not interruptible, `TIMED`'s revive point.
pub(crate) const PREPARED: GalleryId = GalleryId(1002);
/// Scene 3, a five second co-op prepare and nothing alone.
pub(crate) const MP_PREPARED: GalleryId = GalleryId(1006);
/// Scene 3, a co-op prepare with no time.
pub(crate) const MP_PREPARED_ZERO: GalleryId = GalleryId(1007);
/// Scene 5 only.
pub(crate) const ELSEWHERE: GalleryId = GalleryId(1003);
/// A home balloon row with no scene, for `start_home`.
pub(crate) const HOME: GalleryId = GalleryId(1004);
/// Scene 3, a luminance stone challenge scoring ids 7 and 8 at 100 and 500, mud at 300.
pub(crate) const LUMINANCE: GalleryId = GalleryId(19001);
/// `LUMINANCE` with a ten second single prepare.
pub(crate) const PREPARED_LUMINANCE: GalleryId = GalleryId(19002);
/// Scene 3, a handball target marker with no duration, as 7.2's 9001.
pub(crate) const HANDBALL: GalleryId = GalleryId(9001);
/// Scene 3, char amusement level 9's football gallery.
pub(crate) const FOOTBALL: GalleryId = GalleryId(28009);
/// Scene 3, 150 s, 7.2's balloon params: a three second combo window, ratios 1.2 and 1.5.
pub(crate) const BALLOON: GalleryId = GalleryId(1005);
/// Scene 3, 150 s, 7.2's ball scores 35, 200 and 400, 10 per second left at a landing.
pub(crate) const FALL: GalleryId = GalleryId(2001);
/// Scene 3, 93 s, a target of 200 scaled 1.2 for two players.
pub(crate) const FLOWER: GalleryId = GalleryId(6002);
/// Scene 3, 63 s, a broken floor row.
pub(crate) const BROKEN_FLOOR: GalleryId = GalleryId(6003);
/// Scene 3, 63 s, a bullet game row.
pub(crate) const BULLET: GalleryId = GalleryId(6005);
/// Scene 3, 120 s, coin collect level 1 of 40 coins.
pub(crate) const COIN_COLLECT: GalleryId = GalleryId(33001);
/// Scene 3, 120 s, a coin collect gallery no level names.
pub(crate) const LEVELLESS_COIN_COLLECT: GalleryId = GalleryId(33099);
/// Scene 3, 210 s, a buoyant combat row: 7 scores 55, 8 scores 125, levels 44/64/84 at x1/x2/x3.
pub(crate) const BUOYANT_COMBAT: GalleryId = GalleryId(8003);
/// Scene 3, an electrohercules battle row with no params.
pub(crate) const ELECTROHERCULES: GalleryId = GalleryId(71022);
/// Scene 3, 180 s, a bounce conjuring row.
pub(crate) const BOUNCE_CONJURING: GalleryId = GalleryId(7006);
/// The 7.2 bounce conjuring match row.
pub(crate) const BOUNCE_MATCH: u32 = 1002;
/// Irodori master level 1's `GALLERY_TYPE_SWORD_WAY` row, 420 s.
pub(crate) const MASTER: GalleryId = GalleryId(17001);
/// The first shooting gallery of the musket, whose script ends it.
pub(crate) const MUSKET: GalleryId = GalleryId(88501);
/// The gun fight at the robots, whose script ends it.
pub(crate) const SNIPER: GalleryId = GalleryId(85803);
/// A `DUNGEON_CHAR_AMUSEMENT` row on scene 3.
/// `GALLERY_TYPE_VINTAGE_HUNTING` rows the hunting stages 1 to 3 name, and one none names.
pub(crate) const HUNT_FIRST: GalleryId = GalleryId(27001);
pub(crate) const HUNT_SECOND: GalleryId = GalleryId(27002);
pub(crate) const HUNT_THIRD: GalleryId = GalleryId(27003);
pub(crate) const HUNT_NO_STAGE: GalleryId = GalleryId(27099);
/// Two monsters of hunting monster type 2, and one no type lists.
pub(crate) const FOX: u32 = 28_020_310;
pub(crate) const FOX_KIT: u32 = 28_020_311;
pub(crate) const FOX_TYPE: u32 = 2;
pub(crate) const UNTYPED_MONSTER: u32 = 28_030_505;
pub(crate) const DUNGEON: DungeonId = DungeonId(5311);
/// The chess map `DUNGEON` plays in the test pack, a teach map.
pub(crate) const CHESS_MAP: u32 = 9999;
/// The one `MechanicusMapPointExcelConfigData` row.
pub(crate) const MECHANICUS_POINT: u32 = 3;
/// `DUNGEON`'s Irodori chess map 1 starts its player at these points.
pub(crate) const IRODORI_POINTS: u32 = 800;
/// The gadgets of Irodori chess gears 1 and 2.
pub(crate) const IRODORI_TOWERS: [u32; 2] = [70350413, 70350414];
/// The fleur fair activity whose section 1 plays `DUNGEON`, energy 100 of 500.
pub(crate) const FLEUR_FAIR_ACTIVITY: u32 = 2003;
/// Section 1's one gallery per room.
pub(crate) const FLEUR_FAIR_GALLERIES: [u32; 2] = [6006, 6003];
/// Section 1's `successRewardId`.
pub(crate) const FLEUR_FAIR_REWARD: u32 = 3_011_401;
/// Ability group indexes 13 and 19 with section 1's grades 100 and 200, while 18 (300) has no name.
pub(crate) const FLEUR_GROUPS: [&str; 2] = [
    "ActivityAbility_FleurFair_Test0",
    "ActivityAbility_FleurFair_Test1",
];
/// Chess levels 1 and 2 start at these building points and let 20 and 25 monsters escape.
pub(crate) const CHESS_INITIAL_BUILD: [u32; 2] = [3000, 3500];
/// A water strengthen card, three copies at 300 points, adding 1 to `CHESS_TOWER`'s attack.
pub(crate) const CHESS_CARD: u32 = 1;
/// A good mechanism card out of the pools once picked, halving the refresh cost.
pub(crate) const CHESS_REFRESH_CARD: u32 = 2;
/// The one curse card.
pub(crate) const CHESS_CURSE: u32 = 3;
/// The tower gadget `CHESS_CARD` strengthens.
pub(crate) const CHESS_TOWER: u32 = 70350281;
/// Chess gears: 1 builds `CHESS_TOWER` for 500 (400 back), 4 a rotating tower once per map for
/// 300 (100 back).
///
/// 2 is banned in `DUNGEON` and the map holds `CHESS_TOWER_LIMIT` towers.
pub(crate) const CHESS_GEARS: [u32; 3] = [1, 4, 2];
/// A chess gear whose gadget no table knows, so it never spawns.
pub(crate) const CHESS_UNKNOWN_GEAR: u32 = 3;
pub(crate) const CHESS_ROTATING_TOWER: u32 = 70350284;
pub(crate) const CHESS_TOWER_LIMIT: u32 = 2;
/// Group 9's foundation gadgets, outside its suite, near the points 902 to 904.
pub(crate) const FOUNDATIONS: [ConfigId; 3] = [ConfigId(93), ConfigId(94), ConfigId(95)];
pub(crate) const FOUNDATION_GADGET: u32 = 70350280;
/// Irodori gear 1 costs 100 (40 back) and is one per map, while gear 2 is not in the map's limits.
pub(crate) const IRODORI_GEAR_COST: u32 = 100;
/// Irodori cards: one more gear 1 tower, then a refund of 80% of the cost.
pub(crate) const IRODORI_GEAR_NUM_CARD: u32 = 11;
pub(crate) const IRODORI_REFUND_CARD: u32 = 12;
/// Each chess level's offer size and refresh cost, with one refresh free.
pub(crate) const CHESS_OFFER: usize = 3;
pub(crate) const CHESS_REFRESH_COST: u32 = 50;
/// A hide and seek map on group 9, its born points 902 to 905, `HIDE_GALLERY`.
pub(crate) const HIDE_MAP: u32 = 1_001_039;
/// Scene 3, a `GALLERY_TYPE_HIDE_AND_SEEK` row with no duration.
pub(crate) const HIDE_GALLERY: GalleryId = GalleryId(7055);
/// Hide and seek activity 5111's default hunter and prey skills by slot, 0 where it has none.
pub(crate) const HUNTER_SKILLS: [u32; 3] = [1, 2, 0];
pub(crate) const PREY_SKILLS: [u32; 3] = [11, 0, 12];
/// The 7.2 v4 table's defaults, whose ids 1 to 11 overlap the 3.4 rows with other skills.
pub(crate) const V4_HUNTER_SKILLS: [u32; 3] = [2, 4, 6];
pub(crate) const V4_PREY_SKILLS: [u32; 3] = [8, 10, 11];
/// Group 9's points 902 to 905, `HIDE_MAP`'s transport points.
pub(crate) const BORN_POINTS: [Vec3; 4] = [
    Vec3::new(100.0, 0.0, 100.0),
    Vec3::new(110.0, 0.0, 100.0),
    Vec3::new(120.0, 0.0, 100.0),
    Vec3::new(130.0, 0.0, 100.0),
];
/// Char amusement stage 3, whose first level 13 lends no trial avatar.
pub(crate) const NO_TRIAL_STAGE: u32 = 3;
/// `TIMED`'s `abilityGroupList`.
pub(crate) const START_GROUP: &str = "AbilityGroup_Test_Start";
/// `TIMED`'s `teamAbilityGroupList`.
pub(crate) const TEAM_START_GROUP: &str = "AbilityGroup_Test_TeamStart";
/// `TIMED`'s `selectableAbilityGroups`, by index.
pub(crate) const PICKS: [&str; 2] = ["AbilityGroup_Test_Pick0", "AbilityGroup_Test_Pick1"];
/// `TIMED`'s only `selectableTeamAbilityGroupList` entry.
pub(crate) const TEAM_PICK: &str = "AbilityGroup_Test_TeamPick";
/// `SCENE_PLAY`'s ability group row on the test avatar alone.
pub(crate) const MP_PLAY_AVATAR_GROUP: &str = "AbilityGroup_Test_MpPlayAvatar";
/// `SCENE_PLAY`'s ability group row on every avatar.
pub(crate) const MP_PLAY_GROUP: &str = "AbilityGroup_Test_MpPlay";
/// Coin collect skill 1, 7.2's: both groups on every avatar.
pub(crate) const COIN_SKILL: u32 = 1;
pub(crate) const COIN_SKILL_GROUPS: [&str; 2] = [
    "ActivityAbility_CoinCollect_Range_Eff",
    "ActivityAbility_CoinCollect_RocketJump",
];
pub(crate) const SEAL_GADGET: GadgetId = GadgetId(70_210_001);
const START: UnixMillis = UnixMillis(1_700_000_000_000);

/// Group 9 records gallery, seal and multistage events with params.
///
/// A seal end records only while the seal is still listed.
///
/// Holds the seal gadget and the chess escape limit variable. Its `will_unload` trigger joins the
/// suite only in the `dynamic_load` variants.
const CONTROL_SCRIPT: &str = r#"
variables = { { config_id = 1, name = "max_escapable_monsters", value = 0, no_refresh = false } }
gadgets = {
    { config_id = 91, gadget_id = 70210001, pos = { x = 10, y = 0, z = 10 }, rot = { x = 0, y = 0, z = 0 }, level = 1 },
    { config_id = 93, gadget_id = 70350280, pos = { x = 100, y = 1, z = 100 }, rot = { x = 0, y = 0, z = 0 }, level = 1 },
    { config_id = 94, gadget_id = 70350280, pos = { x = 110, y = 1, z = 100 }, rot = { x = 0, y = 0, z = 0 }, level = 1 },
    { config_id = 95, gadget_id = 70350280, pos = { x = 120, y = 1, z = 100 }, rot = { x = 0, y = 0, z = 0 }, level = 1 },
}
points = {
    { config_id = 901, pos = { x = 30, y = 5, z = 40 }, rot = { x = 0, y = 180, z = 0 } },
    { config_id = 902, pos = { x = 100, y = 0, z = 100 }, rot = { x = 0, y = 90, z = 0 } },
    { config_id = 903, pos = { x = 110, y = 0, z = 100 }, rot = { x = 0, y = 90, z = 0 } },
    { config_id = 904, pos = { x = 120, y = 0, z = 100 }, rot = { x = 0, y = 90, z = 0 } },
    { config_id = 905, pos = { x = 130, y = 0, z = 100 }, rot = { x = 0, y = 90, z = 0 } },
}
triggers = {
    { config_id = 1, name = "start", event = EventType.EVENT_GALLERY_START, source = "", action = "action_record", trigger_count = 0 },
    { config_id = 2, name = "stop", event = EventType.EVENT_GALLERY_STOP, source = "", action = "action_record", trigger_count = 0 },
    { config_id = 3, name = "pre", event = EventType.EVENT_GALLERY_PRE_START, source = "", action = "action_record", trigger_count = 0 },
    { config_id = 4, name = "pass", event = EventType.EVENT_GALLERY_PROGRESS_PASS, source = "", action = "action_record", trigger_count = 0 },
    { config_id = 8, name = "full", event = EventType.EVENT_GALLERY_PROGRESS_FULL, source = "", action = "action_record", trigger_count = 0 },
    { config_id = 5, name = "leave", event = EventType.EVENT_GALLERY_PLAYER_LEAVE_SCENE, source = "", action = "action_record", trigger_count = 0 },
    { config_id = 6, name = "seal", event = EventType.EVENT_SEAL_BATTLE_END, source = "", condition = "condition_seal_listed", action = "action_record", trigger_count = 0 },
    { config_id = 7, name = "decrease", event = EventType.EVENT_SEAL_BATTLE_PROGRESS_DECREASE, source = "", action = "action_record", trigger_count = 0 },
    { config_id = 10, name = "stage_start", event = EventType.EVENT_SCENE_MULTISTAGE_PLAY_STAGE_START, source = "", action = "action_stage", trigger_count = 0 },
    { config_id = 11, name = "stage_end", event = EventType.EVENT_SCENE_MULTISTAGE_PLAY_STAGE_END, source = "", action = "action_stage", trigger_count = 0 },
    { config_id = 12, name = "all_enter", event = EventType.EVENT_CHAR_AMUSEMENT_DUNGEON_ALL_PLAYER_ENTER, source = "", action = "action_stage", trigger_count = 0 },
    { config_id = 13, name = "back", event = EventType.EVENT_PLAYER_BACK_GALLERY_REVIVE_POINT, source = "", action = "action_back", trigger_count = 0 },
    { config_id = 14, name = "will_unload", event = EventType.EVENT_GROUP_WILL_UNLOAD, source = "", action = "action_record", trigger_count = 0 },
    { config_id = 15, name = "fleur_all_enter", event = EventType.EVENT_FLEUR_FAIR_DUNGEON_ALL_PLAYER_ENTER, source = "", action = "action_stage", trigger_count = 0 },
    { config_id = 16, name = "play_state", event = EventType.EVENT_SCENE_MP_PLAY_BATTLE_STATE, source = "", action = "action_play", trigger_count = 0 },
    { config_id = 17, name = "play_stage", event = EventType.EVENT_SCENE_MP_PLAY_BATTLE_STAGE_CHANGE, source = "", action = "action_play", trigger_count = 0 },
    { config_id = 18, name = "play_result", event = EventType.EVENT_SCENE_MP_PLAY_BATTLE_RESULT, source = "", action = "action_play", trigger_count = 0 },
    { config_id = 19, name = "play_interrupt", event = EventType.EVENT_SCENE_MP_PLAY_BATTLE_INTERRUPT, source = "", action = "action_play", trigger_count = 0 },
    { config_id = 20, name = "difficulty", event = EventType.EVENT_SELECT_DIFFICULTY, source = "", action = "action_record", trigger_count = 0 },
    { config_id = 21, name = "end_stage_req", event = EventType.EVENT_SCENE_MULTISTAGE_PLAY_END_STAGE_REQ, source = "", action = "action_end_stage_req", trigger_count = 0 },
    { config_id = 22, name = "play_all_die", event = EventType.EVENT_SCENE_MP_PLAY_ALL_AVATAR_DIE, source = "", action = "action_play", trigger_count = 0 },
}
init_config = { suite = 1 }
suites = { { gadgets = { 91 }, triggers = { "start", "stop", "pre", "pass", "full", "leave", "seal", "decrease", "stage_start", "stage_end", "all_enter", "fleur_all_enter", "back", "difficulty", "end_stage_req", "play_state", "play_stage", "play_result", "play_all_die", "play_interrupt" }, rand_weight = 100 } }
function condition_seal_listed(context, evt)
    return Listed(context, evt.param1)
end
function action_record(context, evt)
    Record(context, evt.type .. " " .. evt.param1 .. " " .. evt.param2)
end
function action_play(context, evt)
    Record(context, "play " .. evt.type .. " " .. evt.param1 .. " " .. evt.param2 .. " " .. evt.param3 .. " " .. evt.uid)
end
function action_back(context, evt)
    Record(context, "back " .. evt.param1 .. " " .. evt.param2 .. " " .. evt.param3)
end
function action_end_stage_req(context, evt)
    Record(context, "req " .. evt.type .. " " .. evt.param1 .. " " .. evt.param2 .. " " .. evt.uid .. " " .. evt.source_name)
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

/// Probe lines, `<group> <event type> <param1> <param2>`, in delivery order.
#[derive(Resource, Debug, Default)]
pub(crate) struct Sequence(pub Vec<String>);

#[derive(Resource)]
pub(crate) struct Recorded<E: Send + Sync + 'static>(pub Vec<E>);

fn record<E: Event + Clone>(world: &mut World, event: &E) {
    if !world.contains_resource::<Recorded<E>>() {
        world.insert_resource(Recorded::<E>(Vec::new()));
    }
    world.resource_mut::<Recorded<E>>().0.push(event.clone());
}

const TEST_PLUGIN: Plugin = Plugin {
    name: "test-world-play",
    api: 1,
    build: |r| {
        r.add(crate::PLUGIN);
        r.on_event(record::<crate::CharAmusementEnded>);
        r.on_event(record::<crate::CharAmusementTeamSwitch>);
        r.on_event(record::<crate::ChessDungeonSettled>);
        r.on_event(record::<crate::FleurFairDungeonFinished>);
        r.on_event(record::<crate::FleurFairDungeonWon>);
        r.on_event(record::<crate::GalleryStarted>);
        r.on_event(record::<crate::GallerySettled>);
        r.on_event(record::<crate::HideAndSeekDisappeared>);
        r.on_event(record::<crate::HideAndSeekEnded>);
        r.on_event(record::<crate::HideAndSeekEntered>);
        r.on_event(record::<crate::MechanicusDungeonSettled>);
        r.on_event(record::<crate::ScenePlayBattleSettled>);
        r.on_event(record::<crate::ScenePlayBattleToggled>);
        r.on_event(record::<crate::SealBattleEnded>);
    },
};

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

    let listed = vm
        .lua()
        .create_function(|_, (context, config): (Table, u32)| {
            let group_id: u32 = context.get("group_id")?;
            host(&context, |world: &mut World| {
                let mut groups = world.query::<(Entity, &Group)>();
                let group = groups
                    .iter(world)
                    .find(|(_, held)| held.key.group.0 == group_id)
                    .map(|(group, _)| group);

                group.is_some_and(|group| {
                    member(world, group, MemberKind::Gadget, ConfigId(config)).is_some()
                })
            })
        })
        .map_err(|error| LuaError::Runtime { path: "probe".into(), message: error.to_string() })?;

    vm.install_global("Listed", Value::Function(listed))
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

fn scene_tables() -> SceneTables {
    let scene = |id| SceneRow {
        id,
        scene_type: SceneType::World,
        ..SceneRow::default()
    };
    SceneTables {
        scenes: ResourceTable::from_rows(
            "SceneExcelConfigData.json",
            vec![scene(BIG_WORLD), scene(OTHER_SCENE)],
        )
        .unwrap(),
        ..SceneTables::default()
    }
}

fn galleries() -> Vec<GalleryRow> {
    let row = |id: GalleryId, gallery_type: &str, scene_id| GalleryRow {
        id: id.0,
        gallery_type: gallery_type.to_owned(),
        scene_id,
        control_group_id: CONTROL_GROUP,
        ..GalleryRow::default()
    };
    let luminance = |id| GalleryRow {
        can_interrupt_by_client: true,
        duration_secs: 150,
        param: vec![
            "7:100,9:100".to_owned(),
            "8:500".to_owned(),
            "300".to_owned(),
            String::new(),
        ],
        ..row(id, "GALLERY_TYPE_LUMINANCE_STONE_CHALLENGE", BIG_WORLD)
    };
    let timed = |id, gallery_type, duration_secs, param: [&str; 4]| GalleryRow {
        duration_secs,
        param: param.map(str::to_owned).to_vec(),
        ..row(id, gallery_type, BIG_WORLD)
    };

    vec![
        GalleryRow {
            can_interrupt_by_client: true,
            duration_secs: 60,
            revive_point_group_id: CONTROL_GROUP,
            revive_point_config_id: ConfigId(901),
            ability_group_list: vec![START_GROUP.to_owned()],
            team_ability_group_list: vec![TEAM_START_GROUP.to_owned()],
            selectable_ability_groups: PICKS.map(str::to_owned).to_vec(),
            selectable_team_ability_group_list: vec![TEAM_PICK.to_owned()],
            group_id: vec![CONTROL_GROUP],
            ..row(TIMED, "GALLERY_TYPE_GENERAL", BIG_WORLD)
        },
        GalleryRow {
            is_enable_single_prepare: true,
            single_prepare_secs: 10,
            revive_point_group_id: CONTROL_GROUP,
            revive_point_config_id: ConfigId(901),
            ..row(PREPARED, "GALLERY_TYPE_PHOTO", BIG_WORLD)
        },
        GalleryRow {
            is_enable_mp_prepare: true,
            mp_prepare_secs: 5,
            ..row(MP_PREPARED, "GALLERY_TYPE_PHOTO", BIG_WORLD)
        },
        GalleryRow {
            is_enable_mp_prepare: true,
            ..row(MP_PREPARED_ZERO, "GALLERY_TYPE_PHOTO", BIG_WORLD)
        },
        row(ELSEWHERE, "GALLERY_TYPE_GENERAL", OTHER_SCENE),
        row(HOME, "GALLERY_TYPE_HOME_BALLOON", SceneId(0)),
        GalleryRow {
            is_enable_single_prepare: true,
            single_prepare_secs: 10,
            ..luminance(PREPARED_LUMINANCE)
        },
        luminance(LUMINANCE),
        row(HANDBALL, "GALLERY_TYPE_HANDBALL", BIG_WORLD),
        row(FOOTBALL, "GALLERY_TYPE_CHAR_AMUSE_FOOT_BALL", BIG_WORLD),
        row(HIDE_GALLERY, "GALLERY_TYPE_HIDE_AND_SEEK", BIG_WORLD),
        timed(
            BALLOON,
            "GALLERY_TYPE_BALLOON",
            150,
            [
                "70350172:0,70350173:20,70350174:100,70350175:-50",
                "3",
                "1:1.2,5:1.5",
                "",
            ],
        ),
        timed(
            FALL,
            "GALLERY_TYPE_FALL",
            150,
            [
                "70360137:35,70360138:200,70360139:400",
                "70360139",
                "10",
                "",
            ],
        ),
        timed(
            FLOWER,
            "GALLERY_TYPE_CATCH_FLOWER",
            93,
            ["200", "1:1;2:1.2;3:1.4;4:1.6", "", ""],
        ),
        timed(
            BROKEN_FLOOR,
            "GALLERY_TYPE_BROKEN_FLOOR",
            63,
            ["", "", "", ""],
        ),
        timed(BULLET, "GALLERY_TYPE_BULLET_GAME", 63, ["", "", "", ""]),
        timed(
            COIN_COLLECT,
            "GALLERY_TYPE_COIN_COLLECT",
            120,
            ["", "", "", ""],
        ),
        timed(
            LEVELLESS_COIN_COLLECT,
            "GALLERY_TYPE_COIN_COLLECT",
            120,
            ["", "", "", ""],
        ),
        timed(
            BOUNCE_CONJURING,
            "GALLERY_TYPE_BOUNCE_CONJURING",
            180,
            ["", "", "", ""],
        ),
        timed(
            BUOYANT_COMBAT,
            "GALLERY_TYPE_BUOYANT_COMBAT",
            210,
            ["7:55", "8:125", "44,64,84", "1,2,3"],
        ),
        row(
            ELECTROHERCULES,
            "GALLERY_TYPE_ELECTROHERCULES_BATTLE",
            BIG_WORLD,
        ),
        timed(MASTER, "GALLERY_TYPE_SWORD_WAY", 420, ["", "", "", ""]),
        row(MUSKET, "GALLERY_TYPE_MUSKET_CHALLENGE", BIG_WORLD),
        row(SNIPER, "GALLERY_TYPE_ROBOT_SNIPER", BIG_WORLD),
        timed(HUNT_FIRST, HUNTING, 300, ["", "", "", ""]),
        timed(HUNT_SECOND, HUNTING, 300, ["", "", "", ""]),
        timed(HUNT_THIRD, HUNTING, 300, ["", "", "", ""]),
        timed(HUNT_NO_STAGE, HUNTING, 300, ["", "", "", ""]),
    ]
}

const HUNTING: &str = "GALLERY_TYPE_VINTAGE_HUNTING";

fn vintage_hunts() -> ResourceTable<VintageHuntingRow> {
    let stage = |id, gallery: GalleryId| VintageHuntingRow {
        id,
        gallery_id: gallery.0,
        ..VintageHuntingRow::default()
    };
    let first = VintageHuntingRow {
        boar_score_list: vec![50, 100, 300],
        ..stage(1, HUNT_FIRST)
    };
    let rows = vec![first, stage(2, HUNT_SECOND), stage(3, HUNT_THIRD)];

    ResourceTable::from_rows("vintage hunts", rows).unwrap()
}

fn vintage_hunting_monsters() -> ResourceTable<VintageHuntingMonsterRow> {
    let foxes = VintageHuntingMonsterRow {
        id: FOX_TYPE,
        monster_id_list: vec![MonsterId(FOX), MonsterId(FOX_KIT)],
    };
    ResourceTable::from_rows("vintage hunting monsters", vec![foxes]).unwrap()
}

fn coin_collect_levels() -> ResourceTable<CoinCollectLevelRow> {
    let level = CoinCollectLevelRow {
        id: 1,
        gallery_id: COIN_COLLECT.0,
        total_balloons_num: 40,
        skill_no_list: vec![COIN_SKILL, 2],
    };
    ResourceTable::from_rows("coin collect levels", vec![level]).unwrap()
}

fn coin_collect_skills() -> ResourceTable<CoinCollectSkillRow> {
    let skill = CoinCollectSkillRow {
        id: COIN_SKILL,
        ability_name: COIN_SKILL_GROUPS.map(str::to_owned).to_vec(),
        ..CoinCollectSkillRow::default()
    };
    ResourceTable::from_rows("coin collect skills", vec![skill]).unwrap()
}

/// Trial 6003 lends avatar 10000003, 6044 lends 10000044 and 6035 lends 10000035.
fn trials() -> Vec<TrialAvatarRow> {
    let trial = |id, avatar_id| TrialAvatarRow {
        trial_avatar_id: id,
        trial_avatar_param_list: vec![avatar_id, 90],
        ..TrialAvatarRow::default()
    };
    vec![
        trial(6003, 10000003),
        trial(6044, 10000044),
        trial(6035, 10000035),
    ]
}

/// Stage 1 runs levels 9, 11 and 13 on galleries 28009, 28011 and 28013, and stage 5 is random.
pub(crate) fn char_amusement() -> CharAmusementTables {
    let level = |level_id, gallery_id, trials: &[u32]| CharAmusementLevelRow {
        level_id,
        gallery_id,
        trial_avatar_list: trials.to_vec(),
        ..CharAmusementLevelRow::default()
    };

    let stage = |stage_id, level_list: &[u32]| CharAmusementStageRow {
        stage_id,
        level_list: level_list.to_vec(),
        ..CharAmusementStageRow::default()
    };

    let levels = vec![
        level(9, 28009, &[6003, 6044]),
        level(11, 28011, &[6035]),
        level(13, 28013, &[]),
    ];
    let stages = vec![
        stage(1, &[9, 11, 13]),
        stage(NO_TRIAL_STAGE, &[13, 9]),
        stage(5, &[]),
    ];

    CharAmusementTables {
        levels: ResourceTable::from_rows("levels", levels).unwrap(),
        stages: ResourceTable::from_rows("stages", stages).unwrap(),
        ..CharAmusementTables::default()
    }
}

fn hide_and_seek() -> HideAndSeekTables {
    use HideAndSeekCamp::{Hunter, Prey};
    use HideAndSeekSlot::{Common, Skill1, Skill2};

    let map = HideAndSeekMapRow {
        id: HIDE_MAP,
        gallery_id: HIDE_GALLERY.0,
        group_id: CONTROL_GROUP,
        scene_id: BIG_WORLD,
        duration_list: vec![10, 70, 40, 240, 20],
        transport_point_list: vec![902, 903, 904, 905],
        cond: Vec::new(),
    };

    let skill = |id, skill_category, skill_sub_category| HideAndSeekSkillRow {
        id,
        skill_category,
        skill_sub_category,
        is_default: true,
        skill_id: 0,
        gallery_ability_group_index: None,
    };

    let skills = vec![
        skill(HUNTER_SKILLS[0], Hunter, Common),
        skill(HUNTER_SKILLS[1], Hunter, Skill1),
        skill(PREY_SKILLS[0], Prey, Common),
        skill(PREY_SKILLS[2], Prey, Skill2),
    ];
    let basic = HideAndSeekBasicRow {
        id: 1,
        activity_id: 5111,
        skill_list: skills.iter().map(|skill| skill.id).collect(),
        map_list: Vec::new(),
    };

    let v4_skill = |id, skill_category, skill_sub_category, is_default| HideAndSeekSkillRow {
        id,
        skill_category,
        skill_sub_category,
        is_default,
        skill_id: 0,
        gallery_ability_group_index: None,
    };

    let v4_skills = vec![
        v4_skill(1, Hunter, Common, false),
        v4_skill(2, Hunter, Common, true),
        v4_skill(3, Hunter, Common, false),
        v4_skill(4, Hunter, Skill1, true),
        v4_skill(5, Hunter, Skill2, false),
        v4_skill(6, Hunter, Skill2, true),
        v4_skill(7, Hunter, Skill2, false),
        v4_skill(8, Prey, Common, true),
        v4_skill(9, Prey, Common, false),
        v4_skill(10, Prey, Skill1, true),
        v4_skill(11, Prey, Skill2, true),
    ];

    HideAndSeekTables {
        maps: ResourceTable::from_rows("maps", vec![map]).unwrap(),
        skills: ResourceTable::from_rows("skills", skills).unwrap(),
        basics: ResourceTable::from_rows("basics", vec![basic]).unwrap(),
        v4_skills: ResourceTable::from_rows("v4 skills", v4_skills).unwrap(),
    }
}

/// Every test group, each with one target ability the test pack has no config for.
fn ability_groups() -> AbilityGroupTable {
    let names = [
        START_GROUP,
        TEAM_START_GROUP,
        PICKS[0],
        PICKS[1],
        TEAM_PICK,
        COIN_SKILL_GROUPS[0],
        COIN_SKILL_GROUPS[1],
        FLEUR_GROUPS[0],
        FLEUR_GROUPS[1],
        MP_PLAY_AVATAR_GROUP,
        MP_PLAY_GROUP,
    ];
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

fn chess() -> ChessTables {
    let map = ChessMapRow {
        chess_map_id: CHESS_MAP,
        dungeon_id: DUNGEON.0,
        is_teach_map: true,
        build_gear_limit: CHESS_TOWER_LIMIT,
        ..ChessMapRow::default()
    };
    let level = |level, initial_build, home_hp| ChessLevelRow {
        level,
        initial_build,
        home_hp,
        card_count: CHESS_OFFER as u32,
        card_cost: CHESS_REFRESH_COST,
        fortune_list: vec![100, 0, 0],
        free_card_count: 1,
        ..ChessLevelRow::default()
    };
    let levels = vec![
        level(1, CHESS_INITIAL_BUILD[0], 20),
        level(2, CHESS_INITIAL_BUILD[1], 25),
    ];

    ChessTables {
        maps: ResourceTable::from_rows("ActivityChessMapExcelConfigData.json", vec![map]).unwrap(),
        levels: ResourceTable::from_rows("ActivityChessLevelExcelConfigData.json", levels).unwrap(),
        cards: ResourceTable::from_rows("ActivityChessCardExcelConfigData.json", chess_cards())
            .unwrap(),
        gears: ResourceTable::from_rows("ActivityChessGearExcelConfigData.json", chess_gears())
            .unwrap(),
        ..ChessTables::default()
    }
}

fn chess_gears() -> Vec<ChessGearRow> {
    let gear = |gear_id, gadget_id, build_cost, demolition_refund| ChessGearRow {
        gear_id,
        gadget_id,
        build_cost,
        demolition_refund,
        init_level: 1,
        ..ChessGearRow::default()
    };
    let rotating = ChessGearRow {
        is_enable_rotate: true,
        build_limit: 1,
        ..gear(CHESS_GEARS[1], CHESS_ROTATING_TOWER, 300, 100)
    };
    let banned = ChessGearRow {
        ban_dungeon_list: vec![DUNGEON.0],
        ..gear(CHESS_GEARS[2], 70350282, 500, 400)
    };

    vec![
        gear(CHESS_GEARS[0], CHESS_TOWER, 500, 400),
        rotating,
        banned,
        gear(CHESS_UNKNOWN_GEAR, 70359999, 500, 400),
    ]
}

fn chess_cards() -> Vec<ChessCardRow> {
    let strengthen = ChessCardRow {
        id: CHESS_CARD,
        card_type: ChessCardType::Strengthen,
        cost_points: 300,
        need_chess_level: 1,
        card_count: 3,
        is_can_attach_curse: true,
        is_show_on_pick: true,
        tag: ChessCardTag::Water,
        effect: ChessCardEffectRow {
            effect_type: ChessCardEffectType::SetSgv,
            effect_param1: 1,
            effect_str_param: "SGV_AttackDamageLevel".to_owned(),
            target_type: ChessCardTarget::Gadgets,
            target_param_list: vec![CHESS_TOWER],
            ..ChessCardEffectRow::default()
        },
        ..ChessCardRow::default()
    };
    let refresh = ChessCardRow {
        id: CHESS_REFRESH_CARD,
        card_type: ChessCardType::Mechanism,
        card_quality_type: ChessCardQuality::Good,
        cost_points: 500,
        need_chess_level: 1,
        card_count: 1,
        is_remove_on_pick: true,
        is_show_on_pick: true,
        tag: ChessCardTag::Other,
        effect: ChessCardEffectRow {
            effect_type: ChessCardEffectType::ModRefreshCost,
            effect_param1: -5000,
            ..ChessCardEffectRow::default()
        },
        ..ChessCardRow::default()
    };
    let curse = ChessCardRow {
        id: CHESS_CURSE,
        curse_weight: 100,
        need_chess_level: 1,
        card_count: 1,
        ..ChessCardRow::default()
    };

    vec![strengthen, refresh, curse]
}

/// Section 1 plays `DUNGEON` with one gallery per room, and section 2's second room weighs nothing.
fn fleur_fair_sections() -> ResourceTable<FleurFairDungeonRow> {
    let section = FleurFairDungeonRow {
        id: 20031,
        activity_id: FLEUR_FAIR_ACTIVITY,
        section_id: 1,
        dungeon_id: DUNGEON,
        energy_grade_list: vec![100, 200, 300],
        initial_energy: 100,
        energy_limit: 500,
        success_reward_id: FLEUR_FAIR_REWARD,
        gallery_weights: FLEUR_FAIR_GALLERIES
            .map(|gallery| BTreeMap::from([(gallery, 50)]))
            .to_vec(),
        ability_groups: vec![vec![13], vec![19], vec![18]],
        ..FleurFairDungeonRow::default()
    };
    let weightless_room = FleurFairDungeonRow {
        id: 20032,
        section_id: 2,
        gallery_weights: vec![BTreeMap::from([(6006, 50)]), BTreeMap::from([(6003, 0)])],
        ..section.clone()
    };
    let sections = vec![section, weightless_room];

    ResourceTable::from_rows("FleurFairDungeonExcelConfigData.json", sections).unwrap()
}

fn activity_ability_groups() -> ResourceTable<ActivityAbilityGroupRow> {
    let row = |index, ability_group: &str| ActivityAbilityGroupRow {
        index,
        activity_id: FLEUR_FAIR_ACTIVITY,
        ability_group: ability_group.to_owned(),
        ..ActivityAbilityGroupRow::default()
    };
    let rows = vec![
        row(13, FLEUR_GROUPS[0]),
        row(19, FLEUR_GROUPS[1]),
        row(18, ""),
    ];

    ResourceTable::from_rows("ActivityAbilityGroupExcelConfigData.json", rows).unwrap()
}

/// `DUNGEON` plays map 1 with entrances 1 and 2 and exit 3, and gears 1 and 2 are `IRODORI_TOWERS`.
fn irodori_chess() -> IrodoriChessTables {
    let map = IrodoriChessMapRow {
        map_id: 1,
        dungeon_id: DUNGEON.0,
        init_building_points: IRODORI_POINTS,
        entrance_point_list: vec![1, 2],
        exit_point_list: vec![3],
        single_gear_limits: BTreeMap::from([(1, 1)]),
        all_gear_limits: Some(14),
        ..IrodoriChessMapRow::default()
    };

    let gear = |gear_id, gadget_id| IrodoriChessGearRow {
        gear_id,
        gadget_id,
        init_level: 1,
        build_cost: Some(IRODORI_GEAR_COST),
        demolition_refund: Some(40),
        ..IrodoriChessGearRow::default()
    };

    let gears = vec![gear(1, IRODORI_TOWERS[0]), gear(2, IRODORI_TOWERS[1])];
    let card = |card_id, effect_type, effect_param1, target_param_list| IrodoriChessCardRow {
        card_id,
        effect: IrodoriChessCardEffectRow {
            effect_type,
            effect_param1,
            target_type: IrodoriChessCardTarget::Gadgets,
            target_param_list,
        },
        ..IrodoriChessCardRow::default()
    };

    let cards = vec![
        card(
            IRODORI_GEAR_NUM_CARD,
            IrodoriChessCardEffectType::AddTargetGearNum,
            1,
            vec![IRODORI_TOWERS[0]],
        ),
        card(
            IRODORI_REFUND_CARD,
            IrodoriChessCardEffectType::ModRefundByCost,
            8000,
            Vec::new(),
        ),
    ];

    IrodoriChessTables {
        maps: ResourceTable::from_rows("IrodoriChessMapExcelConfigData.json", vec![map]).unwrap(),
        gears: ResourceTable::from_rows("IrodoriChessGearExcelConfigData.json", gears).unwrap(),
        cards: ResourceTable::from_rows("IrodoriChessCardExcelConfigData.json", cards).unwrap(),
        ..IrodoriChessTables::default()
    }
}

fn scene_play() -> MpPlayGroupRow {
    MpPlayGroupRow {
        entry_id: SCENE_PLAY_ENTRY,
        play_id: SCENE_PLAY,
        activate_group_list: vec![CONTROL_GROUP],
        born_group_id: CONTROL_GROUP,
        reborn_group_id: CONTROL_GROUP,
        reborn_config_id: ConfigId(903),
        center_pos_list: vec![10.0, 0.0, 10.0],
        center_radius: 250,
        prepare_secs: 20,
        single_prepare_secs: SINGLE_PREPARE.as_secs() as u32,
        is_direct_to_bag: true,
        reward_vec: SCENE_PLAY_DROPS
            .map(|drop_id| MpPlayReward { drop_id: DropId(drop_id), reward_preview: 0 })
            .to_vec(),
        ability_group_list: vec![1, 2, 3],
        server_lua_call_group_list: vec![CONTROL_GROUP],
        ..MpPlayGroupRow::default()
    }
}

fn moving_scene_play() -> MpPlayGroupRow {
    MpPlayGroupRow {
        entry_id: MOVING_PLAY,
        play_id: MOVING_PLAY,
        born_config_id: ConfigId(902),
        safe_group_id: CONTROL_GROUP,
        safe_config_id: ConfigId(901),
        ..scene_play()
    }
}

/// The scene play's rows: one avatar's, every avatar's and one with no name, granting nothing.
fn scene_play_ability_groups() -> Vec<MpPlayAbilityGroupRow> {
    let row = |index, name: &str, avatar_id| MpPlayAbilityGroupRow {
        index,
        ability_group_name: name.to_owned(),
        avatar_id: AvatarId(avatar_id),
    };
    vec![
        row(1, MP_PLAY_AVATAR_GROUP, 10000001),
        row(2, MP_PLAY_GROUP, 0),
        row(3, "", 0),
    ]
}

fn bounce_match() -> MatchRow {
    MatchRow {
        id: BOUNCE_MATCH,
        match_sub_type: "MATCH_SUB_TYPE_BOUNCE_CONJURING".to_owned(),
        ..MatchRow::default()
    }
}

fn scene_play_match() -> MpPlayMatchRow {
    MpPlayMatchRow {
        id: SCENE_PLAY,
        min_players: 2,
        max_players: 4,
        play_type: 3,
        ..MpPlayMatchRow::default()
    }
}

/// Dragon spine's: 600 seconds of budget.
fn dragon_spine_score() -> MpPlayScoreRow {
    MpPlayScoreRow {
        play_type: 3,
        is_calc_score: true,
        param: vec![600, 0, 0],
    }
}

/// The seal, the foundation and every chess and Irodori chess tower.
fn gadget_rows(seal: GadgetRow) -> Vec<GadgetRow> {
    let row = |id, gadget_type: &str| GadgetRow {
        id: GadgetId(id),
        gadget_type: gadget_type.to_owned(),
        ..GadgetRow::default()
    };

    let towers = [
        CHESS_TOWER,
        CHESS_ROTATING_TOWER,
        IRODORI_TOWERS[0],
        IRODORI_TOWERS[1],
    ];
    let mut rows = vec![seal, row(FOUNDATION_GADGET, "Foundation")];
    rows.extend(towers.map(|tower| row(tower, "Gear")));

    rows
}

fn pack() -> ResourcePack {
    let seal = GadgetRow {
        id: SEAL_GADGET,
        gadget_type: "SealGadget".to_owned(),
        ..GadgetRow::default()
    };

    let mut pack = ResourcePack::for_tests("7.2.0");
    pack.set_ability(AbilityTables::default());
    pack.set_avatar(AvatarTables {
        trials: ResourceTable::from_rows("TrialAvatarExcelConfigData.json", trials()).unwrap(),
        ability_groups: ability_groups(),
        ..AvatarTables::default()
    });

    pack.set_activity(ActivityTables {
        char_amusement: char_amusement(),
        hide_and_seek: hide_and_seek(),
        coin_collect_levels: coin_collect_levels(),
        chess: chess(),
        irodori_chess: irodori_chess(),
        fleur_fair_dungeons: fleur_fair_sections(),
        ability_groups: activity_ability_groups(),
        coin_collect_skills: coin_collect_skills(),
        vintage_hunts: vintage_hunts(),
        vintage_hunting_monsters: vintage_hunting_monsters(),
        mechanicus_map_points: ResourceTable::from_rows(
            "MechanicusMapPointExcelConfigData.json",
            vec![MechanicusMapPointRow { id: MECHANICUS_POINT }],
        )
        .unwrap(),
        ..ActivityTables::default()
    });

    pack.set_weapon(WeaponTables::default());
    let chess_params = ConstValueRow {
        name: "CONST_VALUE_CHESS_PARAMS".to_owned(),
        value: vec!["0.6".to_owned()],
    };

    let chess_cards = ConstValueRow {
        name: "CONST_VALUE_CHESS_CARD_CONFIG".to_owned(),
        value: ["0.5", "0", "1:0,1:3"].map(str::to_owned).to_vec(),
    };

    let rotation = ConstValueRow {
        name: "CONST_VALUE_MECHANICUS_ROTATION_PARAM".to_owned(),
        value: ["180", "90", "-180", "90"].map(str::to_owned).to_vec(),
    };

    let consts = vec![chess_params, chess_cards, rotation];
    pack.set_item(ItemTables {
        const_values: ConstValues::from_rows("consts", consts).unwrap(),
        ..ItemTables::default()
    });

    pack.set_scene(scene_tables());
    pack.set_gadget(GadgetTables {
        gadgets: ResourceTable::from_rows("GadgetExcelConfigData.json", gadget_rows(seal)).unwrap(),
        ..GadgetTables::default()
    });

    pack.set_monster(MonsterTables::default());
    pack.set_npc(NpcTables::default());
    pack.set_drops(DropTables::default());
    let dungeon = DungeonRow {
        id: DUNGEON,
        scene_id: BIG_WORLD,
        dungeon_type: "DUNGEON_CHAR_AMUSEMENT".to_owned(),
        ..DungeonRow::default()
    };

    pack.set_dungeon(DungeonTables {
        galleries: ResourceTable::from_rows("GalleryExcelConfigData.json", galleries()).unwrap(),
        dungeons: ResourceTable::from_rows("DungeonExcelConfigData.json", vec![dungeon]).unwrap(),
        mp_play_groups: ResourceTable::from_rows(
            "MpPlayGroupExcelConfigData.json",
            vec![scene_play(), moving_scene_play()],
        )
        .unwrap(),
        mp_play_matches: ResourceTable::from_rows(
            "MpPlayMatchExcelConfigData.json",
            vec![scene_play_match()],
        )
        .unwrap(),
        mp_play_scores: ResourceTable::from_rows(
            "MpPlayScoreExcelConfigData.json",
            vec![dragon_spine_score()],
        )
        .unwrap(),
        mp_play_ability_groups: ResourceTable::from_rows(
            "MpPlayAbilityGroupExcelConfigData.json",
            scene_play_ability_groups(),
        )
        .unwrap(),
        matches: ResourceTable::from_rows("MatchExcelConfigData.json", vec![bounce_match()])
            .unwrap(),
        ..DungeonTables::default()
    });

    pack
}

/// How block 1 lists group 9.
///
/// A `dynamic_load` group loads only while registered.
#[derive(Clone, Copy)]
enum ControlGroupEntry {
    Static,
    Dynamic,
    /// `dynamic_load`, and beyond the load range of the born point.
    DistantDynamic,
}

fn control_script(entry: ControlGroupEntry) -> String {
    match entry {
        ControlGroupEntry::Static => CONTROL_SCRIPT.to_owned(),
        ControlGroupEntry::Dynamic | ControlGroupEntry::DistantDynamic => {
            let suite_end = r#""play_interrupt" }"#;
            assert!(
                CONTROL_SCRIPT.contains(suite_end),
                "the suite's trigger list moved"
            );
            CONTROL_SCRIPT.replace(suite_end, r#""play_interrupt", "will_unload" }"#)
        }
    }
}

fn sources(entry: ControlGroupEntry) -> Vec<(String, Vec<u8>)> {
    let scene = BIG_WORLD.0;
    let group = CONTROL_GROUP.0;
    let (pos, dynamic_load) = match entry {
        ControlGroupEntry::Static => ("x = 10, y = 0, z = 10", ""),
        ControlGroupEntry::Dynamic => ("x = 10, y = 0, z = 10", ", dynamic_load = true"),
        ControlGroupEntry::DistantDynamic => ("x = 1900, y = 0, z = 1900", ", dynamic_load = true"),
    };

    let files = [
        (
            format!("Scene/{scene}/scene{scene}.lua"),
            SCENE_SCRIPT.to_owned(),
        ),
        (
            format!("Scene/{scene}/scene{scene}_block1.lua"),
            format!("groups = {{ {{ id = {group}, pos = {{ {pos} }}{dynamic_load} }} }}"),
        ),
        (
            format!("Scene/{scene}/scene{scene}_group{group}.lua"),
            control_script(entry),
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

fn layout() -> SceneLayout {
    SceneLayout {
        begin: Vec2::new(0.0, 0.0),
        size: Vec2::new(2000.0, 2000.0),
        born_pos: Vec3::new(10.0, 0.0, 10.0),
        born_rot: Vec3::ZERO,
        die_y: -500.0,
    }
}

pub(crate) struct Harness {
    pub world: World,
    registry: Arc<Registry>,
    react: Schedule,
    unread: Vec<Outbound>,
}

impl Harness {
    /// The owner logged in at scene 3's born point, (10, 0, 10), with one avatar.
    pub fn new() -> Self {
        Self::build(ControlGroupEntry::Static)
    }

    /// As `new`, with group 9 `dynamic_load`.
    pub fn with_dynamic_control_group() -> Self {
        Self::build(ControlGroupEntry::Dynamic)
    }

    /// As `with_dynamic_control_group`, with group 9 too far for a reload to load it.
    pub fn with_distant_dynamic_control_group() -> Self {
        Self::build(ControlGroupEntry::DistantDynamic)
    }

    fn build(entry: ControlGroupEntry) -> Self {
        let cache = ScriptCache::preload(sources(entry));
        let sandbox = SandboxSpec {
            constants: [
                open_shen_world_group::consts::SANDBOX_TABLES,
                open_shen_world_gadget::SANDBOX_TABLES,
            ]
            .concat(),
        };

        let mut startup = Vm::new(cache.clone(), &sandbox, VmLimits::default()).unwrap();
        // No unload pass mid-test: it would drop the control group the harness loaded by hand.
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

        let layouts = [(BIG_WORLD, layout()), (OTHER_SCENE, layout())];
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
            unread: Vec::new(),
        };

        harness.restore(OWNER, WorldRole::Owner);
        harness.give_avatar(OWNER);
        let player = harness.player(OWNER);
        let login = LoginEnter { kind: LoginEnterKind::Fresh };
        begin_login_enter(&mut harness.world, player, login).unwrap();
        harness.arrive(OWNER);

        harness
    }

    fn restore(&mut self, uid: Uid, role: WorldRole) {
        self.registry
            .restore_player(&mut self.world, uid, &SaveEnvelope::default(), role)
            .unwrap();
    }

    /// The guest joined at scene 3's born point.
    pub fn add_guest(&mut self) -> Entity {
        self.add_guest_as(GUEST)
    }

    pub fn add_guest_as(&mut self, uid: Uid) -> Entity {
        self.restore(uid, WorldRole::Guest);
        self.give_avatar(uid);
        let player = self.player(uid);
        let arrival = Arrival {
            dest: TransferDest::Born { scene_id: BIG_WORLD },
            reason: TransferReason::TeamJoin,
            from: ArrivalFrom::Elsewhere,
        };

        begin_arrival(&mut self.world, player, arrival).unwrap();
        self.arrive(uid);
        set_mode(&mut self.world, WorldMode::Multi);

        player
    }

    /// `uid` leaves the world through the registry's `Leaving` hooks.
    pub fn leave(&mut self, uid: Uid) {
        self.registry.extract_player(&mut self.world, uid).unwrap();
        self.settle();
    }

    fn give_avatar(&mut self, uid: Uid) {
        let player = self.player(uid);
        let guid = Guid::new(uid, 1);
        let avatar = spawn_object(&mut self.world, player, guid).unwrap();
        let info = SceneAvatarInfo {
            uid: uid.0,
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

    pub fn player(&self, uid: Uid) -> Entity {
        self.world.resource::<PlayerIndex>().get(uid).unwrap()
    }

    pub fn scene(&self) -> Entity {
        scene_entity(&self.world, BIG_WORLD).unwrap()
    }

    pub fn entering(&self, uid: Uid) -> Option<Entering> {
        self.world.get::<Entering>(self.player(uid)).copied()
    }

    /// Runs the four handshake requests of the transfer in progress.
    pub fn arrive(&mut self, uid: Uid) {
        let token = self.entering(uid).expect("a transfer in progress").token.0;
        let ready = EnterSceneReadyReq {
            enter_scene_token: token,
            ..EnterSceneReadyReq::default()
        };

        let ready: EnterSceneReadyRsp = self.request(uid, ready);
        assert_eq!(ready.retcode, 0);
        let init = SceneInitFinishReq {
            enter_scene_token: token,
            ..SceneInitFinishReq::default()
        };

        let init: SceneInitFinishRsp = self.request(uid, init);
        assert_eq!(init.retcode, 0);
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

    /// `uid` moves to `scene_id`'s born point and arrives.
    pub fn transfer(&mut self, uid: Uid, scene_id: SceneId) {
        let player = self.player(uid);
        let dest = TransferDest::Born { scene_id };
        begin_transfer(&mut self.world, player, dest, TransferReason::Gm).unwrap();
        self.settle();
        self.arrive(uid);
    }

    fn ctx(&self, uid: Uid) -> HandlerCtx {
        HandlerCtx {
            uid,
            player: self.player(uid),
            client_seq: open_shen_types::ClientSeq(1),
            sent_ms: None,
        }
    }

    /// Runs the registered notify handler as `uid` sent it, then settles.
    pub fn notify<M: Command>(&mut self, uid: Uid, message: M) {
        let ctx = self.ctx(uid);
        let registry = self.registry.clone();
        let Some(Handler::Notify(handler)) = registry.handler(M::KIND) else {
            panic!("no notify handler for {:?}", M::KIND);
        };

        handler(&mut self.world, &ctx, message.into());
        self.settle();
    }

    /// Runs the registered request handler as `uid` sent it, settles, and decodes the response.
    pub fn request<Q: Command, P: Command>(&mut self, uid: Uid, req: Q) -> P {
        let ctx = self.ctx(uid);
        let registry = self.registry.clone();
        let Some(Handler::Request(handler)) = registry.handler(Q::KIND) else {
            panic!("no request handler for {:?}", Q::KIND);
        };

        let packet = handler(&mut self.world, &ctx, req.into());
        self.settle();

        P::try_from(packet).unwrap_or_else(|_| panic!("the response is not the one asked for"))
    }

    /// Kills `uid`'s one avatar and emits its `AvatarDied` in scene 3.
    pub fn wipe_team(&mut self, uid: Uid) {
        let died = self.kill_team(uid);
        emit(&mut self.world, died);
        self.settle();
    }

    /// Kills `uid`'s one avatar and hands back the `AvatarDied` scene 3 would hear.
    pub fn kill_team(&mut self, uid: Uid) -> AvatarDied {
        let player = self.player(uid);
        let avatar = self.world.get::<ActiveTeam>(player).unwrap().current;
        self.world.get_mut::<Life>(avatar).unwrap().state = LifeState::Dead;

        AvatarDied {
            uid,
            avatar: Guid::new(uid, 1),
            die_type: PlayerDieType::None,
            scene: self.scene(),
            killer: None,
            ability: None,
            team_wiped: true,
        }
    }

    pub fn load_control_group(&mut self) -> Entity {
        let scene = self.scene();
        if let Some(group) = open_shen_world_group::find_group(&self.world, scene, CONTROL_GROUP) {
            return group;
        }

        let group = load_group(&mut self.world, scene, CONTROL_GROUP, GroupOrigin::Block).unwrap();
        self.settle();

        group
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

    /// Clears the outbox, so a test sees only what follows.
    pub fn drain(&mut self) {
        self.world.resource_mut::<Outbox>().take();
        self.unread.clear();
    }
}
