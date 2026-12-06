//! A world from the real plugins, the activities under test, group 7 loaded, a probe.

use std::collections::BTreeMap;
use std::sync::Arc;

use open_shen_ecs::persist::WorldRole;
use open_shen_ecs::prelude::*;
use open_shen_feature_activity::ExhibitionId;
use open_shen_feature_activity::crystal_link::SetUpCrystalLinkTeam;
use open_shen_feature_activity::exhibition::{self, ExhibitionValue};
use open_shen_feature_activity::{ActivityDungeon, RawActivityEntry, apply_calendar};
use open_shen_feature_exploration::group_link::GroupLinkReads;
use open_shen_lua::mlua::{Table, Value};
use open_shen_lua::{LuaError, SandboxSpec, ScriptCache, ScriptEvent, Vm, VmLimits, host};
use open_shen_player_core::avatar::{self, AddNotify};
use open_shen_proto::Packet;
use open_shen_proto::game::{ActionReasonType, VisionType};
use open_shen_resources::{
    AbilityTables, ActivityCondExec, ActivityCondItem, ActivityCondRow, ActivityMistTrialLevelRow,
    ActivityPushTipsRow, ActivityTables, AsterMidDifficultyRow, AvatarRow, AvatarTables,
    BonusTreasureSolutionRow, ChallengeDifficulty, CrystalLinkLevelRow, CrystalLinkTables,
    DropTables, DungeonChallengeRow, DungeonRow, DungeonTables, EffigyChallengeRow,
    EffigyConditionRow, EffigyConditionType, EffigyDifficultyRow, EffigyTables,
    EffigyV2DifficultyRow, EffigyV2LevelRow, ExhibitionKeyType, ExhibitionLuaStorageRow,
    ExhibitionSeriesRow, ExhibitionSeriesType, ExhibitionTables, ExpeditionChallengeRow,
    ExplorationTables, FindHilichurlLevelRow, FindHilichurlRow, FleurFairDungeonRow, FungusBaseRow,
    FungusRow, FungusTables, FungusTrainingDungeonRow, GadgetRow, GadgetTables, GalleryRow,
    GroupLinksBundleRow, HideAndSeekBasicRow, HideAndSeekCamp, HideAndSeekMapRow,
    HideAndSeekSkillRow, HideAndSeekSlot, HideAndSeekTables, ItemTables, LuminanceStageRow,
    MaterialRow, MonsterRow, MonsterTables, NewActivityActionType, NewActivityCondType,
    NewActivityRow, NewActivityType, NpcTables, PlayerExhibitionRow, QuestTables, ResourcePack,
    RewardRow, SceneRow, SceneTables, SlabCampRow, SlabConditionRow, SlabConditionType,
    SlabOneoffDungeonRow, SlabTables, SummerTimeFloatSignalRow, Table as ResourceTable,
    TreasureMapBonusRegionRow, TreasureMapRegionRow, TreasureMapRow, TreasureMapTables,
    TreasureSeelieRegionRow, TypeName, VintagePresentRow, WatcherTables, WeaponRow, WeaponTables,
    WinterCampBattleRow, WinterCampDropGroup, WinterCampExploreRow, WinterCampTables,
};
use open_shen_script::{GadgetCall, call_gadget};
use open_shen_types::{
    AvatarId, ConfigId, DropId, DungeonId, EntityCategory, EntityId, GadgetId, GroupId, Guid,
    ItemCount, ItemId, ItemType, MonsterId, RewardId, SceneId, SceneType, Uid, UnixMillis, Vec2,
    Vec3,
};
use open_shen_world_dungeon::{DungeonDef, DungeonScene};
use open_shen_world_gadget::Monster;
use open_shen_world_group::api::member;
use open_shen_world_group::consts::{EventType, SANDBOX_TABLES};
use open_shen_world_group::event::{GroupEvent, GroupTarget, raise};
use open_shen_world_group::group::GroupOrigin;
use open_shen_world_group::group::{GroupMembers, MemberKind};
use open_shen_world_group::load::{GroupLoadConfig, UnloadReason, load_group, unload_group};
use open_shen_world_group::pool_tide::{FromMonsterPool, load_monster_pools};
use open_shen_world_group::scripts::{MemberLevels, load_scene_scripts};
use open_shen_world_group::{ScriptInputs, VmInstallers};
use open_shen_world_play::gallery::{self, GalleryId};
use open_shen_world_scene::aoi::{Visibility, VisionLevel, VisionSpec, VisionTable, activate_view};
use open_shen_world_scene::authority::AuthorityRule;
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::entity::{
    PlayerOwned, SpawnId, SpawnSpec, Transform, VisionContext, spawn_entities,
};
use open_shen_world_scene::kind::SceneKind;
use open_shen_world_scene::scene::{SceneLayout, SceneLayouts, get_or_spawn_scene_of_kind};
use open_shen_world_scene::team::entities::TeamEntity;
use open_shen_world_scene::team::{CurrentAvatar, OnField};

pub(crate) const OWNER: Uid = Uid(1);
pub(crate) const SUMMER: u32 = 2014;
/// A `SUMMER_TIME` whose one float signal is group 7's config 71001.
pub(crate) const SUMMER_TIME: u32 = 2005;
pub(crate) const SCHEDULE: u32 = 2_014_001;
/// An `EXPEDITION` whose day 1 challenge, id 1, is on group 7.
pub(crate) const EXPEDITION: u32 = 5017;
pub(crate) const PUSH_TIP: u32 = 2_014_001;
/// 2026-11-18 03:00 UTC, an hour before that day's 04:00 reset.
pub(crate) const BEGIN: UnixMillis = UnixMillis(1_794_970_800_000);
pub(crate) const HOUR_MS: u64 = 3_600_000;
/// Group 7's treasure seelie region opens on day 3.
pub(crate) const SEELIE_DAY: u32 = 3;
/// A `MISTTRIAL` whose schedule has a level row for `MIST_DUNGEON` only.
pub(crate) const MIST_TRIAL: u32 = 5022;
pub(crate) const MIST_DUNGEON: DungeonId = DungeonId(7100);
pub(crate) const OTHER_DUNGEON: DungeonId = DungeonId(7101);
pub(crate) const MIST_KEY: &str = "SGV_ABILITY_Mist_Level";
/// A general gallery of scene 3 run by group 7.
pub(crate) const GALLERY: u32 = 70_001;
pub(crate) const FUNGUS: u32 = 2017;
pub(crate) const FUNGUS_ID: u32 = 4;
pub(crate) const FUNGUS_MONSTER: u32 = 26_090_491;
pub(crate) const FUNGUS_TRAINING_DUNGEON: DungeonId = DungeonId(8101);
pub(crate) const FUNGUS_PLOT_DUNGEON: DungeonId = DungeonId(8111);
/// `CHALLENGE_KILL_COUNT`.
const CHALLENGE: u32 = 1;
const GROUP: GroupId = GroupId(7);
pub(crate) const LEVEL_KEY: &str = "Permanent_SumeruNurseryPlay_LevelCount";
pub(crate) const TAGGED_KEY: &str = "is_hunter";
/// Its storage row lists only group 8 and tag 9.
pub(crate) const FOREIGN_KEY: &str = "Permanent_SumeruNurseryPlay_FarmCount";
/// The expedition challenge's reward: a row that resolves to nothing.
const CHALLENGE_REWARD: RewardId = RewardId(1);
const SCENE: SceneId = SceneId(3);

pub(crate) const EFFIGY: u32 = 5014;
pub(crate) const SLAB: u32 = 2004;
pub(crate) const EFFIGY_CHALLENGE: u32 = 1;
pub(crate) const EFFIGY_DUNGEON: DungeonId = DungeonId(4030);
/// 300 seconds.
pub(crate) const TIME_PICK: u32 = 21;
/// `MONSTER_AFFIX` on `POOL`.
pub(crate) const MONSTER_PICK: u32 = 58;
pub(crate) const MONSTER_AFFIX: u32 = 5014;
/// One tag 2 monster; group 7 has two tag 2 points and a tag 3 one between them.
pub(crate) const POOL: u32 = 15_007;
pub(crate) const FIRST_POINT: u32 = 50;
pub(crate) const SECOND_POINT: u32 = 52;
const POOL_MONSTER: MonsterId = MonsterId(26_050_501);
pub(crate) const V2_CHALLENGE_DUNGEON: DungeonId = DungeonId(4048);
pub(crate) const V2_NORMAL_DUNGEON: DungeonId = DungeonId(4052);
pub(crate) const LOOP_DUNGEON: DungeonId = DungeonId(7223);
/// 600 seconds.
pub(crate) const SLAB_LIMIT_PICK: u32 = 1;
/// Group 7's camp gadget, in no suite.
pub(crate) const CAMP_GADGET: u32 = 60;
const CAMP_GADGET_ID: GadgetId = GadgetId(70_210_114);
pub(crate) const CAMP_REWARD: u32 = 3_031_008;
pub(crate) const ONEOFF_DUNGEON: DungeonId = DungeonId(7201);
pub(crate) const ONEOFF_REWARD: u32 = 3_015_101;
/// 7.2's first Aster mid difficulty.
pub(crate) const ASTER_DIFFICULTY: u32 = 1;
pub(crate) const ASTER_REWARD: u32 = 9101;
pub(crate) const ASTER_DROP: DropId = DropId(210_010_000);
const WEEK_MS: u64 = 7 * 24 * HOUR_MS;

/// A `SEA_LAMP_2_4`, official's Lantern Rite.
pub(crate) const LANTERN: u32 = 2010;
pub(crate) const VINTAGE: u32 = 2016;
/// Stage 1, open on day 1, on group 7.
pub(crate) const PRESENT: u32 = 1;
/// Stage 2, open on day 5.
pub(crate) const LATE_PRESENT: u32 = 2;
/// Stage 1, on group 7; its reward overflows `OVERFLOW_ITEM`'s stack.
pub(crate) const FULL_PRESENT: u32 = 3;
const OVERFLOW_REWARD: RewardId = RewardId(2);
const OVERFLOW_ITEM: ItemId = ItemId(104_001);
pub(crate) const LUMINANCE: u32 = 5079;
/// Stage 1's bundle, on group 7 and `UNLOADED_GROUP`; stage 2's bundle is on no group.
const STAGE_BUNDLE: u32 = 50_790_101;
/// No script holds it, so it never loads.
pub(crate) const UNLOADED_GROUP: u32 = 9;
pub(crate) const ROGUELIKE: u32 = 2008;
pub(crate) const ROGUE_DIARY: u32 = 2013;
/// A `TREASURE_MAP` whose one spot and one bonus spot are group 7.
pub(crate) const TREASURE_MAP: u32 = 5011;
pub(crate) const TREASURE_SOLUTION: [u32; 3] = [1, 0, 1];
pub(crate) const TREASURE_SPOT_TOKENS: u32 = 20;
pub(crate) const TREASURE_TOKEN_DROP: u32 = 200_020_003;
pub(crate) const TREASURE_SPOT_GADGET: u32 = CAMP_GADGET;
/// Group 7's points that pool 1004's tag 2 and tag 3 monsters take.
pub(crate) const TREASURE_POINTS: [u32; 2] = [50, 51];
/// A `WINTER_CAMP` whose explores 1 and 2 are on group 7, both open from day 1.
pub(crate) const WINTER_CAMP: u32 = 2009;
pub(crate) const WINTER_EXPLORE_BUNDLES: [u32; 2] = [20_090_102, 20_090_103];
pub(crate) const WINTER_BATTLE_BUNDLE: u32 = 20_090_201;
const WINTER_OPEN_COND: u32 = 2_009_005;
/// Group 7's two gadgets, its snow drifts.
pub(crate) const WINTER_DRIFTS: [u32; 2] = [60, 61];
/// A `FIND_HILICHURL` whose day 1 level is group 7 and day 2 level group 8.
pub(crate) const HILICHURL: u32 = 5024;
pub(crate) const CRYSTAL_LINK: u32 = 5067;
const AVATAR: AvatarId = AvatarId(10_000_021);
const AVATAR_WEAPON: ItemId = ItemId(11_301);
/// A `DIG`; group 7's bundle is `STAGE_BUNDLE`, its hint group placed at `DIG_HINT_POS`.
pub(crate) const DIG: u32 = 5049;
pub(crate) const DIG_BUNDLE: u32 = STAGE_BUNDLE;
pub(crate) const DIG_HINT_POS: Vec3 = Vec3::new(10.0, 0.0, 20.0);
const DIG_HINT_GROUP: GroupId = GroupId(11);
/// 7.2's hide and seek activity; only its hunter skills carry a gallery index, unlike 7.2.
pub(crate) const HIDE_AND_SEEK: u32 = 5111;
pub(crate) const FLEUR_FAIR: u32 = 2003;
const FLEUR_FAIR_CONDS: [u32; 2] = [2_003_001, 2_003_002];
/// Map 1001039's row, moved onto group 7 with no transport points.
pub(crate) const HIDE_MAP: u32 = 1_001_039;

const SCENE_3: &str = "
scene_config = {
    begin_pos = { x = 0.0, z = 0.0 },
    size = { x = 2000.0, z = 2000.0 },
    vision_anchor = { x = 0.0, z = 0.0 }
}
blocks = { 1 }
block_rects = { { min = { x = 0.0, z = 0.0 }, max = { x = 2000.0, z = 2000.0 } } }
";

/// Group 8 stays unloaded.
const BLOCK: &str =
    "groups = { { id = 7, pos = { x = 150, y = 0, z = 150 }, group_tag_list = { 3 } },
    { id = 8, pos = { x = 1500, y = 0, z = 1500 } } }";

/// `EVENT_LUA_NOTIFY` and `EVENT_CHALLENGE_FAIL` run `action_call`.
const GROUP_7: &str = "\
triggers = { { config_id = 100, name = \"call\", event = EventType.EVENT_LUA_NOTIFY, source = \"\",
    action = \"action_call\", trigger_count = 0 },
  { config_id = 101, name = \"fail\", event = EventType.EVENT_CHALLENGE_FAIL, source = \"\",
    action = \"action_call\", trigger_count = 0 } }
gadgets = { { config_id = 60, gadget_id = 70210114, pos = { x = 150, y = 0, z = 150 },
    rot = { x = 0, y = 0, z = 0 }, level = 1 },
  { config_id = 61, gadget_id = 70210114, pos = { x = 151, y = 0, z = 150 },
    rot = { x = 0, y = 0, z = 0 }, level = 1 } }
monster_pools = { { pool_id = 1004, rand_weight = 100 } }
points = {
    { config_id = 52, pos = { x = 152, y = 0, z = 150 }, rot = { x = 0, y = 0, z = 0 }, tag = 2 },
    { config_id = 51, pos = { x = 151, y = 0, z = 150 }, rot = { x = 0, y = 0, z = 0 }, tag = 3 },
    { config_id = 50, pos = { x = 150, y = 0, z = 150 }, rot = { x = 0, y = 0, z = 0 }, tag = 2 },
}
init_config = { suite = 1 }
suites = { { triggers = { \"call\", \"fail\" }, rand_weight = 100 } }
";

const POOLS: &str = "pools = { { pool_id = 15007, monsters = {
    { config_id = 15007001, monster_id = 26050501, tag = 2, pos = { x = 0, y = 0, z = 0 },
      rot = { x = 0, y = 0, z = 0 }, level = 1, affix = { 9 } } } },
  { pool_id = 1004, monsters = {
    { config_id = 1004001, monster_id = 26050501, tag = 2, pos = { x = 0, y = 0, z = 0 },
      rot = { x = 0, y = 0, z = 0 }, level = 1 },
    { config_id = 1004002, monster_id = 26050501, tag = 3, pos = { x = 0, y = 0, z = 0 },
      rot = { x = 0, y = 0, z = 0 }, level = 1 } } } }";

const MEET: VisionContext = VisionContext {
    kind: VisionType::MEET,
    param: 0,
};

const GROUP_8: &str = "init_config = { suite = 1 }\nsuites = { { rand_weight = 100 } }";

/// What `Record(context, value)` wrote, each value through `tostring`.
#[derive(Resource, Debug, Default)]
struct Log(Vec<String>);

/// The crystal link team set-ups the scripts asked the game for.
#[derive(Resource, Debug, Default)]
pub struct TeamSetUps(pub Vec<SetUpCrystalLinkTeam>);

const TEST_PLUGIN: Plugin = Plugin {
    name: "test-script-feature-activity",
    api: 1,
    build: |r| {
        r.add(crate::PLUGIN);
        r.add(open_shen_world_play::PLUGIN);
        r.init_world(|world, _| {
            world.resource_mut::<VmInstallers>().0.push(install_probe);
            world.init_resource::<TeamSetUps>();
        });
        r.on_intent(|world, intent: SetUpCrystalLinkTeam| {
            world.resource_mut::<TeamSetUps>().0.push(intent)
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

/// 069's seam: only the dig bundle's hint group has a place.
fn hint_place(_: &World, group: GroupId) -> Option<(SceneId, Vec3)> {
    (group == DIG_HINT_GROUP).then_some((SCENE, DIG_HINT_POS))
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

/// `CRYSTAL_LINK`'s level 1, open from day 1.
fn crystal_link_tables() -> CrystalLinkTables {
    let level = CrystalLinkLevelRow {
        level_id: 1,
        schedule_id: CRYSTAL_LINK * 1000 + 1,
        open_day: 1,
        ..CrystalLinkLevelRow::default()
    };

    CrystalLinkTables {
        levels: ResourceTable::from_rows("crystal link levels", vec![level]).unwrap(),
        ..CrystalLinkTables::default()
    }
}

fn activities() -> ActivityTables {
    let summer = NewActivityRow {
        activity_id: SUMMER,
        activity_type: TypeName::Known(NewActivityType::SummerTime28),
        ..NewActivityRow::default()
    };
    let tip = ActivityPushTipsRow {
        push_tips_id: PUSH_TIP,
        activity_id: SUMMER,
    };
    let region = |id, open_day, chest_group_id| TreasureSeelieRegionRow {
        id,
        open_day,
        chest_group_id,
        ..TreasureSeelieRegionRow::default()
    };
    let regions = vec![region(1, 5, GroupId(99)), region(2, SEELIE_DAY, GROUP)];
    let signal = SummerTimeFloatSignalRow {
        id: 1,
        group_id: GROUP,
        config_id: ConfigId(71_001),
        mist_zone_id: 1,
        is_transfer_anchor: false,
        relative_order: 1,
    };
    let kind = |activity_id, activity_type| NewActivityRow {
        activity_id,
        activity_type: TypeName::Known(activity_type),
        ..NewActivityRow::default()
    };
    let activities = vec![
        summer,
        kind(EFFIGY, NewActivityType::Effigy),
        kind(SUMMER_TIME, NewActivityType::SummerTime),
        kind(SLAB, NewActivityType::ChannelerSlab),
        kind(EXPEDITION, NewActivityType::Expedition),
        kind(MIST_TRIAL, NewActivityType::Misttrial),
        kind(LANTERN, NewActivityType::SeaLamp24),
        kind(VINTAGE, NewActivityType::Vintage),
        kind(LUMINANCE, NewActivityType::LuminanceStoneChallenge),
        kind(FUNGUS, NewActivityType::FungusFighter),
        kind(ROGUELIKE, NewActivityType::RoguelikeDungeon),
        kind(ROGUE_DIARY, NewActivityType::RogueDiary),
        kind(TREASURE_MAP, NewActivityType::TreasureMap),
        NewActivityRow {
            cond_group: vec![WINTER_OPEN_COND],
            ..kind(WINTER_CAMP, NewActivityType::WinterCamp)
        },
        kind(HILICHURL, NewActivityType::FindHilichurl),
        kind(CRYSTAL_LINK, NewActivityType::CrystalLink),
        kind(DIG, NewActivityType::Dig),
        kind(HIDE_AND_SEEK, NewActivityType::Hideandseek),
        NewActivityRow {
            cond_group: FLEUR_FAIR_CONDS.to_vec(),
            ..kind(FLEUR_FAIR, NewActivityType::FleurFair)
        },
    ];
    let challenge = ExpeditionChallengeRow {
        id: 1,
        group_id: GROUP,
        unlock_time: 0,
        reward_id: CHALLENGE_REWARD,
    };
    let level = ActivityMistTrialLevelRow {
        id: 16,
        schedule_id: MIST_TRIAL * 1000 + 1,
        dungeon_id: MIST_DUNGEON,
        server_global_value_key: MIST_KEY.to_owned(),
        ..ActivityMistTrialLevelRow::default()
    };
    let fungus = FungusRow {
        id: FUNGUS_ID,
        camp_id: 5,
        capture_monster_id: MonsterId(FUNGUS_MONSTER),
        config_id: 10_001_026,
        ..FungusRow::default()
    };
    let fungus_base = FungusBaseRow {
        activity_id: FUNGUS,
        fungus_fighter_team_num: 4,
        ..FungusBaseRow::default()
    };
    let training = FungusTrainingDungeonRow {
        dungeon_id: FUNGUS_TRAINING_DUNGEON,
        point_config_id_list: vec![2001, 2002],
        backup_fungus_num: 1,
        ..FungusTrainingDungeonRow::default()
    };
    let hilichurl = FindHilichurlRow {
        activity_id: HILICHURL,
        level_ids: vec![1, 2],
        ..FindHilichurlRow::default()
    };
    let hilichurl_level = |id, group_id| FindHilichurlLevelRow {
        id,
        day_index: id,
        group_id,
    };
    let hilichurl_levels = vec![hilichurl_level(1, GROUP), hilichurl_level(2, GroupId(8))];
    let aster = AsterMidDifficultyRow {
        id: ASTER_DIFFICULTY,
        drop_id: ASTER_DROP,
        reward_id: RewardId(ASTER_REWARD),
        resin: 20,
        ..AsterMidDifficultyRow::default()
    };
    let mut conds = fleur_fair_conds();
    conds.push(winter_open_cond());
    ActivityTables {
        activities: ResourceTable::from_rows("activities", activities).unwrap(),
        aster_mid_difficulties: ResourceTable::from_rows("aster mid", vec![aster]).unwrap(),
        expedition_challenges: ResourceTable::from_rows("challenges", vec![challenge]).unwrap(),
        mist_trial_levels: ResourceTable::from_rows("mist trial levels", vec![level]).unwrap(),
        push_tips: ResourceTable::from_rows("push tips", vec![tip]).unwrap(),
        treasure_seelie_regions: ResourceTable::from_rows("regions", regions).unwrap(),
        summer_time_float_signals: ResourceTable::from_rows("signals", vec![signal]).unwrap(),
        vintage_presents: ResourceTable::from_rows("presents", presents()).unwrap(),
        luminance_stages: ResourceTable::from_rows("stages", stages()).unwrap(),
        effigy: effigy_tables(),
        slab: slab_tables(),
        crystal_link: crystal_link_tables(),
        fungus: FungusTables {
            fungus: ResourceTable::from_rows("fungus", vec![fungus]).unwrap(),
            bases: ResourceTable::from_rows("bases", vec![fungus_base]).unwrap(),
            training_dungeons: ResourceTable::from_rows("trainings", vec![training]).unwrap(),
            ..FungusTables::default()
        },
        conds: ResourceTable::from_rows("conds", conds).unwrap(),
        find_hilichurls: ResourceTable::from_rows("hilichurls", vec![hilichurl]).unwrap(),
        find_hilichurl_levels: ResourceTable::from_rows("levels", hilichurl_levels).unwrap(),
        treasure_map: treasure_map_tables(),
        winter_camp: winter_camp_tables(),
        hide_and_seek: hide_and_seek_tables(),
        exhibition: exhibition_tables(),
        fleur_fair_dungeons: fleur_fair_sections(),
        ..ActivityTables::default()
    }
}

/// Group 7 writes `LEVEL_KEY` by id and `TAGGED_KEY` by its tag 3; only group 8 writes the third.
fn exhibition_tables() -> ExhibitionTables {
    let exhibition = |id, series_id, key: &str| PlayerExhibitionRow {
        id,
        series_id,
        key_type: ExhibitionKeyType::Lua,
        trigger_key: key.to_owned(),
        replaceable: 0,
        accumulable: 0,
        is_disuse: false,
        param: Vec::new(),
    };
    let exhibitions = vec![
        exhibition(11_601_101, 11601, LEVEL_KEY),
        exhibition(11_601_103, 11601, TAGGED_KEY),
        exhibition(11_601_104, 11601, FOREIGN_KEY),
        exhibition(11_401_108, 11401, "Activity_SummerTimeV2_Kazuha_Guide1"),
        exhibition(10_401_003, 10401, "SLC_Activity_BlitzRush_WeakTrigger"),
    ];
    let series = |series_id, series_type, open_param| ExhibitionSeriesRow {
        series_id,
        series_type,
        open_param,
        refresh_each_time: false,
    };
    let series = vec![
        series(11601, ExhibitionSeriesType::Permanent, 0),
        series(11401, ExhibitionSeriesType::Activity, SUMMER),
        series(10401, ExhibitionSeriesType::Dungeon, OTHER_DUNGEON.0),
    ];
    let storage = |id, key: &str, group_ids, group_tags| ExhibitionLuaStorageRow {
        id,
        key: key.to_owned(),
        scene_ids: vec![SceneId(3)],
        group_ids,
        group_tags,
    };
    let storage = vec![
        storage(202, LEVEL_KEY, vec![GROUP], Vec::new()),
        storage(130, TAGGED_KEY, Vec::new(), vec![3]),
        storage(203, FOREIGN_KEY, vec![GroupId(8)], vec![9]),
    ];
    ExhibitionTables::new(exhibitions, series, storage, Vec::new()).unwrap()
}

/// Section 1 opens on day 1, section 2 on day 4.
fn fleur_fair_conds() -> Vec<ActivityCondRow> {
    let open = |cond_id, open_day: &str, section: &str| ActivityCondRow {
        cond_id,
        items: vec![ActivityCondItem {
            cond_type: TypeName::Known(NewActivityCondType::DaysGreatEqual),
            params: vec![open_day.into()],
        }],
        meet_exec: vec![ActivityCondExec {
            exec_type: TypeName::Known(NewActivityActionType::FleurFairOpenDungeonSection),
            param: vec![section.to_owned()],
        }],
        ..ActivityCondRow::default()
    };
    let [first, second] = FLEUR_FAIR_CONDS;

    vec![open(first, "1", "1"), open(second, "4", "2")]
}

fn fleur_fair_sections() -> ResourceTable<FleurFairDungeonRow> {
    let section = |id, section_id| FleurFairDungeonRow {
        id,
        activity_id: FLEUR_FAIR,
        section_id,
        ..FleurFairDungeonRow::default()
    };

    ResourceTable::from_rows("sections", vec![section(20031, 1), section(20032, 2)]).unwrap()
}

fn treasure_map_tables() -> TreasureMapTables {
    let map = TreasureMapRow {
        activity_id: TREASURE_MAP,
        spot_revise_level_id: 0,
        unit_token_drop_id: TREASURE_TOKEN_DROP,
        ..TreasureMapRow::default()
    };
    let region = TreasureMapRegionRow {
        id: 1,
        group_list: vec![GROUP],
        spot_num_list: vec![1],
        token_num_list: vec![TREASURE_SPOT_TOKENS],
        ..TreasureMapRegionRow::default()
    };
    let bonus = TreasureMapBonusRegionRow {
        id: 1,
        group_id: GROUP,
        ..TreasureMapBonusRegionRow::default()
    };
    let solution = BonusTreasureSolutionRow {
        id: 1,
        solution: TREASURE_SOLUTION.to_vec(),
    };
    TreasureMapTables {
        maps: ResourceTable::from_rows("maps", vec![map]).unwrap(),
        regions: ResourceTable::from_rows("regions", vec![region]).unwrap(),
        bonus_regions: ResourceTable::from_rows("bonus regions", vec![bonus]).unwrap(),
        bonus_solutions: ResourceTable::from_rows("solutions", vec![solution]).unwrap(),
    }
}

/// Official's server cond opening the winter camp's explores and battles from day 1.
fn winter_open_cond() -> ActivityCondRow {
    let open = |action| ActivityCondExec {
        exec_type: TypeName::Known(action),
        param: Vec::new(),
    };
    ActivityCondRow {
        cond_id: WINTER_OPEN_COND,
        items: vec![ActivityCondItem {
            cond_type: TypeName::Known(NewActivityCondType::DaysGreatEqual),
            params: vec!["1".into()],
        }],
        meet_exec: vec![
            open(NewActivityActionType::OpenWinterCampExplore),
            open(NewActivityActionType::OpenWinterCampBattle),
        ],
        ..ActivityCondRow::default()
    }
}

fn winter_camp_tables() -> WinterCampTables {
    let [first, second] = WINTER_EXPLORE_BUNDLES;
    let explore = |id, group_link_id| WinterCampExploreRow {
        id,
        group_id: GROUP,
        group_link_id,
        open_day: 1,
        priority: id,
        drop_groups: vec![WinterCampDropGroup {
            drop_id: vec![21_801_001],
        }],
    };
    let battle = WinterCampBattleRow {
        id: 1,
        group_link_id: WINTER_BATTLE_BUNDLE,
        open_day: 1,
        priority: 1,
        ..WinterCampBattleRow::default()
    };
    WinterCampTables {
        explores: ResourceTable::from_rows("explores", vec![explore(1, first), explore(2, second)])
            .unwrap(),
        battles: ResourceTable::from_rows("battles", vec![battle]).unwrap(),
        ..WinterCampTables::default()
    }
}

/// Defaults hunter 11, 3, 5 (indexes 111, 103, 105) and prey 7, 9, 10 (none); v4 31 names 4.
fn hide_and_seek_tables() -> HideAndSeekTables {
    use HideAndSeekCamp::{Hunter, Prey};
    use HideAndSeekSlot::{Common, Skill1, Skill2};
    let skill = |id, camp, slot, index| HideAndSeekSkillRow {
        id,
        skill_category: camp,
        skill_sub_category: slot,
        is_default: true,
        skill_id: 20_000 + id,
        gallery_ability_group_index: index,
    };
    let skills = vec![
        skill(3, Hunter, Skill1, Some(103)),
        skill(5, Hunter, Skill2, Some(105)),
        skill(7, Prey, Common, None),
        skill(9, Prey, Skill1, None),
        skill(10, Prey, Skill2, None),
        skill(11, Hunter, Common, Some(111)),
        HideAndSeekSkillRow {
            is_default: false,
            ..skill(4, Hunter, Skill1, Some(104))
        },
    ];
    let v4_skill = HideAndSeekSkillRow {
        is_default: false,
        skill_id: 20_004,
        ..skill(31, Hunter, Skill1, None)
    };
    let basic = HideAndSeekBasicRow {
        id: 2,
        activity_id: HIDE_AND_SEEK,
        skill_list: vec![3, 5, 7, 9, 10, 11],
        map_list: Vec::new(),
    };
    let map = HideAndSeekMapRow {
        id: HIDE_MAP,
        gallery_id: 7055,
        group_id: GROUP,
        scene_id: SCENE,
        duration_list: vec![10, 70, 40, 240, 20],
        transport_point_list: Vec::new(),
        cond: Vec::new(),
    };
    HideAndSeekTables {
        maps: ResourceTable::from_rows("maps", vec![map]).unwrap(),
        skills: ResourceTable::from_rows("skills", skills).unwrap(),
        basics: ResourceTable::from_rows("basics", vec![basic]).unwrap(),
        v4_skills: ResourceTable::from_rows("v4 skills", vec![v4_skill]).unwrap(),
    }
}

fn presents() -> Vec<VintagePresentRow> {
    let present = |present_id, open_order, open_day, group, reward_id| VintagePresentRow {
        present_id,
        open_order,
        open_day,
        group_id_list: vec![group],
        reward_id,
    };
    vec![
        present(PRESENT, 1, 1, GROUP, CHALLENGE_REWARD),
        present(LATE_PRESENT, 2, 5, GroupId(8), CHALLENGE_REWARD),
        present(FULL_PRESENT, 1, 1, GROUP, OVERFLOW_REWARD),
    ]
}

fn stages() -> Vec<LuminanceStageRow> {
    let stage = |stage_id, bundle_id| LuminanceStageRow {
        stage_id,
        bundle_id,
        day_index: stage_id,
    };
    vec![stage(1, STAGE_BUNDLE), stage(2, STAGE_BUNDLE + 1)]
}

fn exploration_tables() -> ExplorationTables {
    let bundle = GroupLinksBundleRow {
        id: STAGE_BUNDLE,
        group_list: vec![GROUP, GroupId(UNLOADED_GROUP)],
        hint_group: DIG_HINT_GROUP,
        ..GroupLinksBundleRow::default()
    };
    ExplorationTables {
        group_link_bundles: ResourceTable::from_rows("bundles", vec![bundle]).unwrap(),
        ..ExplorationTables::default()
    }
}

fn effigy_tables() -> EffigyTables {
    let challenge = EffigyChallengeRow {
        id: EFFIGY_CHALLENGE,
        day_index: 1,
        dungeon_id: EFFIGY_DUNGEON,
        conditions: vec![TIME_PICK, MONSTER_PICK],
        ..EffigyChallengeRow::default()
    };
    let difficulty = EffigyDifficultyRow {
        id: 3,
        challenge_id: EFFIGY_CHALLENGE,
        difficulty: ChallengeDifficulty::Hard,
        monster_level: 69,
        ..EffigyDifficultyRow::default()
    };
    let condition = |id, condition_type, condition_param1, pools: &[u32]| EffigyConditionRow {
        id,
        condition_type,
        condition_param1,
        condition_param2: pools.to_vec(),
        ..EffigyConditionRow::default()
    };
    let conditions = vec![
        condition(TIME_PICK, EffigyConditionType::TimeLimit, 300, &[]),
        condition(
            MONSTER_PICK,
            EffigyConditionType::MonsterConfig,
            MONSTER_AFFIX,
            &[POOL],
        ),
    ];
    let level = EffigyV2LevelRow {
        id: 1,
        day_index: 1,
        normal_dungeon_id: V2_NORMAL_DUNGEON,
        challenge_dungeon_id: V2_CHALLENGE_DUNGEON,
        challenge_skill_id_list: vec![11],
        ..EffigyV2LevelRow::default()
    };
    let difficulties = (1..=4)
        .map(|id| EffigyV2DifficultyRow {
            id,
            ..EffigyV2DifficultyRow::default()
        })
        .collect();
    EffigyTables {
        challenges: ResourceTable::from_rows("challenges", vec![challenge]).unwrap(),
        difficulties: ResourceTable::from_rows("difficulties", vec![difficulty]).unwrap(),
        conditions: ResourceTable::from_rows("conditions", conditions).unwrap(),
        v2_levels: ResourceTable::from_rows("v2 levels", vec![level]).unwrap(),
        v2_difficulties: ResourceTable::from_rows("v2 difficulties", difficulties).unwrap(),
        ..EffigyTables::default()
    }
}

fn slab_tables() -> SlabTables {
    let limit = SlabConditionRow {
        id: SLAB_LIMIT_PICK,
        condition_type: SlabConditionType::Limit,
        condition_param1: 600,
        exclusive_id: 1,
        ..SlabConditionRow::default()
    };
    let camp = SlabCampRow {
        id: 33,
        group_id: GROUP,
        reward_id: RewardId(CAMP_REWARD),
        ..SlabCampRow::default()
    };
    let oneoff = SlabOneoffDungeonRow {
        dungeon_id: ONEOFF_DUNGEON,
        reward_id: RewardId(ONEOFF_REWARD),
    };
    SlabTables {
        loop_conditions: ResourceTable::from_rows("loop conditions", vec![limit]).unwrap(),
        camps: ResourceTable::from_rows("camps", vec![camp]).unwrap(),
        oneoff_dungeons: ResourceTable::from_rows("one-offs", vec![oneoff]).unwrap(),
        ..SlabTables::default()
    }
}

fn dungeon_tables() -> DungeonTables {
    let dungeon = |id, dungeon_type: &str| DungeonRow {
        id,
        scene_id: SCENE,
        dungeon_type: dungeon_type.to_owned(),
        ..DungeonRow::default()
    };
    let dungeons = vec![
        dungeon(EFFIGY_DUNGEON, "DUNGEON_EFFIGY"),
        dungeon(V2_CHALLENGE_DUNGEON, "DUNGEON_EFFIGY_CHALLENGE_V2"),
        dungeon(V2_NORMAL_DUNGEON, "DUNGEON_EFFIGY_CHALLENGE_V2"),
        dungeon(ONEOFF_DUNGEON, "DUNGEON_CHANNELLER_SLAB_ONE_OFF"),
        dungeon(LOOP_DUNGEON, "DUNGEON_CHANNELLER_SLAB_LOOP"),
        dungeon(MIST_DUNGEON, ""),
        dungeon(OTHER_DUNGEON, ""),
        dungeon(FUNGUS_TRAINING_DUNGEON, "DUNGEON_FUNGUS_FIGHTER_TRAINING"),
        dungeon(FUNGUS_PLOT_DUNGEON, "DUNGEON_FUNGUS_FIGHTER_PLOT"),
    ];
    let gallery = GalleryRow {
        id: GALLERY,
        gallery_type: "GALLERY_TYPE_GENERAL".to_owned(),
        scene_id: SCENE,
        control_group_id: GROUP,
        ..GalleryRow::default()
    };
    let challenge = DungeonChallengeRow {
        id: CHALLENGE,
        challenge_type: "CHALLENGE_KILL_COUNT".to_owned(),
        ..DungeonChallengeRow::default()
    };
    DungeonTables {
        dungeons: ResourceTable::from_rows("DungeonExcelConfigData.json", dungeons).unwrap(),
        galleries: ResourceTable::from_rows("galleries", vec![gallery]).unwrap(),
        challenges: ResourceTable::from_rows("challenges", vec![challenge]).unwrap(),
        ..DungeonTables::default()
    }
}

fn pack() -> ResourcePack {
    let mut pack = ResourcePack::for_tests("7.2.0");
    pack.set_ability(AbilityTables::default());
    let avatar = AvatarRow {
        id: AVATAR,
        initial_weapon: AVATAR_WEAPON,
        ..AvatarRow::default()
    };
    pack.set_avatar(AvatarTables {
        avatars: ResourceTable::from_rows("avatars", vec![avatar]).unwrap(),
        ..AvatarTables::default()
    });
    let material = MaterialRow {
        id: OVERFLOW_ITEM,
        item_type: ItemType::Material,
        stack_limit: 1,
        ..MaterialRow::default()
    };
    pack.set_item(ItemTables {
        materials: ResourceTable::from_rows("materials", vec![material]).unwrap(),
        ..ItemTables::default()
    });
    let weapon = WeaponRow {
        id: AVATAR_WEAPON,
        ..WeaponRow::default()
    };
    pack.set_weapon(WeaponTables {
        weapons: ResourceTable::from_rows("weapons", vec![weapon]).unwrap(),
        ..WeaponTables::default()
    });
    pack.set_quest(QuestTables::default());
    let reward = RewardRow {
        reward_id: CHALLENGE_REWARD,
        reward_item_list: Vec::new(),
    };
    let overflow = RewardRow {
        reward_id: OVERFLOW_REWARD,
        reward_item_list: vec![ItemCount {
            item: OVERFLOW_ITEM,
            count: 2,
        }],
    };
    pack.set_drops(DropTables {
        rewards: ResourceTable::from_rows("rewards", vec![reward, overflow]).unwrap(),
        ..DropTables::default()
    });
    pack.set_activity(activities());
    pack.set_exploration(exploration_tables());
    pack.set_dungeon(dungeon_tables());
    let camp = GadgetRow {
        id: CAMP_GADGET_ID,
        gadget_type: "GeneralRewardPoint".to_owned(),
        ..GadgetRow::default()
    };
    pack.set_gadget(GadgetTables {
        gadgets: ResourceTable::from_rows("GadgetExcelConfigData.json", vec![camp]).unwrap(),
        ..GadgetTables::default()
    });
    let monster = MonsterRow {
        id: POOL_MONSTER,
        monster_type: "MONSTER_BOSS".to_owned(),
        equips: vec![GadgetId(0), GadgetId(0)],
        ..MonsterRow::default()
    };
    pack.set_monster(MonsterTables {
        monsters: ResourceTable::from_rows("MonsterExcelConfigData.json", vec![monster]).unwrap(),
        ..MonsterTables::default()
    });
    pack.set_npc(NpcTables::default());
    pack.set_watcher(WatcherTables::default());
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
    let controller = format!("function OnTimer(context)\n{call}\nend\n");
    [
        ("Scene/3/scene3.lua", SCENE_3.to_owned()),
        ("Scene/3/scene3_block1.lua", BLOCK.to_owned()),
        (
            "Scene/groups_replacement.lua",
            "replacements = {}".to_owned(),
        ),
        ("Scene/3/scene3_group7.lua", group),
        ("Scene/3/scene3_monster.pool.lua", POOLS.to_owned()),
        ("Scene/3/scene3_group8.lua", GROUP_8.to_owned()),
        ("Gadget/probe.lua", controller),
    ]
    .into_iter()
    .map(|(path, source)| (path.to_owned(), source.into_bytes()))
    .collect()
}

pub(crate) struct Harness {
    pub world: World,
    registry: Arc<Registry>,
    react: Schedule,
    pub scene: Entity,
    pub group: Entity,
    revision: u64,
    entries: BTreeMap<u32, RawActivityEntry>,
}

impl Harness {
    /// Group 7 loaded, its `action_call` running `call`; the owner restored, no calendar yet.
    pub fn new(call: &str) -> Self {
        let cache = ScriptCache::preload(sources(call));
        let sandbox = SandboxSpec {
            constants: SANDBOX_TABLES.to_vec(),
        };
        let mut startup = Vm::new(cache.clone(), &sandbox, VmLimits::default()).unwrap();
        let levels = MemberLevels::default();
        let config = GroupLoadConfig::default();
        let scripts = load_scene_scripts(&mut startup, &[SCENE], &levels, &table(), &config);
        let pools = load_monster_pools(&mut startup);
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
            now: BEGIN,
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
            world.insert_resource(pools.clone());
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
        world.insert_resource(GroupLinkReads {
            group_place: hint_place,
            ..GroupLinkReads::default()
        });
        let scene = get_or_spawn_scene_of_kind(&mut world, SCENE, SceneKind::BigWorld).unwrap();
        let group = load_group(&mut world, scene, GROUP, GroupOrigin::Block).unwrap();
        let mut harness = Self {
            world,
            registry,
            react: parts.react,
            scene,
            group,
            revision: 0,
            entries: BTreeMap::new(),
        };
        harness.settle();

        harness
    }

    /// Schedule `SCHEDULE` of `SUMMER` from `begin` to `end`, as an operator entry.
    pub fn schedule(&mut self, begin: UnixMillis, end: UnixMillis) {
        self.put_entry(SCHEDULE, SUMMER, begin, end);
    }

    /// `activity` open for a week from `BEGIN`, as schedule `activity * 1000 + 1`.
    pub fn open(&mut self, activity: u32) {
        let end = UnixMillis(BEGIN.0 + WEEK_MS);
        self.put_entry(activity * 1000 + 1, activity, BEGIN, end);
    }

    pub fn close(&mut self, activity: u32) {
        self.entries.remove(&(activity * 1000 + 1));
        self.apply();
    }

    fn put_entry(&mut self, id: u32, activity: u32, begin: UnixMillis, end: UnixMillis) {
        let entry = RawActivityEntry {
            id,
            ref_id: activity,
            begin,
            end,
            conditions: Vec::new(),
            payload: Vec::new(),
        };
        self.entries.insert(id, entry);
        self.apply();
    }

    fn apply(&mut self) {
        self.revision += 1;
        let entries = self.entries.values().cloned().collect::<Vec<_>>();
        apply_calendar(&mut self.world, self.revision, entries);
        self.settle();
        self.world.resource_mut::<Outbox>().take();
    }

    /// Makes group 7's scene `dungeon`'s instance.
    pub fn put_dungeon(&mut self, dungeon: DungeonId) {
        let def = DungeonDef::resolve(self.world.resource::<GameData>(), dungeon).unwrap();
        let instance = DungeonScene::new(def, OWNER, None);
        self.world.entity_mut(self.scene).insert(instance);
    }

    pub fn put_context(&mut self, context: ActivityDungeon) {
        self.world.entity_mut(self.scene).insert(context);
    }

    /// Group 7's pool monsters by config id, with their affixes.
    pub fn pool_monsters(&self) -> Vec<(ConfigId, Vec<u32>)> {
        let members = self.world.get::<GroupMembers>(self.group).unwrap();
        let monsters = members.of_kind(MemberKind::Monster);
        let pooled =
            monsters.filter(|(_, monster)| self.world.get::<FromMonsterPool>(*monster).is_some());
        pooled
            .map(|(config, monster)| {
                let affixes = self.world.get::<Monster>(monster).unwrap().affixes.clone();
                (config, affixes)
            })
            .collect()
    }

    pub fn member_gadget(&self, config: u32) -> Option<Entity> {
        member(
            &self.world,
            self.group,
            MemberKind::Gadget,
            ConfigId(config),
        )
    }

    /// Stands the owner in scene 3, as official `Scene::findPlayer` needs.
    pub fn enter_scene(&mut self) {
        let presence = ScenePresence {
            scene: self.scene,
            scene_id: SCENE,
            kind: SceneKind::BigWorld,
        };
        let owner = self.owner();
        self.world.entity_mut(owner).insert(presence);
    }

    /// Stands the owner in scene 3 with a team entity, which it returns.
    pub fn enter_owner(&mut self) -> Entity {
        self.enter_scene();
        let spec = SpawnSpec {
            scene: self.scene,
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

    /// Stands the owner's viewing avatar at `pos` in scene 3, so appears reach the outbox.
    pub fn stand_avatar(&mut self, pos: Vec3) {
        self.enter_scene();
        let owner = self.owner();
        let avatar = spawn_object(&mut self.world, owner, Guid::new(OWNER, 1)).unwrap();
        let spec = SpawnSpec {
            scene: self.scene,
            category: EntityCategory::Avatar,
            transform: Transform {
                pos,
                rot: Vec3::ZERO,
            },
            visibility: Visibility::Always,
            authority: AuthorityRule::Owner(OWNER),
            id: SpawnId::Allocate,
        };
        let avatar = spawn_entities(&mut self.world, vec![(Some(avatar), spec)], MEET).unwrap()[0];

        let weapon_id = EntityId::new(EntityCategory::Weapon, 1).unwrap();
        let marker = Avatar { avatar_id: AVATAR };
        let on_field = OnField { slot: 0, weapon_id };
        self.world
            .entity_mut(avatar)
            .insert((marker, on_field, CurrentAvatar));

        activate_view(&mut self.world, owner, None);
        self.settle();
    }

    pub fn leave_scene(&mut self) {
        let owner = self.owner();
        self.world.entity_mut(owner).remove::<ScenePresence>();
    }

    pub fn start_gallery(&mut self) {
        gallery::start(&mut self.world, self.scene, GalleryId(GALLERY)).unwrap();
        self.settle();
        self.world.resource_mut::<Outbox>().take();
    }

    pub fn load_group_8(&mut self) {
        load_group(&mut self.world, self.scene, GroupId(8), GroupOrigin::Block).unwrap();
        self.settle();
    }

    /// Group 7 unloaded with everything it ran, then loaded afresh.
    pub fn reload_group(&mut self) {
        unload_group(&mut self.world, self.group, UnloadReason::OutOfRange);
        self.settle();
        self.group = load_group(&mut self.world, self.scene, GROUP, GroupOrigin::Block).unwrap();
        self.settle();
    }

    pub fn emit<E: Event>(&mut self, event: E) {
        emit(&mut self.world, event);
        self.settle();
    }

    pub fn exhibition(&self, id: u32) -> ExhibitionValue {
        exhibition::value(&self.world, self.owner(), ExhibitionId(id))
    }

    pub fn owner(&self) -> Entity {
        self.world.resource::<PlayerIndex>().get(OWNER).unwrap()
    }

    /// The owner's `AVATAR`, obtained on the first call.
    pub fn avatar_guid(&mut self) -> Guid {
        let owner = self.owner();
        let reason = ActionReasonType::GM;
        avatar::obtain(&mut self.world, owner, AVATAR, reason, AddNotify::Skip);
        let obtained = avatar::by_id(&self.world, owner, AVATAR).unwrap();

        self.world.get::<ObjectGuid>(obtained).unwrap().0
    }

    pub fn set_now(&mut self, now: UnixMillis) {
        self.world.resource_mut::<WallClock>().set(now);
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

    /// Runs `call` as a gadget controller's `OnTimer`, a frame with no group, as official's timer.
    pub fn call_without_group(&mut self) -> Vec<String> {
        let gadget = self.world.spawn_empty().id();
        let call = GadgetCall {
            gadget,
            scene: self.scene,
            group: None,
            uid: None,
            controller: "probe".into(),
        };
        assert!(call_gadget(&mut self.world, &call, "OnTimer", &[]).unwrap());
        self.settle();

        std::mem::take(&mut self.world.resource_mut::<Log>().0)
    }

    pub fn sent_of<M: TryFrom<Packet>>(&mut self) -> Vec<M> {
        let sent = self.world.resource_mut::<Outbox>().take();
        let packets = sent.into_iter().map(|outbound| outbound.packet);
        packets
            .filter_map(|packet| M::try_from(packet).ok())
            .collect()
    }

    pub fn settle(&mut self) {
        settle(
            &mut self.world,
            self.registry.routes(),
            &mut self.react,
            SettleLimits::default(),
        );
    }
}
