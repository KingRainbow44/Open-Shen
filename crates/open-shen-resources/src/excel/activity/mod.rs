pub(crate) mod aster;
pub(crate) mod avatar_selection;
pub(crate) mod bartender;
pub(crate) mod beyond;
pub(crate) mod bounce_conjuring;
pub(crate) mod buoyant_combat;
pub(crate) mod char_amusement;
pub(crate) mod chess;
pub(crate) mod crystal_link;
pub(crate) mod delivery;
pub(crate) mod echo_shell;
pub(crate) mod effigy;
pub(crate) mod electrohercules;
pub(crate) mod fleur_fair;
pub(crate) mod fungus_fighter;
pub(crate) mod gacha;
pub(crate) mod gear;
pub(crate) mod graven_innocence;
pub(crate) mod h5;
pub(crate) mod hide_and_seek;
pub(crate) mod irodori;
pub(crate) mod irodori_chess;
pub(crate) mod ley_line;
pub(crate) mod op;
pub(crate) mod photo;
pub(crate) mod ranked_match;
pub(crate) mod reunion;
pub(crate) mod rogue_diary;
pub(crate) mod roguelike;
pub(crate) mod sale;
pub(crate) mod salesman;
pub(crate) mod salvage;
pub(crate) mod spice;
pub(crate) mod sumo;
pub(crate) mod time_group;
pub(crate) mod treasure_map;
pub(crate) mod trial_avatar;
pub(crate) mod vintage_market;
pub(crate) mod winter_camp;

use std::collections::BTreeMap;

use open_shen_types::{
    AvatarId, ConfigId, DropId, DungeonId, GroupId, ItemId, MainQuestId, MonsterId, PointId,
    RewardId, SceneId, Vec3,
};
use serde::{Deserialize, Deserializer};

use crate::error::PackError;
use crate::excel::activity::aster::AsterTables;
use crate::excel::activity::avatar_selection::AvatarSelectionRow;
use crate::excel::activity::bartender::BartenderTables;
use crate::excel::activity::beyond::{BeyondHandbookWatcherRow, HANDBOOK_WATCHER_EXCEL};
use crate::excel::activity::bounce_conjuring::BounceConjuringTables;
use crate::excel::activity::buoyant_combat::BuoyantCombatTables;
use crate::excel::activity::char_amusement::CharAmusementTables;
use crate::excel::activity::chess::ChessTables;
use crate::excel::activity::crystal_link::CrystalLinkTables;
use crate::excel::activity::delivery::DeliveryTables;
use crate::excel::activity::echo_shell::EchoShellTables;
use crate::excel::activity::effigy::{EffigyTables, SlabTables};
use crate::excel::activity::electrohercules::ElectroherculesTables;
use crate::excel::activity::fleur_fair::{
    FleurFairChapterRow, FleurFairDungeonRow, FleurFairMiniGameRow, FleurFairPreviewRow,
    MusicGameBasicRow, MusicInfoRow, check_fleur_fair_dungeons,
};
use crate::excel::activity::fungus_fighter::FungusTables;
use crate::excel::activity::gacha::GachaActivityTables;
use crate::excel::activity::gear::GearTables;
use crate::excel::activity::graven_innocence::{
    GravenInnocenceCampLevelRow, GravenInnocenceCampStageRow, GravenInnocenceCarveStageRow,
    GravenInnocencePhotoObjectRow, GravenInnocencePhotoStageRow, GravenInnocenceRaceLevelRow,
    GravenInnocenceRow,
};
use crate::excel::activity::h5::H5ActivityTables;
use crate::excel::activity::hide_and_seek::HideAndSeekTables;
use crate::excel::activity::irodori::IrodoriPoetryTables;
use crate::excel::activity::irodori_chess::IrodoriChessTables;
use crate::excel::activity::ley_line::LeyLineTables;
use crate::excel::activity::op::OpActivityTables;
use crate::excel::activity::photo::PhotoTables;
use crate::excel::activity::ranked_match::RankedMatchTables;
use crate::excel::activity::reunion::ReunionTables;
use crate::excel::activity::rogue_diary::RogueDiaryTables;
use crate::excel::activity::roguelike::RoguelikeTables;
use crate::excel::activity::sale::{ActivitySaleRow, check_sales};
use crate::excel::activity::salesman::SalesmanTables;
use crate::excel::activity::salvage::SalvageTables;
use crate::excel::activity::spice::SpiceTables;
use crate::excel::activity::sumo::SumoTables;
use crate::excel::activity::time_group::{ActivityTimeGroupRow, check_time_groups};
use crate::excel::activity::treasure_map::TreasureMapTables;
use crate::excel::activity::trial_avatar::TrialAvatarActivityTables;
use crate::excel::activity::vintage_market::VintageMarketTables;
use crate::excel::activity::winter_camp::WinterCampTables;
use crate::excel::quest::{LogicType, Typed, drop_padding};
use crate::excel::quest_type::{TypeName, TypeNamed};
use crate::excel::watcher::TriggerConfig;
use crate::json::{Presence, read_rows};
use crate::pack::PackDir;
use crate::server::activity::cond_group::ActivityCondGroupRow;
use crate::server::activity::cond_server::{
    ActivityCondDefaultState, ActivityCondExec, apply_cond_server_rows,
};
use crate::server::activity::drop::{ActivityDrops, activity_drops};
use crate::server::activity::exec::{ActivityDayExec, NewActivityActionType, check_day_execs};
use crate::server::activity::exhibition::ExhibitionTables;
use crate::server::activity::item_limit::{ActivityItemLimits, activity_item_limits};
use crate::server::activity::schedule::ActivityScheduleRow;
use crate::table::{MultiTable, Row, Table};

/// The scene an exec param list without one means.
const MAIN_WORLD_SCENE: SceneId = SceneId(3);

const NEW_ACTIVITY_EXCEL: &str = "ExcelBinOutput/NewActivityExcelConfigData.json";
const COND_EXCEL: &str = "ExcelBinOutput/NewActivityCondExcelConfigData.json";
const WATCHER_EXCEL: &str = "ExcelBinOutput/NewActivityWatcherConfigData.json";
const SCORE_REWARD_EXCEL: &str = "ExcelBinOutput/NewActivityScoreRewardExcelConfigData.json";
const SCORE_LIMIT_EXCEL: &str = "ExcelBinOutput/NewActivityScoreLimitExcelConfigData.json";
const PUSH_TIPS_EXCEL: &str = "ExcelBinOutput/NewActivityPushTipsConfigData.json";
const TREASURE_SEELIE_REGION_EXCEL: &str =
    "ExcelBinOutput/TreasureSeelieRegionExcelConfigData.json";
const TREASURE_HUNT_V4_REGION_EXCEL: &str = "ExcelBinOutput/TreasureHuntV4ExcelCongfigData.json";
const COIN_COLLECT_LEVEL_EXCEL: &str = "ExcelBinOutput/CoinCollectExcelConfigData.json";
const COIN_COLLECT_SKILL_EXCEL: &str = "ExcelBinOutput/CoinCollectSkillExcelConfigData.json";
const INSTABLE_SPRAY_BUFF_EXCEL: &str = "ExcelBinOutput/InstableSprayBuffExcelConfigData.json";
const INSTABLE_SPRAY_DIFFICULTY_EXCEL: &str =
    "ExcelBinOutput/InstableSprayDifficultyExcelConfigData.json";
const INSTABLE_SPRAY_GACHA_OVERLAY: &str = "Server/InstableSprayGacha.json";
const INSTABLE_SPRAY_LEVEL_EXCEL: &str = "ExcelBinOutput/InstableSprayLevelExcelConfigData.json";
const INSTABLE_SPRAY_STAGE_EXCEL: &str = "ExcelBinOutput/InstableSprayStageExcelConfigData.json";
const MECHANICUS_DIFFICULTY_EXCEL: &str = "ExcelBinOutput/MechanicusDifficultyExcelConfigData.json";
const MECHANICUS_EXCEL: &str = "ExcelBinOutput/MechanicusExcelConfigData.json";
const MECHANICUS_MAP_POINT_EXCEL: &str = "ExcelBinOutput/MechanicusMapPointExcelConfigData.json";
const EXPEDITION_CHALLENGE_EXCEL: &str = "ExcelBinOutput/ExpeditionChallengeExcelConfigData.json";
const EXPEDITION_PATH_EXCEL: &str = "ExcelBinOutput/ExpeditionPathExcelConfigData.json";
const EXPEDITION_DIFFICULTY_EXCEL: &str = "ExcelBinOutput/ExpeditionDifficultyExcelConfigData.json";
const EXPEDITION_BONUS_EXCEL: &str = "ExcelBinOutput/ExpeditionBonusExcelConfigData.json";
const EXPEDITION_MARK_EXCEL: &str = "ExcelBinOutput/ExpeditionActivityMarkerExcelConfigData.json";
const VINTAGE_PRESENT_EXCEL: &str = "ExcelBinOutput/ActivityVintagePresentExcelConfigData.json";
const VINTAGE_CAMP_EXCEL: &str = "ExcelBinOutput/ActivityVintageCampChallengeExcelConfigData.json";
const VINTAGE_DECO_EXCEL: &str = "ExcelBinOutput/ActivityVintageDecoExcelConfigData.json";
const VINTAGE_HUNTING_EXCEL: &str = "ExcelBinOutput/ActivityVintageHuntingExcelConfigData.json";
const VINTAGE_HUNTING_MONSTER_EXCEL: &str =
    "ExcelBinOutput/ActivityVintageHuntingMonsterExcelConfigData.json";
const VINTAGE_BARGAIN_EXCEL: &str = "ExcelBinOutput/VintageMarketBargainExcelConfigData.json";
const VINTAGE_DEAL_EXCEL: &str = "ExcelBinOutput/VintageMarketDealExcelConfigData.json";
const LUMINANCE_STAGE_EXCEL: &str =
    "ExcelBinOutput/LuminanceStoneChallengeStageExcelConfigData.json";
const LUMINANCE_OVERALL_EXCEL: &str =
    "ExcelBinOutput/LuminanceStoneChallengeOverallExcelConfigData.json";
const MIST_TRIAL_LEVEL_EXCEL: &str =
    "ExcelBinOutput/ActivityMistTrialLevelDataExcelConfigData.json";
const MIST_TRIAL_AVATAR_EXCEL: &str =
    "ExcelBinOutput/ActivityMistTrialAvatarDataExcelConfigData.json";
const MIST_TRIAL_STAT_EXCEL: &str =
    "ExcelBinOutput/ActivityMistTrialStatisticsListExcelConfigData.json";
const SUMMER_TIME_RACE_EXCEL: &str = "ExcelBinOutput/ActivitySummerTimeRaceExcelConfigData.json";
const SUMMER_TIME_PREVIEW_EXCEL: &str = "ExcelBinOutput/ActivitySummerTimeExcelConfigData.json";
const SUMMER_TIME_FLOAT_SIGNAL_EXCEL: &str =
    "ExcelBinOutput/ActivitySummerTimeFloatSignalExcelConfigData.json";
const OP_ACTIVITY_BONUS_EXCEL: &str = "ExcelBinOutput/OpActivityBonusExcelConfigData.json";
const TIME_GROUP_EXCEL: &str = "ExcelBinOutput/NewActivityTimeGroupExcelConfigData.json";
const AVATAR_SELECTION_EXCEL: &str =
    "ExcelBinOutput/NewActivityAvatarSelectionExcelConfigData.json";
const FIND_HILICHURL_EXCEL: &str = "ExcelBinOutput/FindHilichurlExcelConfigData.json";
const FIND_HILICHURL_LEVEL_EXCEL: &str = "ExcelBinOutput/FindHilichurlHiliWeiExcelConfigData.json";
const FIND_HILICHURL_ASSIGNMENT_EXCEL: &str =
    "ExcelBinOutput/FindHilichurlAssignmentExcelConfigData.json";
const ASTER_MID_DIFFICULTY_EXCEL: &str = "ExcelBinOutput/AsterMidDifficultyExcelConfigData.json";
const FLEUR_FAIR_DUNGEON_EXCEL: &str = "ExcelBinOutput/FleurFairDungeonExcelConfigData.json";
const FLEUR_FAIR_CHAPTER_EXCEL: &str = "ExcelBinOutput/FleurFairChapterExcelConfigData.json";
const FLEUR_FAIR_MINIGAME_EXCEL: &str = "ExcelBinOutput/FleurFairMiniGameExcelConfigData.json";
const FLEUR_FAIR_PREVIEW_EXCEL: &str = "ExcelBinOutput/FleurFairPreviewExcelConfigData.json";
const MUSIC_GAME_BASIC_EXCEL: &str = "ExcelBinOutput/MusicGameBasicConfigData.json";
const MUSIC_INFO_EXCEL: &str = "ExcelBinOutput/MusicInfoConfigData.json";
const GRAVEN_CAMP_STAGE_EXCEL: &str = "ExcelBinOutput/GravenInnocenceCampStageExcelConfigData.json";
const GRAVEN_CAMP_LEVEL_EXCEL: &str = "ExcelBinOutput/GravenInnocenceCampLevelExcelConfigData.json";
const GRAVEN_RACE_LEVEL_EXCEL: &str = "ExcelBinOutput/GravenInnocenceRaceLevelExcelConfigData.json";
const GRAVEN_PHOTO_STAGE_EXCEL: &str =
    "ExcelBinOutput/GravenInnocencePhotoStageExcelConfigData.json";
const GRAVEN_CARVE_STAGE_EXCEL: &str =
    "ExcelBinOutput/GravenInnocenceCarveStageExcelConfigData.json";
const GRAVEN_EXCEL: &str = "ExcelBinOutput/GravenInnocenceExcelConfigData.json";
const GRAVEN_PHOTO_OBJECT_EXCEL: &str =
    "ExcelBinOutput/GravenInnocenceObjectDataExcelConfigData.json";
const IRODORI_FLOWER_THEME_EXCEL: &str = "ExcelBinOutput/IrodoriFlowerThemeExcelConfigData.json";
const IRODORI_FLOWER_GROUP_EXCEL: &str = "ExcelBinOutput/IrodoriFlowerGroupExcelConfigData.json";
const IRODORI_MASTER_LEVEL_EXCEL: &str = "ExcelBinOutput/IrodoriMasterLevelExcelConfigData.json";
const ABILITY_GROUP_EXCEL: &str = "ExcelBinOutput/ActivityAbilityGroupExcelConfigData.json";
const SALE_EXCEL: &str = "ExcelBinOutput/NewActivitySaleExcelConfigData.json";
const ARENA_CHALLENGE_EXCEL: &str = "ExcelBinOutput/ActivityArenaChallengeExcelConfigData.json";
const ARENA_CHALLENGE_PREVIEW_EXCEL: &str =
    "ExcelBinOutput/ActivityArenaChallengePreviewExcelConfigData.json";
const DAY_EXEC_OVERLAY: &str = "Server/NewActivityExec.json";
const COND_GROUP_OVERLAY: &str = "Server/NewActivityCondGroupExcelConfigData.json";
const COND_SERVER_OVERLAY: &str = "Server/NewActivityCondExcelConfigData.json";
const SCHEDULE_OVERLAY: &str = "Server/ActivitySchedule.json";
const ITEM_LIMIT_OVERLAY: &str = "Server/NewActivityItemLimit.json";
const DROP_OVERLAY: &str = "Server/NewActivityDrop.json";

macro_rules! new_activity_enum {
    (
        $(#[$meta:meta])*
        pub enum $name:ident {
            $($variant:ident = $code:literal => $excel:literal,)*
        }
    ) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub enum $name {
            $($variant,)*
        }

        impl $name {
            pub const ALL: &'static [Self] = &[$(Self::$variant),*];

            pub const fn code(self) -> u32 {
                match self {
                    $(Self::$variant => $code,)*
                }
            }

            pub const fn from_code(code: u32) -> Option<Self> {
                match code {
                    $($code => Some(Self::$variant),)*
                    _ => None,
                }
            }

            pub const fn excel_name(self) -> &'static str {
                match self {
                    $(Self::$variant => $excel,)*
                }
            }
        }

        impl TypeNamed for $name {
            fn from_excel_name(name: &str) -> Option<Self> {
                match name {
                    $($excel => Some(Self::$variant),)*
                    _ => None,
                }
            }
        }
    };
}

new_activity_enum! {
    /// 3.4 codes, then post-3.4 types the server reads by name, at their 7.2 client code.
    pub enum NewActivityType {
        General = 0 => "NEW_ACTIVITY_GENERAL",
        SeaLamp = 1 => "NEW_ACTIVITY_SEA_LAMP",
        Crucible = 2 => "NEW_ACTIVITY_CRUCIBLE",
        Salesman = 3 => "NEW_ACTIVITY_SALESMAN",
        TrialAvatar = 4 => "NEW_ACTIVITY_TRIAL_AVATAR",
        Signin = 5 => "NEW_ACTIVITY_SIGNIN",
        Bonus = 6 => "NEW_ACTIVITY_BONUS",
        Newbeebonus = 7 => "NEW_ACTIVITY_NEWBEEBONUS",
        PersonalLiine = 8 => "NEW_ACTIVITY_PERSONAL_LIINE",
        Delivery = 9 => "NEW_ACTIVITY_DELIVERY",
        Flight = 10 => "NEW_ACTIVITY_FLIGHT",
        Temp = 99 => "NEW_ACTIVITY_TEMP",
        Aster = 1100 => "NEW_ACTIVITY_ASTER",
        Dragonspine = 1200 => "NEW_ACTIVITY_DRAGONSPINE",
        Reunion = 1201 => "NEW_ACTIVITY_REUNION",
        Effigy = 1202 => "NEW_ACTIVITY_EFFIGY",
        TowerReset = 1203 => "NEW_ACTIVITY_TOWER_RESET",
        TreasureMap = 1204 => "NEW_ACTIVITY_TREASURE_MAP",
        SalesmanMp = 1205 => "NEW_ACTIVITY_SALESMAN_MP",
        Blessing = 1300 => "NEW_ACTIVITY_BLESSING",
        Expedition = 1301 => "NEW_ACTIVITY_EXPEDITION",
        SeaLampNew = 1302 => "NEW_ACTIVITY_SEA_LAMP_NEW",
        FleurFair = 1400 => "NEW_ACTIVITY_FLEUR_FAIR",
        OperationsBonus = 1401 => "NEW_ACTIVITY_OPERATIONS_BONUS",
        ArenaChallenge = 1402 => "NEW_ACTIVITY_ARENA_CHALLENGE",
        WaterSpiritChallenge = 1403 => "NEW_ACTIVITY_WATER_SPIRIT_CHALLENGE",
        SigninCompanion = 1404 => "NEW_ACTIVITY_SIGNIN_COMPANION",
        Coop = 1405 => "NEW_ACTIVITY_COOP",
        MonsterBannerDrakePrimoRock = 1501 => "NEW_ACTIVITY_MONSTER_BANNER_DRAKE_PRIMO_ROCK",
        ChannelerSlab = 1502 => "NEW_ACTIVITY_CHANNELER_SLAB",
        Misttrial = 1503 => "NEW_ACTIVITY_MISTTRIAL",
        Hideandseek = 1504 => "NEW_ACTIVITY_HIDEANDSEEK",
        FindHilichurl = 1505 => "NEW_ACTIVITY_FIND_HILICHURL",
        MonsterBannerEffigyIce = 1506 => "NEW_ACTIVITY_MONSTER_BANNER_EFFIGY_ICE",
        Homeworld = 1507 => "NEW_ACTIVITY_HOMEWORLD",
        H5 = 1508 => "NEW_ACTIVITY_H5",
        SummerTime = 1600 => "NEW_ACTIVITY_SUMMER_TIME",
        BuoyantCombat = 1601 => "NEW_ACTIVITY_BUOYANT_COMBAT",
        EchoShell = 1602 => "NEW_ACTIVITY_ECHO_SHELL",
        BounceConjuring = 1603 => "NEW_ACTIVITY_BOUNCE_CONJURING",
        DaoqiAdvertisement = 1604 => "NEW_ACTIVITY_DAOQI_ADVERTISEMENT",
        BlitzRush = 2001 => "NEW_ACTIVITY_BLITZ_RUSH",
        Chess = 2002 => "NEW_ACTIVITY_CHESS",
        MonsterBannerEffigyFire = 2003 => "NEW_ACTIVITY_MONSTER_BANNER_EFFIGY_FIRE",
        MonsterBannerPerpetual = 2004 => "NEW_ACTIVITY_MONSTER_BANNER_PERPETUAL",
        PersonalLiine2 = 2005 => "NEW_ACTIVITY_PERSONAL_LIINE_2",
        GeneralBanner = 2100 => "NEW_ACTIVITY_GENERAL_BANNER",
        LunaRite = 2101 => "NEW_ACTIVITY_LUNA_RITE",
        Sumo = 2102 => "NEW_ACTIVITY_SUMO",
        MoonfinTrial = 2103 => "NEW_ACTIVITY_MOONFIN_TRIAL",
        MonsterBannerEffigyWater = 2104 => "NEW_ACTIVITY_MONSTER_BANNER_EFFIGY_WATER",
        MonsterBannerRaijin = 2105 => "NEW_ACTIVITY_MONSTER_BANNER_RAIJIN",
        PlantFlower = 2200 => "NEW_ACTIVITY_PLANT_FLOWER",
        RoguelikeDungeon = 2201 => "NEW_ACTIVITY_ROGUELIKE_DUNGEON",
        MusicGame = 2202 => "NEW_ACTIVITY_MUSIC_GAME",
        Dig = 2203 => "NEW_ACTIVITY_DIG",
        MoonfinBanner = 2204 => "NEW_ACTIVITY_MOONFIN_BANNER",
        WinterCamp = 2301 => "NEW_ACTIVITY_WINTER_CAMP",
        Hachi = 2302 => "NEW_ACTIVITY_HACHI",
        Potion = 2400 => "NEW_ACTIVITY_POTION",
        TanukiTravel = 2401 => "NEW_ACTIVITY_TANUKI_TRAVEL",
        SeaLamp24 = 2402 => "NEW_ACTIVITY_SEA_LAMP_2_4",
        MichiaeMatsuri = 2501 => "NEW_ACTIVITY_MICHIAE_MATSURI",
        Bartender = 2502 => "NEW_ACTIVITY_BARTENDER",
        Ugc = 2503 => "NEW_ACTIVITY_UGC",
        Irodori = 2600 => "NEW_ACTIVITY_IRODORI",
        CrystalLink = 2601 => "NEW_ACTIVITY_CRYSTAL_LINK",
        Spice = 2602 => "NEW_ACTIVITY_SPICE",
        Photo = 2603 => "NEW_ACTIVITY_PHOTO",
        LuminanceStoneChallenge = 2702 => "NEW_ACTIVITY_LUMINANCE_STONE_CHALLENGE",
        Gacha = 2703 => "NEW_ACTIVITY_GACHA",
        RogueDiary = 2704 => "NEW_ACTIVITY_ROGUE_DIARY",
        SummerTime28 = 2801 => "NEW_ACTIVITY_SUMMER_TIME_2_8",
        Gear = 2802 => "NEW_ACTIVITY_GEAR",
        IslandParty = 2803 => "NEW_ACTIVITY_ISLAND_PARTY",
        GravenInnocence = 3000 => "NEW_ACTIVITY_GRAVEN_INNOCENCE",
        InstableSpray = 3001 => "NEW_ACTIVITY_INSTABLE_SPRAY",
        MuqadasPotion = 3002 => "NEW_ACTIVITY_MUQADAS_POTION",
        TreasureSeelie = 3003 => "NEW_ACTIVITY_TREASURE_SEELIE",
        WindField = 3101 => "NEW_ACTIVITY_WIND_FIELD",
        RockBoardExplore = 3102 => "NEW_ACTIVITY_ROCK_BOARD_EXPLORE",
        Vintage = 3103 => "NEW_ACTIVITY_VINTAGE",
        FungusFighter = 3201 => "NEW_ACTIVITY_FUNGUS_FIGHTER",
        CharAmusement = 3202 => "NEW_ACTIVITY_CHAR_AMUSEMENT",
        EffigyChallengeV2 = 3203 => "NEW_ACTIVITY_EFFIGY_CHALLENGE_V2",
        BrickBreaker = 3300 => "NEW_ACTIVITY_BRICK_BREAKER",
        CoinCollect = 3301 => "NEW_ACTIVITY_COIN_COLLECT",
        DuelHeart = 3400 => "NEW_ACTIVITY_DUEL_HEART",
        SeaLamp34 = 3401 => "NEW_ACTIVITY_SEA_LAMP_3_4",
        ElectroherculesBattle = 3402 => "NEW_ACTIVITY_ELECTROHERCULES_BATTLE",
        TeamChain = 3403 => "NEW_ACTIVITY_TEAM_CHAIN",
        GcgFestival = 3404 => "NEW_ACTIVITY_GCG_FESTIVAL",
        GcgPve = 3705 => "NEW_ACTIVITY_GCG_PVE",
        GcgPveInfinite = 3803 => "NEW_ACTIVITY_GCG_PVE_INFINITE",
        GcgPvePuzzle = 4003 => "NEW_ACTIVITY_GCG_PVE_PUZZLE",
        TreasureHuntV4 = 4302 => "NEW_ACTIVITY_TREASURE_HUNT_V4",
        GcgAutoBattleCard = 5201 => "NEW_ACTIVITY_GCG_AUTO_BATTLE_CARD",
        LeyLineChallenge = 5701 => "NEW_ACTIVITY_LEY_LINE_CHALLENGE",
    }
}

new_activity_enum! {
    /// 3.4 `NewActivityCondType` codes, the ones an operator's calendar condition carries.
    pub enum NewActivityCondType {
        None = 0 => "NEW_ACTIVITY_COND_NONE",
        TimeGreater = 1 => "NEW_ACTIVITY_COND_TIME_GREATER",
        TimeLess = 2 => "NEW_ACTIVITY_COND_TIME_LESS",
        PlayerLevelGreater = 3 => "NEW_ACTIVITY_COND_PLAYER_LEVEL_GREATER",
        QuestFinish = 4 => "NEW_ACTIVITY_COND_QUEST_FINISH",
        FinishTalk = 5 => "NEW_ACTIVITY_COND_FINISH_TALK",
        CreateNpc = 6 => "NEW_ACTIVITY_COND_CREATE_NPC",
        NotFinishTalk = 7 => "NEW_ACTIVITY_COND_NOT_FINISH_TALK",
        SalesmanCanDeliver = 8 => "NEW_ACTIVITY_COND_SALESMAN_CAN_DELIVER",
        SalesmanCanGetReward = 9 => "NEW_ACTIVITY_COND_SALESMAN_CAN_GET_REWARD",
        AsterMidCampRefreshable = 10 => "NEW_ACTIVITY_COND_ASTER_MID_CAMP_REFRESHABLE",
        FinishWatcher = 11 => "NEW_ACTIVITY_COND_FINISH_WATCHER",
        DaysGreatEqual = 12 => "NEW_ACTIVITY_COND_DAYS_GREAT_EQUAL",
        DaysLess = 13 => "NEW_ACTIVITY_COND_DAYS_LESS",
        PlayerLevelGreatEqual = 14 => "NEW_ACTIVITY_COND_PLAYER_LEVEL_GREAT_EQUAL",
        SceneMpPlayActivated = 15 => "NEW_ACTIVITY_COND_SCENE_MP_PLAY_ACTIVATED",
        SeaLampPopularit = 16 => "NEW_ACTIVITY_COND_SEA_LAMP_POPULARIT",
        SeaLampPhase = 17 => "NEW_ACTIVITY_COND_SEA_LAMP_PHASE",
        MechanicusOpen = 18 => "NEW_ACTIVITY_COND_MECHANICUS_OPEN",
        FinishRegionSearchLogic = 19 => "NEW_ACTIVITY_COND_FINISH_REGION_SEARCH_LOGIC",
        FinishRegionSearch = 20 => "NEW_ACTIVITY_COND_FINISH_REGION_SEARCH",
        FinishWaterSpiritPhase = 21 => "NEW_ACTIVITY_COND_FINISH_WATER_SPIRIT_PHASE",
        FinishFindHilichurlLevelEqual = 22 => "NEW_ACTIVITY_COND_FINISH_FIND_HILICHURL_LEVEL_EQUAL",
        FinishFindHilichurlLevelLess = 23 => "NEW_ACTIVITY_COND_FINISH_FIND_HILICHURL_LEVEL_LESS",
        FinishChannellerSlabOneoffDungeonInStage = 24 => "NEW_ACTIVITY_COND_FINISH_CHANNELLER_SLAB_ONEOFF_DUNGEON_IN_STAGE",
        FinishChannellerSlabAnyOneoffDungeon = 25 => "NEW_ACTIVITY_COND_FINISH_CHANNELLER_SLAB_ANY_ONEOFF_DUNGEON",
        SepcifiedActivityEnd = 26 => "NEW_ACTIVITY_COND_SEPCIFIED_ACTIVITY_END",
        UnlockedAllListedScenePoints = 27 => "NEW_ACTIVITY_COND_UNLOCKED_ALL_LISTED_SCENE_POINTS",
        TreasureMapBonusSpotGotAnyFragment = 28 => "NEW_ACTIVITY_COND_TREASURE_MAP_BONUS_SPOT_GOT_ANY_FRAGMENT",
        ItemCountGreater = 29 => "NEW_ACTIVITY_COND_ITEM_COUNT_GREATER",
        QuestGlobalVarGreater = 30 => "NEW_ACTIVITY_COND_QUEST_GLOBAL_VAR_GREATER",
        QuestGlobalVarLess = 31 => "NEW_ACTIVITY_COND_QUEST_GLOBAL_VAR_LESS",
        QuestGlobalVarEqual = 32 => "NEW_ACTIVITY_COND_QUEST_GLOBAL_VAR_EQUAL",
        FinishDigActivity = 33 => "NEW_ACTIVITY_COND_FINISH_DIG_ACTIVITY",
        GroupBundleFinished = 34 => "NEW_ACTIVITY_COND_GROUP_BUNDLE_FINISHED",
        PlantFlowerCanDeliver = 35 => "NEW_ACTIVITY_COND_PLANT_FLOWER_CAN_DELIVER",
        LunaRiteAtmosphere = 36 => "NEW_ACTIVITY_COND_LUNA_RITE_ATMOSPHERE",
        FinishHachiStage = 37 => "NEW_ACTIVITY_COND_FINISH_HACHI_STAGE",
        FinishChannellerSlabAnyStageAllCamp = 38 => "NEW_ACTIVITY_COND_FINISH_CHANNELLER_SLAB_ANY_STAGE_ALL_CAMP",
        FinishChannellerSlabAppointedStageAllCamp = 39 => "NEW_ACTIVITY_COND_FINISH_CHANNELLER_SLAB_APPOINTED_STAGE_ALL_CAMP",
        HachiFinishStealthStageEqual = 40 => "NEW_ACTIVITY_COND_HACHI_FINISH_STEALTH_STAGE_EQUAL",
        HachiFinishBattleStageEqual = 41 => "NEW_ACTIVITY_COND_HACHI_FINISH_BATTLE_STAGE_EQUAL",
        FinishSalvageStage = 42 => "NEW_ACTIVITY_COND_FINISH_SALVAGE_STAGE",
        FinishBartenderLevel = 43 => "NEW_ACTIVITY_COND_FINISH_BARTENDER_LEVEL",
        FinishPotionAnyLevel = 44 => "NEW_ACTIVITY_COND_FINISH_POTION_ANY_LEVEL",
        FinishCustomDungeonOfficial = 45 => "NEW_ACTIVITY_COND_FINISH_CUSTOM_DUNGEON_OFFICIAL",
        QuestFinishAllowQuickOpen = 46 => "NEW_ACTIVITY_COND_QUEST_FINISH_ALLOW_QUICK_OPEN",
        FinishPhotoPosId = 47 => "NEW_ACTIVITY_COND_FINISH_PHOTO_POS_ID",
        FinishMusicGameAllLevel = 48 => "NEW_ACTIVITY_COND_FINISH_MUSIC_GAME_ALL_LEVEL",
        CurrentLuminanceStoneChallengeStage = 49 => "NEW_ACTIVITY_COND_CURRENT_LUMINANCE_STONE_CHALLENGE_STAGE",
        LuminanceStoneChallengeFinalGalleryComplete = 50 => "NEW_ACTIVITY_COND_LUMINANCE_STONE_CHALLENGE_FINAL_GALLERY_COMPLETE",
        OfferingLevelGreatEqual = 51 => "NEW_ACTIVITY_COND_OFFERING_LEVEL_GREAT_EQUAL",
        LuminanceStoneChallengeStageGreatEqual = 52 => "NEW_ACTIVITY_COND_LUMINANCE_STONE_CHALLENGE_STAGE_GREAT_EQUAL",
        FinishAnyArenaChallengeLevel = 53 => "NEW_ACTIVITY_COND_FINISH_ANY_ARENA_CHALLENGE_LEVEL",
        GachaCanCreateRobot = 54 => "NEW_ACTIVITY_COND_GACHA_CAN_CREATE_ROBOT",
        FinishAnyInstableSprayChallengeStage = 55 => "NEW_ACTIVITY_COND_FINISH_ANY_INSTABLE_SPRAY_CHALLENGE_STAGE",
        TreasureSeelieFinishRegion = 56 => "NEW_ACTIVITY_COND_TREASURE_SEELIE_FINISH_REGION",
        FinishSeekPresentStage = 57 => "NEW_ACTIVITY_COND_FINISH_SEEK_PRESENT_STAGE",
        FinishRockBoardExploreStage = 58 => "NEW_ACTIVITY_COND_FINISH_ROCK_BOARD_EXPLORE_STAGE",
        VintageStoreRound = 59 => "NEW_ACTIVITY_COND_VINTAGE_STORE_ROUND",
        VintageMarketCoinA = 60 => "NEW_ACTIVITY_COND_VINTAGE_MARKET_COIN_A",
        VintageStoreRoundSettle = 61 => "NEW_ACTIVITY_COND_VINTAGE_STORE_ROUND_SETTLE",
        FungusFighterFinishCamp = 62 => "NEW_ACTIVITY_COND_FUNGUS_FIGHTER_FINISH_CAMP",
        EffigyChallengeV2FinishLevelDifficulty = 63 => "NEW_ACTIVITY_COND_EFFIGY_CHALLENGE_V2_FINISH_LEVEL_DIFFICULTY",
        BrickBreakerStageLevelFinish = 64 => "NEW_ACTIVITY_COND_BRICK_BREAKER_STAGE_LEVEL_FINISH",
        DuelHeartFinishLevel = 65 => "NEW_ACTIVITY_COND_DUEL_HEART_FINISH_LEVEL",
    }
}

new_activity_enum! {
    /// 3.4 `MistTrialStatisticType`.
    ///
    /// 7.2's `HIT_MONSTER_BY_ATTACK_TAG` has no 3.4 code.
    pub enum MistTrialStatType {
        None = 0 => "MIST_TRIAL_STAT_TYPE_NONE",
        FinishChallengeCount = 1 => "MIST_TRIAL_STAT_TYPE_FINISH_CHALLENGE_COUNT",
        AttackByGearCount = 2 => "MIST_TRIAL_STAT_TYPE_ATTACK_BY_GEAR_COUNT",
        KillMonsterByAttackTag = 3 => "MIST_TRIAL_STAT_TYPE_KILL_MONSTER_BY_ATTACK_TAG",
        RecoverHpCount = 4 => "MIST_TRIAL_STAT_TYPE_RECOVER_HP_COUNT",
        KillShieldCount = 5 => "MIST_TRIAL_STAT_TYPE_KILL_SHIELD_COUNT",
        BeHurtCount = 6 => "MIST_TRIAL_STAT_TYPE_BE_HURT_COUNT",
        KillMonsterByShield = 7 => "MIST_TRIAL_STAT_TYPE_KILL_MONSTER_BY_SHIELD",
        DisableGearCount = 8 => "MIST_TRIAL_STAT_TYPE_DISABLE_GEAR_COUNT",
        ElementReactionTypeNum = 9 => "MIST_TRIAL_STAT_TYPE_ELEMENT_REACTION_TYPE_NUM",
        ElementReactionCount = 10 => "MIST_TRIAL_STAT_TYPE_ELEMENT_REACTION_COUNT",
        ElementBurstCount = 11 => "MIST_TRIAL_STAT_TYPE_ELEMENT_BURST_COUNT",
        KillMonsterCount = 12 => "MIST_TRIAL_STAT_TYPE_KILL_MONSTER_COUNT",
    }
}

/// `NewActivityExcelConfigData`: what the base reads of an activity.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct NewActivityRow {
    pub activity_id: u32,
    pub activity_type: TypeName<NewActivityType>,
    #[serde(rename = "condGroupId")]
    pub cond_group: Vec<u32>,
    #[serde(rename = "watcherId")]
    pub watchers: Vec<u32>,
    #[serde(rename = "dungeonIdList")]
    pub dungeons: Vec<DungeonId>,
    #[serde(rename = "activityCoinIdList")]
    pub coins: Vec<ItemId>,
}

impl Row for NewActivityRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.activity_id
    }
}

/// `{"type": "NEW_ACTIVITY_COND_DAYS_LESS", "param": ["11"]}`.
///
/// Some activity types use names.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct ActivityCondItem {
    #[serde(rename = "type")]
    pub cond_type: TypeName<NewActivityCondType>,
    /// 7.2 scrambles the key of `param`.
    #[serde(rename = "param", alias = "BGLJBDDGCPF")]
    pub params: Vec<Box<str>>,
}

impl ActivityCondItem {
    /// The slot as a number.
    ///
    /// `None` when it is absent or not one.
    pub fn param(&self, slot: usize) -> Option<i64> {
        self.params.get(slot)?.trim().parse().ok()
    }
}

impl Typed for ActivityCondItem {
    fn is_padding(&self) -> bool {
        self.cond_type.is_blank()
    }
}

/// `NewActivityCondExcelConfigData`.
///
/// The server columns 7.2 strips come from the overlay.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ActivityCondRow {
    pub cond_id: u32,
    #[serde(rename = "cond", deserialize_with = "drop_padding")]
    pub items: Vec<ActivityCondItem>,
    /// Absent reads as `None`, which evaluates as `And`.
    pub cond_comb: LogicType,
    pub is_only_meet_once: bool,
    /// `None` without a `Server/NewActivityCondExcelConfigData.json` row.
    #[serde(skip)]
    pub default_state: Option<ActivityCondDefaultState>,
    #[serde(skip)]
    pub meet_exec: Vec<ActivityCondExec>,
    #[serde(skip)]
    pub expire_exec: Vec<ActivityCondExec>,
}

impl Row for ActivityCondRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.cond_id
    }
}

/// `NewActivityWatcherConfigData`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ActivityWatcherRow {
    pub id: u32,
    pub trigger_config: TriggerConfig,
    pub progress: u32,
    #[serde(rename = "rewardID")]
    pub reward_id: RewardId,
    pub is_disuse: bool,
    pub is_auto_grant: bool,
}

impl Row for ActivityWatcherRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `NewActivityScoreRewardExcelConfigData`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ScoreRewardRow {
    pub id: u32,
    pub activity_id: u32,
    pub score: u32,
    #[serde(rename = "rewardID")]
    pub reward_id: RewardId,
}

impl Row for ScoreRewardRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `NewActivityScoreLimitExcelConfigData`, the row a `SET_SCORE_LIMIT` exec names.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ScoreLimitRow {
    pub id: u32,
    #[serde(rename = "activityID")]
    pub activity_id: u32,
    /// Scrambled in 7.2, the row's one field besides the ids.
    #[serde(alias = "EFOPAOLAGCL")]
    pub limit_value: u32,
}

impl Row for ScoreLimitRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `NewActivityPushTipsConfigData`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ActivityPushTipsRow {
    pub push_tips_id: u32,
    pub activity_id: u32,
}

impl Row for ActivityPushTipsRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.push_tips_id
    }
}

/// `TreasureSeelieRegionExcelConfigData`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TreasureSeelieRegionRow {
    pub id: u32,
    pub schedule_id: u32,
    pub open_day: u32,
    /// Scrambled in 7.2: the name map locates it.
    #[serde(alias = "BCOAHGHJBDM")]
    pub chest_group_id: GroupId,
    /// Scrambled in 7.2: the name map locates it.
    #[serde(alias = "FLCEHMHBBLC")]
    pub chest_config_id_list: Vec<ConfigId>,
}

impl Row for TreasureSeelieRegionRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `TreasureHuntV4ExcelCongfigData` (7.2's spelling).
///
/// No schedule column, one V4 activity.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TreasureHuntV4RegionRow {
    pub id: u32,
    pub open_day: u32,
    /// Scrambled in 7.2: read by its slot in the treasure seelie row's shape.
    #[serde(alias = "KCIFJKDMCMF")]
    pub chest_group_id: GroupId,
    /// Scrambled in 7.2: read by its slot in the treasure seelie row's shape.
    #[serde(alias = "NAPIHAHBOPC")]
    pub chest_config_id_list: Vec<ConfigId>,
}

impl Row for TreasureHuntV4RegionRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `CoinCollectExcelConfigData`, one coin collect level and the gallery it runs.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CoinCollectLevelRow {
    pub id: u32,
    pub gallery_id: u32,
    pub total_balloons_num: u32,
    pub skill_no_list: Vec<u32>,
}

impl Row for CoinCollectLevelRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `CoinCollectSkillExcelConfigData`, a coin collect player's skill choice.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CoinCollectSkillRow {
    pub id: u32,
    /// Scrambled in 7.2 and unmapped by the name map, so it reads false there.
    pub recharge_speed_faster: bool,
    pub collect_range_bigger: bool,
    /// A list in 7.2: 3.4 joined the names with commas.
    pub ability_name: Vec<String>,
}

impl Row for CoinCollectSkillRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `InstableSprayBuffExcelConfigData`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct InstableSprayBuffRow {
    pub id: u32,
    pub sgv: String,
    pub ability_group_name: String,
}

impl Row for InstableSprayBuffRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `InstableSprayLevelExcelConfigData`.
///
/// Each level runs its own gallery.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct InstableSprayLevelRow {
    pub level_id: u32,
    pub gallery_id: u32,
    pub buff_id_list: Vec<u32>,
    /// One weight per `buff_id_list` entry.
    pub buff_weight_list: Vec<u32>,
    /// `TrialAvatarExcelConfigData` ids, under the data's own spelling.
    pub trail_avatar_list: Vec<u32>,
}

impl Row for InstableSprayLevelRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.level_id
    }
}

/// `InstableSprayStageExcelConfigData`.
///
/// A stage plays its levels in order, one per round.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct InstableSprayStageRow {
    pub stage_id: u32,
    pub dungeon_id: u32,
    pub level_id_list: Vec<u32>,
    /// From 1, the activity's first day.
    pub open_day: u32,
}

impl Row for InstableSprayStageRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.stage_id
    }
}

/// `InstableSprayDifficultyExcelConfigData`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct InstableSprayDifficultyRow {
    pub difficulty_level: u32,
    pub score_ratio: f32,
    pub initial_dungeon_level: u32,
}

impl Row for InstableSprayDifficultyRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.difficulty_level
    }
}

/// Server-only 3.4 spray gacha data, stages numbered from 1.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct InstableSprayGachaRow {
    pub stage: u32,
    /// Seconds since the gallery started.
    pub stage_end_time: u32,
    /// Slot `n` weighs a draw of `n + 1` buffs.
    pub buff_count_weight_list: Vec<u32>,
}

impl Row for InstableSprayGachaRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.stage
    }
}

/// `MechanicusDifficultyExcelConfigData`: the dungeons of each mechanicus difficulty level.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MechanicusDifficultyRow {
    pub level: u32,
    pub dungeon_list: Vec<u32>,
}

impl Row for MechanicusDifficultyRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.level
    }
}

/// `MechanicusExcelConfigData`.
///
/// `teach_difficult_level` 0 means the mechanicus has no teach level.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MechanicusRow {
    #[serde(rename = "mechanicusID")]
    pub mechanicus_id: u32,
    pub teach_difficult_level: u32,
}

impl Row for MechanicusRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.mechanicus_id
    }
}

/// `MechanicusMapPointExcelConfigData`.
///
/// A mechanicus entrance or exit must name a row.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MechanicusMapPointRow {
    pub id: u32,
}

impl Row for MechanicusMapPointRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `ExpeditionChallengeExcelConfigData`, one daily challenge of the expedition activity.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ExpeditionChallengeRow {
    pub id: u32,
    pub group_id: GroupId,
    /// Hours after the schedule's begin. The challenge is keyed by `unlock_time / 24`.
    pub unlock_time: u32,
    pub reward_id: RewardId,
}

impl Row for ExpeditionChallengeRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `ExpeditionPathExcelConfigData`, one path of the expedition activity.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ExpeditionPathRow {
    pub id: u32,
    pub difficulty_id: u32,
    /// Element type codes. An avatar of one weighs the super element coef.
    #[serde(deserialize_with = "element_codes")]
    pub super_element: Vec<u32>,
    pub level_reward_list: Vec<RewardId>,
}

impl Row for ExpeditionPathRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `ExpeditionDifficultyExcelConfigData`, a path difficulty's team size, hours and refresh count.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ExpeditionDifficultyRow {
    pub id: u32,
    pub need_hours: u32,
    pub min_player: u32,
    pub max_player: u32,
    pub coef: f32,
    /// 3.4's `minRefreshCount`. 7.2 scrambles both refresh counts, every row holds them equal.
    #[serde(rename = "GGFGHDCGOND")]
    pub refresh_count: u32,
}

impl Row for ExpeditionDifficultyRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `ExpeditionBonusExcelConfigData`: the bonus probability from an avatar level on.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ExpeditionBonusRow {
    pub id: u32,
    pub avatar_level: u32,
    pub probability: f32,
}

impl Row for ExpeditionBonusRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `ExpeditionActivityMarkerExcelConfigData`: one map mark a path can sit on.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ExpeditionMarkRow {
    pub id: u32,
}

impl Row for ExpeditionMarkRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `"1;4"`.
///
/// An empty or unreadable part is dropped.
fn element_codes<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<u32>, D::Error> {
    let text = String::deserialize(deserializer)?;
    let parts = text.split(';').filter_map(|part| part.trim().parse().ok());

    Ok(parts.collect())
}

/// `ActivityVintagePresentExcelConfigData`, one present of the vintage activity's seek play.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct VintagePresentRow {
    pub present_id: u32,
    /// The present's stage.
    pub open_order: u32,
    pub open_day: u32,
    pub group_id_list: Vec<GroupId>,
    pub reward_id: RewardId,
}

impl Row for VintagePresentRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.present_id
    }
}

/// `ActivityVintageCampChallengeExcelConfigData`, one camp of the vintage activity's challenges.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct VintageCampRow {
    pub id: u32,
    pub group_bundle_id: u32,
    pub open_day: u32,
    /// The camp's level within its stage, from 1.
    pub open_order: u32,
    pub open_stage_id: u32,
}

impl Row for VintageCampRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `ActivityVintageDecoExcelConfigData`, a vintage schedule's booth.
///
/// Keyed by the schedule id.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct VintageDecoRow {
    pub id: u32,
    pub furniture_ids: Vec<ItemId>,
    /// The groups whose booth gadget a decoration may edit.
    pub edit_group_id_list: Vec<GroupId>,
}

impl Row for VintageDecoRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `ActivityVintageHuntingExcelConfigData`, a hunting stage and the gallery it starts.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct VintageHuntingRow {
    pub id: u32,
    pub gallery_id: u32,
    /// Its script holds `point_id`, the scene 3 spot the start transfers to.
    pub group_id: GroupId,
    /// A point of `group_id`'s script, not of the scene's point table.
    pub point_id: PointId,
    /// The `ACTIVITY_TRIGGER_UPDATE` key each started gallery counts.
    pub quest_trigger_id: u32,
    pub open_day: u32,
    /// The gallery lends the one whose avatar is the player's current avatar.
    pub trial_avatar_id_list: Vec<u32>,
    /// Registered under the activity while the stage's gallery runs.
    pub group_bundle_id_list: Vec<u32>,
    /// Stage 1 only: the timid, brutal and elite boar scores.
    pub boar_score_list: Vec<u32>,
    pub watcher_ids: Vec<u32>,
}

impl Row for VintageHuntingRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `ActivityVintageHuntingMonsterExcelConfigData`: a captured animal type and its monsters.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct VintageHuntingMonsterRow {
    pub id: u32,
    pub monster_id_list: Vec<MonsterId>,
}

impl Row for VintageHuntingMonsterRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `VintageMarketBargainExcelConfigData`, a market bargain and the parent quest that pays it.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct VintageBargainRow {
    /// Scrambled 3.4 names, placed by value: each is a `BargainExcelConfigData` id with that quest.
    #[serde(rename = "OEOGFELFNOD")]
    pub bargain_id: u32,
    pub quest_id: MainQuestId,
    /// The bargain row's own `itemId`.
    #[serde(rename = "HEIFLGOBHPF")]
    pub quest_item_id: ItemId,
    #[serde(rename = "HMAMKCBOLJC")]
    pub fail_coin_num: u32,
}

impl Row for VintageBargainRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.bargain_id
    }
}

/// `VintageMarketDealExcelConfigData`, an item the market's traders ask for.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct VintageDealRow {
    pub item_id: ItemId,
    #[serde(deserialize_with = "drop_padding")]
    pub trader_config: Vec<VintageTraderDemand>,
}

impl Row for VintageDealRow {
    type Key = ItemId;

    fn key(&self) -> ItemId {
        self.item_id
    }
}

/// One trader's demand for a deal item.
///
/// `price` is coin A per item delivered.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct VintageTraderDemand {
    pub id: u32,
    pub num: u32,
    pub price: u32,
}

/// The 7.2 rows pad each trader list to two slots with `{}`.
impl Typed for VintageTraderDemand {
    fn is_padding(&self) -> bool {
        self.id == 0
    }
}

/// `ActivityArenaChallengeExcelConfigData`, one level of an arena of an arena challenge schedule.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ArenaChallengeRow {
    pub id: u32,
    pub schedule_id: u32,
    pub arena_challenge_id: u32,
    pub arena_challenge_level: u32,
    pub gallery_id: u32,
    pub watcher_id: u32,
    pub is_extra_level: bool,
}

impl Row for ArenaChallengeRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `ActivityArenaChallengePreviewExcelConfigData`, where a schedule's arenas are picked.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ArenaChallengePreviewRow {
    pub schedule_id: u32,
    pub center_pos_list: Vec<f32>,
}

impl ArenaChallengePreviewRow {
    /// None unless the row lists exactly x, y and z.
    ///
    /// 7.2's dungeon arena row lists none.
    pub fn center(&self) -> Option<Vec3> {
        match self.center_pos_list[..] {
            [x, y, z] => Some(Vec3::new(x, y, z)),
            _ => None,
        }
    }
}

impl Row for ArenaChallengePreviewRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.schedule_id
    }
}

/// `LuminanceStoneChallengeStageExcelConfigData`, one stage of the luminance stone track.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LuminanceStageRow {
    pub stage_id: u32,
    #[serde(rename = "bundleID")]
    pub bundle_id: u32,
    pub day_index: u32,
}

impl Row for LuminanceStageRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.stage_id
    }
}

/// `LuminanceStoneChallengeOverallExcelConfigData`.
///
/// Its scrambled final stage field is not read.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LuminanceOverallRow {
    pub id: u32,
    pub activity_id: u32,
    pub final_gallery_id: u32,
}

impl Row for LuminanceOverallRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `ActivityMistTrialLevelDataExcelConfigData`, one mist trial dungeon of a schedule.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ActivityMistTrialLevelRow {
    pub id: u32,
    pub schedule_id: u32,
    pub dungeon_id: DungeonId,
    /// The team server global value the floor's abilities read, `SGV_ABILITY_Mist_Level`.
    pub server_global_value_key: String,
    pub open_day: u32,
    /// `ActivityMistTrialAvatarDataExcelConfigData` ids the level lends.
    pub trial_avatar_id_list: Vec<u32>,
    /// `ActivityMistTrialStatisticsListExcelConfigData` ids the dungeon counts.
    pub statistics_id_list: Vec<u32>,
}

impl Row for ActivityMistTrialLevelRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `ActivityMistTrialAvatarDataExcelConfigData`, a trial avatar a schedule's levels can lend.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ActivityMistTrialAvatarRow {
    pub id: u32,
    pub schedule_id: u32,
    /// A `TrialAvatarExcelConfigData` id.
    pub trial_avatar_id: u32,
}

impl Row for ActivityMistTrialAvatarRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `ActivityMistTrialStatisticsListExcelConfigData`, one fight statistic a level counts.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ActivityMistTrialStatRow {
    pub id: u32,
    pub stat_name: TypeName<MistTrialStatType>,
    /// `param[0]` is a `,` list: challenge indices, attack tags, gadget ids or reaction codes.
    pub param: Vec<String>,
}

impl Row for ActivityMistTrialStatRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `ActivitySummerTimeFloatSignalExcelConfigData`, one float signal of the summer time mist zones.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SummerTimeFloatSignalRow {
    #[serde(rename = "Id")]
    pub id: u32,
    pub group_id: GroupId,
    pub config_id: ConfigId,
    pub mist_zone_id: u32,
    pub is_transfer_anchor: bool,
    /// Server-only 3.4 place in its mist zone, unique per zone. 0 on a 7.2-only pack.
    pub relative_order: u32,
}

impl Row for SummerTimeFloatSignalRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `ActivitySummerTimeRaceExcelConfigData`.
///
/// The group comes off the medal watchers.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SummerTimeRaceRow {
    #[serde(rename = "Id")]
    pub id: u32,
    pub activity_cond_id: u32,
    pub medal_watcher: Vec<u32>,
    pub gold_factor: u32,
    pub time_factor: u32,
}

impl Row for SummerTimeRaceRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `ActivitySummerTimeExcelConfigData`, the summer time preview data.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SummerTimePreviewRow {
    #[serde(rename = "Id")]
    pub id: u32,
    /// The open day the content closes on.
    pub content_duration: u32,
}

impl Row for SummerTimePreviewRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `FindHilichurlExcelConfigData`, one row per activity.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FindHilichurlRow {
    pub activity_id: u32,
    /// `FindHilichurlHiliWeiExcelConfigData` ids, one level per day.
    #[serde(rename = "HiliWeiIdList")]
    pub level_ids: Vec<u32>,
    /// `FindHilichurlAssignmentExcelConfigData` ids, two per day.
    pub assignment_id_list: Vec<u32>,
    /// A main quest id.
    pub end_quest_id: u32,
}

impl Row for FindHilichurlRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.activity_id
    }
}

/// `FindHilichurlHiliWeiExcelConfigData`, a day's group.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FindHilichurlLevelRow {
    pub id: u32,
    pub day_index: u32,
    pub group_id: GroupId,
}

impl Row for FindHilichurlLevelRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `FindHilichurlAssignmentExcelConfigData`: one of a day's assignments, a main quest.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FindHilichurlAssignmentRow {
    pub id: u32,
    pub day_index: u32,
    /// A day's quests are ordered by it.
    pub index: u32,
    #[serde(rename = "questID")]
    pub quest_id: u32,
}

impl Row for FindHilichurlAssignmentRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `ActivityAbilityGroupExcelConfigData`.
///
/// `abilityGroup` is a server column the 7.2 rows lack.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ActivityAbilityGroupRow {
    pub index: u32,
    pub activity_id: u32,
    /// 0 on a row drawn by index (fleur fair, dragonspine) rather than per avatar.
    pub avatar_id: AvatarId,
    pub ability_group: String,
}

impl Row for ActivityAbilityGroupRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.index
    }
}

/// `IrodoriFlowerThemeExcelConfigData`'s rows.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct IrodoriFlowerThemeRow {
    pub theme_id: u32,
    /// The flower shelf gadget the theme is arranged on.
    pub gadget_id: u32,
    pub unlock_day: u32,
    /// 7.2 strips it.
    pub flower_group_id: u32,
}

impl IrodoriFlowerThemeRow {
    /// `flowerGroupId`, else 3.4's value: each theme's group is its own id.
    pub fn group_id(&self) -> u32 {
        if self.flower_group_id == 0 {
            self.theme_id
        } else {
            self.flower_group_id
        }
    }
}

/// One slot of an `IrodoriFlowerGroupExcelConfigData` row's answer.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct IrodoriFlowerSlot {
    pub slot_identifier: String,
    pub config_id: u32,
}

/// `IrodoriFlowerGroupExcelConfigData`: the arrangement that satisfies a theme. 7.2 strips it.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct IrodoriFlowerGroupRow {
    pub group_id: u32,
    pub flower_list: Vec<IrodoriFlowerSlot>,
}

impl Row for IrodoriFlowerGroupRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.group_id
    }
}

/// `IrodoriMasterLevelExcelConfigData`.
///
/// A level opens only with its row.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct IrodoriMasterLevelRow {
    pub id: u32,
    pub scene_id: SceneId,
    pub group_id: GroupId,
    pub point_id: PointId,
    pub gallery_id: u32,
    pub trial_avatar_list: Vec<u32>,
}

impl Row for IrodoriMasterLevelRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

impl Row for IrodoriFlowerThemeRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.theme_id
    }
}

/// `AsterMidDifficultyExcelConfigData`, read by `CreateAsterMidGeneralRewardGadget` and the pick.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AsterMidDifficultyRow {
    pub id: u32,
    pub drop_id: DropId,
    pub reward_id: RewardId,
    pub resin: u32,
    pub monster_level: u32,
    pub world_level_vec: Vec<u32>,
}

impl Row for AsterMidDifficultyRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

const DUNGEON_BONUS: &str = "SOURCE_TYPE_DUNGEON";
/// Newer than 3.4: the 7.2 client's dungeon double drop pick reads it with `SOURCE_TYPE_DUNGEON`.
const RELIQUARY_DUNGEON_BONUS: &str = "SOURCE_TYPE_RELIQUARY_DUNGEON";
const BLOSSOM_BONUS: &str = "SOURCE_TYPE_BLOSSOM";

/// `OpActivityBonusExcelConfigData`: a double drop bonus and the sources it covers.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct OpActivityBonusRow {
    pub bonus_id: u32,
    /// `SOURCE_TYPE_DUNGEON`, `SOURCE_TYPE_BLOSSOM`, ...
    pub source_type: String,
    /// `"4200,4201"`: the dungeon ids of a dungeon bonus, the refresh ids of a blossom one.
    pub source_param: String,
    /// The drop rolls a claim under this bonus makes.
    pub bonus_ratio: u32,
    /// Read for a dungeon bonus only.
    pub open_level: u32,
}

impl OpActivityBonusRow {
    /// The dungeons this row's bonus applies to.
    pub fn dungeons(&self) -> Vec<DungeonId> {
        self.source_ids(&[DUNGEON_BONUS, RELIQUARY_DUNGEON_BONUS])
            .into_iter()
            .map(DungeonId)
            .collect()
    }

    /// The same rewrite's `refresh_id_bonus_map` entries: blossom chest refresh ids.
    pub fn blossom_refreshes(&self) -> Vec<u32> {
        self.source_ids(&[BLOSSOM_BONUS])
    }

    fn source_ids(&self, source_types: &[&str]) -> Vec<u32> {
        if !source_types.contains(&self.source_type.as_str()) {
            return Vec::new();
        }
        self.source_param
            .split([',', ';'])
            .filter_map(|id| id.trim().parse().ok())
            .collect()
    }
}

impl Row for OpActivityBonusRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.bonus_id
    }
}

/// `Area::Activity`.
///
/// Every file is optional, and a pack without them opens no activity.
#[derive(Debug, Default)]
pub struct ActivityTables {
    pub activities: Table<NewActivityRow>,
    pub conds: Table<ActivityCondRow>,
    /// Empty when the pack has no `Server/NewActivityCondGroupExcelConfigData.json`.
    pub cond_groups: Table<ActivityCondGroupRow>,
    pub watchers: Table<ActivityWatcherRow>,
    pub score_rewards: Table<ScoreRewardRow>,
    pub score_limits: Table<ScoreLimitRow>,
    pub push_tips: Table<ActivityPushTipsRow>,
    pub treasure_seelie_regions: Table<TreasureSeelieRegionRow>,
    pub treasure_hunt_v4_regions: Table<TreasureHuntV4RegionRow>,
    /// Read by the coin collect gallery.
    pub coin_collect_levels: Table<CoinCollectLevelRow>,
    /// Read by the coin collect gallery binding.
    pub coin_collect_skills: Table<CoinCollectSkillRow>,
    pub instable_spray_buffs: Table<InstableSprayBuffRow>,
    pub instable_spray_difficulties: Table<InstableSprayDifficultyRow>,
    /// Empty when the pack has no `Server/InstableSprayGacha.json`.
    pub instable_spray_gacha: Table<InstableSprayGachaRow>,
    pub instable_spray_levels: Table<InstableSprayLevelRow>,
    pub instable_spray_stages: Table<InstableSprayStageRow>,
    pub mechanicus: Table<MechanicusRow>,
    pub mechanicus_difficulties: Table<MechanicusDifficultyRow>,
    pub mechanicus_map_points: Table<MechanicusMapPointRow>,
    pub expedition_challenges: Table<ExpeditionChallengeRow>,
    pub expedition_paths: Table<ExpeditionPathRow>,
    pub expedition_difficulties: Table<ExpeditionDifficultyRow>,
    pub expedition_bonuses: Table<ExpeditionBonusRow>,
    pub expedition_marks: Table<ExpeditionMarkRow>,
    pub vintage_presents: Table<VintagePresentRow>,
    pub vintage_camps: Table<VintageCampRow>,
    pub vintage_decos: Table<VintageDecoRow>,
    pub vintage_hunts: Table<VintageHuntingRow>,
    pub vintage_hunting_monsters: Table<VintageHuntingMonsterRow>,
    pub vintage_bargains: Table<VintageBargainRow>,
    pub vintage_deals: Table<VintageDealRow>,
    pub vintage_market: VintageMarketTables,
    pub luminance_stages: Table<LuminanceStageRow>,
    pub luminance_overalls: Table<LuminanceOverallRow>,
    pub mist_trial_levels: Table<ActivityMistTrialLevelRow>,
    pub mist_trial_avatars: Table<ActivityMistTrialAvatarRow>,
    pub mist_trial_stats: Table<ActivityMistTrialStatRow>,
    pub summer_time_float_signals: Table<SummerTimeFloatSignalRow>,
    pub summer_time_races: Table<SummerTimeRaceRow>,
    pub summer_time_previews: Table<SummerTimePreviewRow>,
    pub find_hilichurls: Table<FindHilichurlRow>,
    pub find_hilichurl_levels: Table<FindHilichurlLevelRow>,
    pub find_hilichurl_assignments: Table<FindHilichurlAssignmentRow>,
    pub aster_mid_difficulties: Table<AsterMidDifficultyRow>,
    pub op_activity_bonuses: Table<OpActivityBonusRow>,
    /// Empty when the pack has no `Server/NewActivityExec.json`.
    pub day_execs: MultiTable<ActivityDayExec>,
    /// Empty when the pack has no `Server/ActivitySchedule.json`. Read by multi's calendar.
    pub schedules: Table<ActivityScheduleRow>,
    /// Empty when the pack has no `Server/NewActivityItemLimit.json`.
    pub item_limits: ActivityItemLimits,
    /// Empty when the pack has no `Server/NewActivityDrop.json`.
    pub drops: ActivityDrops,
    pub fleur_fair_dungeons: Table<FleurFairDungeonRow>,
    pub fleur_fair_chapters: Table<FleurFairChapterRow>,
    pub fleur_fair_minigames: Table<FleurFairMiniGameRow>,
    pub fleur_fair_previews: Table<FleurFairPreviewRow>,
    pub music_game_basics: Table<MusicGameBasicRow>,
    pub music_infos: Table<MusicInfoRow>,
    pub graven_camp_stages: Table<GravenInnocenceCampStageRow>,
    pub graven_camp_levels: Table<GravenInnocenceCampLevelRow>,
    pub graven_race_levels: Table<GravenInnocenceRaceLevelRow>,
    pub graven_photo_stages: Table<GravenInnocencePhotoStageRow>,
    pub graven_carve_stages: Table<GravenInnocenceCarveStageRow>,
    pub graven_overalls: Table<GravenInnocenceRow>,
    pub graven_photo_objects: Table<GravenInnocencePhotoObjectRow>,
    pub irodori_flower_themes: Table<IrodoriFlowerThemeRow>,
    pub irodori_flower_groups: Table<IrodoriFlowerGroupRow>,
    pub irodori_master_levels: Table<IrodoriMasterLevelRow>,
    /// The ability group rule rows.
    pub ability_groups: Table<ActivityAbilityGroupRow>,
    pub irodori_poetry: IrodoriPoetryTables,
    pub irodori_chess: IrodoriChessTables,
    pub sales: Table<ActivitySaleRow>,
    /// No 3.4 or 7.2 exec registers one. Read by nothing yet.
    pub time_groups: Table<ActivityTimeGroupRow>,
    /// By schedule id, the avatar card selection rows.
    pub avatar_selections: Table<AvatarSelectionRow>,
    pub arena_challenges: Table<ArenaChallengeRow>,
    pub arena_challenge_previews: Table<ArenaChallengePreviewRow>,
    pub effigy: EffigyTables,
    pub slab: SlabTables,
    pub bounce_conjuring: BounceConjuringTables,
    pub char_amusement: CharAmusementTables,
    pub crystal_link: CrystalLinkTables,
    pub chess: ChessTables,
    pub fungus: FungusTables,
    pub gacha_activity: GachaActivityTables,
    pub gear: GearTables,
    pub aster: AsterTables,
    pub bartender: BartenderTables,
    pub buoyant_combat: BuoyantCombatTables,
    pub electrohercules: ElectroherculesTables,
    pub roguelike: RoguelikeTables,
    pub rogue_diary: RogueDiaryTables,
    pub treasure_map: TreasureMapTables,
    pub winter_camp: WinterCampTables,
    pub hide_and_seek: HideAndSeekTables,
    /// 3.4's exhibition rows. Empty when the pack has none.
    pub exhibition: ExhibitionTables,
    pub ley_line: LeyLineTables,
    pub reunion: ReunionTables,
    pub salesman: SalesmanTables,
    pub salvage: SalvageTables,
    pub delivery: DeliveryTables,
    pub echo_shell: EchoShellTables,
    pub spice: SpiceTables,
    pub sumo: SumoTables,
    pub photo: PhotoTables,
    pub trial_avatar: TrialAvatarActivityTables,
    pub op: OpActivityTables,
    pub h5: H5ActivityTables,
    pub beyond_handbook_watchers: Table<BeyondHandbookWatcherRow>,
    pub ranked_match: RankedMatchTables,
}

/// `[point]` in the main world, or `[point, scene]`.
fn locked_point(params: &[String]) -> Option<(SceneId, PointId)> {
    let point = params.first()?.parse().ok()?;
    let scene = match params.get(1) {
        Some(scene) => SceneId(scene.parse().ok()?),
        None => MAIN_WORLD_SCENE,
    };

    Some((scene, PointId(point)))
}

impl ActivityTables {
    /// The level whose `dungeonList` holds it, else 0.
    pub fn mechanicus_difficult_level(&self, dungeon_id: u32) -> u32 {
        let mut levels = self.mechanicus_difficulties.iter();
        let row = levels.find(|row| row.dungeon_list.contains(&dungeon_id));

        row.map_or(0, |row| row.level)
    }

    /// The points a cond locks again on expiry, each with those conds.
    pub fn expiring_points(&self) -> BTreeMap<(SceneId, PointId), Vec<u32>> {
        let mut points: BTreeMap<_, Vec<u32>> = BTreeMap::new();
        for cond in self.conds.iter() {
            let locks = cond
                .expire_exec
                .iter()
                .filter(|exec| exec.exec_type.known() == Some(NewActivityActionType::LockPoint));
            for exec in locks {
                let Some(point) = locked_point(&exec.param) else {
                    continue;
                };
                points.entry(point).or_default().push(cond.cond_id);
            }
        }

        points
    }

    pub(crate) fn load(pack: &PackDir) -> Result<Self, Vec<PackError>> {
        let mut errors = Vec::new();
        let activities = table(pack, NEW_ACTIVITY_EXCEL, &mut errors);
        let day_execs = read_rows(pack, DAY_EXEC_OVERLAY, Presence::Optional)
            .and_then(|rows| check_day_execs(DAY_EXEC_OVERLAY, &activities, rows))
            .unwrap_or_else(|error| {
                errors.push(error);
                MultiTable::default()
            });

        let fleur_fair_dungeons = read_rows(pack, FLEUR_FAIR_DUNGEON_EXCEL, Presence::Optional)
            .and_then(|rows| check_fleur_fair_dungeons(FLEUR_FAIR_DUNGEON_EXCEL, rows))
            .unwrap_or_else(|error| {
                errors.push(error);
                Table::default()
            });

        let sales = read_rows(pack, SALE_EXCEL, Presence::Optional)
            .and_then(|rows| check_sales(SALE_EXCEL, rows))
            .unwrap_or_else(|error| {
                errors.push(error);
                Table::default()
            });

        let time_groups = read_rows(pack, TIME_GROUP_EXCEL, Presence::Optional)
            .and_then(|rows| check_time_groups(TIME_GROUP_EXCEL, rows))
            .unwrap_or_else(|error| {
                errors.push(error);
                Table::default()
            });

        let item_limits = read_rows(pack, ITEM_LIMIT_OVERLAY, Presence::Optional)
            .and_then(|rows| activity_item_limits(ITEM_LIMIT_OVERLAY, rows))
            .unwrap_or_else(|error| {
                errors.push(error);
                ActivityItemLimits::default()
            });

        let drops = read_rows(pack, DROP_OVERLAY, Presence::Optional)
            .and_then(|rows| activity_drops(DROP_OVERLAY, rows))
            .unwrap_or_else(|error| {
                errors.push(error);
                ActivityDrops::default()
            });

        let tables = Self {
            activities,
            conds: conds(pack, &mut errors),
            cond_groups: table(pack, COND_GROUP_OVERLAY, &mut errors),
            watchers: table(pack, WATCHER_EXCEL, &mut errors),
            score_rewards: table(pack, SCORE_REWARD_EXCEL, &mut errors),
            score_limits: table(pack, SCORE_LIMIT_EXCEL, &mut errors),
            push_tips: table(pack, PUSH_TIPS_EXCEL, &mut errors),
            treasure_seelie_regions: table(pack, TREASURE_SEELIE_REGION_EXCEL, &mut errors),
            treasure_hunt_v4_regions: table(pack, TREASURE_HUNT_V4_REGION_EXCEL, &mut errors),
            coin_collect_levels: table(pack, COIN_COLLECT_LEVEL_EXCEL, &mut errors),
            coin_collect_skills: table(pack, COIN_COLLECT_SKILL_EXCEL, &mut errors),
            instable_spray_buffs: table(pack, INSTABLE_SPRAY_BUFF_EXCEL, &mut errors),
            instable_spray_difficulties: table(pack, INSTABLE_SPRAY_DIFFICULTY_EXCEL, &mut errors),
            instable_spray_gacha: table(pack, INSTABLE_SPRAY_GACHA_OVERLAY, &mut errors),
            instable_spray_levels: table(pack, INSTABLE_SPRAY_LEVEL_EXCEL, &mut errors),
            instable_spray_stages: table(pack, INSTABLE_SPRAY_STAGE_EXCEL, &mut errors),
            mechanicus: table(pack, MECHANICUS_EXCEL, &mut errors),
            mechanicus_difficulties: table(pack, MECHANICUS_DIFFICULTY_EXCEL, &mut errors),
            mechanicus_map_points: table(pack, MECHANICUS_MAP_POINT_EXCEL, &mut errors),
            expedition_challenges: table(pack, EXPEDITION_CHALLENGE_EXCEL, &mut errors),
            expedition_paths: table(pack, EXPEDITION_PATH_EXCEL, &mut errors),
            expedition_difficulties: table(pack, EXPEDITION_DIFFICULTY_EXCEL, &mut errors),
            expedition_bonuses: table(pack, EXPEDITION_BONUS_EXCEL, &mut errors),
            expedition_marks: table(pack, EXPEDITION_MARK_EXCEL, &mut errors),
            vintage_presents: table(pack, VINTAGE_PRESENT_EXCEL, &mut errors),
            vintage_camps: table(pack, VINTAGE_CAMP_EXCEL, &mut errors),
            vintage_decos: table(pack, VINTAGE_DECO_EXCEL, &mut errors),
            vintage_hunts: table(pack, VINTAGE_HUNTING_EXCEL, &mut errors),
            vintage_hunting_monsters: table(pack, VINTAGE_HUNTING_MONSTER_EXCEL, &mut errors),
            vintage_bargains: table(pack, VINTAGE_BARGAIN_EXCEL, &mut errors),
            vintage_deals: table(pack, VINTAGE_DEAL_EXCEL, &mut errors),
            vintage_market: VintageMarketTables::load(pack, &mut errors),
            luminance_stages: table(pack, LUMINANCE_STAGE_EXCEL, &mut errors),
            luminance_overalls: table(pack, LUMINANCE_OVERALL_EXCEL, &mut errors),
            mist_trial_levels: table(pack, MIST_TRIAL_LEVEL_EXCEL, &mut errors),
            mist_trial_avatars: table(pack, MIST_TRIAL_AVATAR_EXCEL, &mut errors),
            mist_trial_stats: table(pack, MIST_TRIAL_STAT_EXCEL, &mut errors),
            summer_time_float_signals: table(pack, SUMMER_TIME_FLOAT_SIGNAL_EXCEL, &mut errors),
            summer_time_races: table(pack, SUMMER_TIME_RACE_EXCEL, &mut errors),
            summer_time_previews: table(pack, SUMMER_TIME_PREVIEW_EXCEL, &mut errors),
            find_hilichurls: table(pack, FIND_HILICHURL_EXCEL, &mut errors),
            find_hilichurl_levels: table(pack, FIND_HILICHURL_LEVEL_EXCEL, &mut errors),
            find_hilichurl_assignments: table(pack, FIND_HILICHURL_ASSIGNMENT_EXCEL, &mut errors),
            aster_mid_difficulties: table(pack, ASTER_MID_DIFFICULTY_EXCEL, &mut errors),
            op_activity_bonuses: table(pack, OP_ACTIVITY_BONUS_EXCEL, &mut errors),
            day_execs,
            schedules: table(pack, SCHEDULE_OVERLAY, &mut errors),
            item_limits,
            drops,
            fleur_fair_dungeons,
            fleur_fair_chapters: table(pack, FLEUR_FAIR_CHAPTER_EXCEL, &mut errors),
            fleur_fair_minigames: table(pack, FLEUR_FAIR_MINIGAME_EXCEL, &mut errors),
            fleur_fair_previews: table(pack, FLEUR_FAIR_PREVIEW_EXCEL, &mut errors),
            music_game_basics: table(pack, MUSIC_GAME_BASIC_EXCEL, &mut errors),
            music_infos: table(pack, MUSIC_INFO_EXCEL, &mut errors),
            graven_camp_stages: table(pack, GRAVEN_CAMP_STAGE_EXCEL, &mut errors),
            graven_camp_levels: table(pack, GRAVEN_CAMP_LEVEL_EXCEL, &mut errors),
            graven_race_levels: table(pack, GRAVEN_RACE_LEVEL_EXCEL, &mut errors),
            graven_photo_stages: table(pack, GRAVEN_PHOTO_STAGE_EXCEL, &mut errors),
            graven_carve_stages: table(pack, GRAVEN_CARVE_STAGE_EXCEL, &mut errors),
            graven_overalls: table(pack, GRAVEN_EXCEL, &mut errors),
            graven_photo_objects: table(pack, GRAVEN_PHOTO_OBJECT_EXCEL, &mut errors),
            irodori_flower_themes: table(pack, IRODORI_FLOWER_THEME_EXCEL, &mut errors),
            irodori_flower_groups: table(pack, IRODORI_FLOWER_GROUP_EXCEL, &mut errors),
            irodori_master_levels: table(pack, IRODORI_MASTER_LEVEL_EXCEL, &mut errors),
            ability_groups: table(pack, ABILITY_GROUP_EXCEL, &mut errors),
            irodori_poetry: IrodoriPoetryTables::load(pack, &mut errors),
            irodori_chess: IrodoriChessTables::load(pack, &mut errors),
            sales,
            time_groups,
            avatar_selections: table(pack, AVATAR_SELECTION_EXCEL, &mut errors),
            arena_challenges: table(pack, ARENA_CHALLENGE_EXCEL, &mut errors),
            arena_challenge_previews: table(pack, ARENA_CHALLENGE_PREVIEW_EXCEL, &mut errors),
            effigy: EffigyTables::load(pack, &mut errors),
            slab: SlabTables::load(pack, &mut errors),
            bounce_conjuring: BounceConjuringTables::load(pack, &mut errors),
            char_amusement: CharAmusementTables::load(pack, &mut errors),
            crystal_link: CrystalLinkTables::load(pack, &mut errors),
            chess: ChessTables::load(pack, &mut errors),
            fungus: FungusTables::load(pack, &mut errors),
            gacha_activity: GachaActivityTables::load(pack, &mut errors),
            gear: GearTables::load(pack, &mut errors),
            aster: AsterTables::load(pack, &mut errors),
            bartender: BartenderTables::load(pack, &mut errors),
            buoyant_combat: BuoyantCombatTables::load(pack, &mut errors),
            electrohercules: ElectroherculesTables::load(pack, &mut errors),
            roguelike: RoguelikeTables::load(pack, &mut errors),
            rogue_diary: RogueDiaryTables::load(pack, &mut errors),
            treasure_map: TreasureMapTables::load(pack, &mut errors),
            winter_camp: WinterCampTables::load(pack, &mut errors),
            hide_and_seek: HideAndSeekTables::load(pack, &mut errors),
            exhibition: ExhibitionTables::load(pack, &mut errors),
            ley_line: LeyLineTables::load(pack, &mut errors),
            reunion: ReunionTables::load(pack, &mut errors),
            salesman: SalesmanTables::load(pack, &mut errors),
            salvage: SalvageTables::load(pack, &mut errors),
            delivery: DeliveryTables::load(pack, &mut errors),
            echo_shell: EchoShellTables::load(pack, &mut errors),
            spice: SpiceTables::load(pack, &mut errors),
            sumo: SumoTables::load(pack, &mut errors),
            photo: PhotoTables::load(pack, &mut errors),
            trial_avatar: TrialAvatarActivityTables::load(pack, &mut errors),
            op: OpActivityTables::load(pack, &mut errors),
            h5: H5ActivityTables::load(pack, &mut errors),
            beyond_handbook_watchers: table(pack, HANDBOOK_WATCHER_EXCEL, &mut errors),
            ranked_match: RankedMatchTables::load(pack, &mut errors),
        };

        if errors.is_empty() {
            Ok(tables)
        } else {
            Err(errors)
        }
    }

    pub(crate) fn row_counts(&self) -> Vec<usize> {
        let mut counts = vec![
            self.activities.len(),
            self.conds.len(),
            self.cond_groups.len(),
            self.watchers.len(),
            self.score_rewards.len(),
            self.score_limits.len(),
            self.push_tips.len(),
            self.treasure_seelie_regions.len(),
            self.treasure_hunt_v4_regions.len(),
            self.coin_collect_levels.len(),
            self.coin_collect_skills.len(),
            self.instable_spray_buffs.len(),
            self.instable_spray_difficulties.len(),
            self.instable_spray_gacha.len(),
            self.instable_spray_levels.len(),
            self.instable_spray_stages.len(),
            self.mechanicus.len(),
            self.mechanicus_difficulties.len(),
            self.mechanicus_map_points.len(),
            self.expedition_challenges.len(),
            self.expedition_paths.len(),
            self.expedition_difficulties.len(),
            self.expedition_bonuses.len(),
            self.expedition_marks.len(),
            self.vintage_presents.len(),
            self.vintage_camps.len(),
            self.vintage_decos.len(),
            self.vintage_hunts.len(),
            self.vintage_hunting_monsters.len(),
            self.vintage_bargains.len(),
            self.vintage_deals.len(),
            self.luminance_stages.len(),
            self.luminance_overalls.len(),
            self.mist_trial_levels.len(),
            self.mist_trial_avatars.len(),
            self.mist_trial_stats.len(),
            self.summer_time_float_signals.len(),
            self.summer_time_races.len(),
            self.summer_time_previews.len(),
            self.find_hilichurls.len(),
            self.find_hilichurl_levels.len(),
            self.find_hilichurl_assignments.len(),
            self.aster_mid_difficulties.len(),
            self.op_activity_bonuses.len(),
            self.day_execs.len(),
            self.schedules.len(),
            self.fleur_fair_dungeons.len(),
            self.fleur_fair_chapters.len(),
            self.fleur_fair_minigames.len(),
            self.fleur_fair_previews.len(),
            self.music_game_basics.len(),
            self.music_infos.len(),
            self.graven_camp_stages.len(),
            self.graven_camp_levels.len(),
            self.graven_race_levels.len(),
            self.graven_photo_stages.len(),
            self.graven_carve_stages.len(),
            self.graven_overalls.len(),
            self.graven_photo_objects.len(),
            self.irodori_flower_themes.len(),
            self.irodori_flower_groups.len(),
            self.irodori_master_levels.len(),
            self.ability_groups.len(),
            self.sales.len(),
            self.time_groups.len(),
            self.avatar_selections.len(),
            self.arena_challenges.len(),
            self.arena_challenge_previews.len(),
        ];
        counts.extend(self.effigy.row_counts());
        counts.extend(self.slab.row_counts());
        counts.extend(self.bounce_conjuring.row_counts());
        counts.extend(self.char_amusement.row_counts());
        counts.extend(self.crystal_link.row_counts());
        counts.extend(self.chess.row_counts());
        counts.extend(self.irodori_poetry.row_counts());
        counts.extend(self.irodori_chess.row_counts());
        counts.extend(self.fungus.row_counts());
        counts.extend(self.gacha_activity.row_counts());
        counts.extend(self.gear.row_counts());
        counts.extend(self.aster.row_counts());
        counts.extend(self.bartender.row_counts());
        counts.extend(self.buoyant_combat.row_counts());
        counts.extend(self.electrohercules.row_counts());
        counts.extend(self.roguelike.row_counts());
        counts.extend(self.rogue_diary.row_counts());
        counts.extend(self.treasure_map.row_counts());
        counts.extend(self.winter_camp.row_counts());
        counts.extend(self.hide_and_seek.row_counts());
        counts.extend(self.exhibition.row_counts());
        counts.extend(self.ley_line.row_counts());
        counts.extend(self.reunion.row_counts());
        counts.extend(self.salesman.row_counts());
        counts.extend(self.salvage.row_counts());
        counts.extend(self.delivery.row_counts());
        counts.extend(self.echo_shell.row_counts());
        counts.extend(self.spice.row_counts());
        counts.extend(self.sumo.row_counts());
        counts.extend(self.photo.row_counts());
        counts.extend(self.trial_avatar.row_counts());
        counts.extend(self.vintage_market.row_counts());
        counts.extend(self.op.row_counts());
        counts.extend(self.h5.row_counts());
        counts.push(self.beyond_handbook_watchers.len());
        counts.extend(self.ranked_match.row_counts());

        counts
    }
}

/// The excel conds with the overlay's server columns written on.
fn conds(pack: &PackDir, errors: &mut Vec<PackError>) -> Table<ActivityCondRow> {
    let merged = read_rows(pack, COND_EXCEL, Presence::Optional).and_then(|mut conds| {
        let server = read_rows(pack, COND_SERVER_OVERLAY, Presence::Optional)?;
        apply_cond_server_rows(COND_SERVER_OVERLAY, &mut conds, server)?;

        Table::from_rows(COND_EXCEL, conds)
    });

    merged.unwrap_or_else(|error| {
        errors.push(error);
        Table::default()
    })
}

pub(super) fn table<R: Row + for<'de> Deserialize<'de>>(
    pack: &PackDir,
    path: &str,
    errors: &mut Vec<PackError>,
) -> Table<R> {
    let rows = read_rows(pack, path, Presence::Optional).unwrap_or_else(|error| {
        errors.push(error);
        Vec::new()
    });

    Table::from_rows(path, rows).unwrap_or_else(|error| {
        errors.push(error);
        Table::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exec(action: NewActivityActionType, params: &[&str]) -> ActivityCondExec {
        ActivityCondExec {
            exec_type: TypeName::Known(action),
            param: params.iter().map(|param| (*param).to_owned()).collect(),
        }
    }

    #[test]
    fn expiring_points_are_the_points_an_expire_exec_locks_in_the_main_world_or_its_scene() {
        use NewActivityActionType::{LockPoint, UnlockPoint};

        let aster = ActivityCondRow {
            cond_id: 2001302,
            meet_exec: vec![exec(UnlockPoint, &["216"]), exec(LockPoint, &["300"])],
            expire_exec: vec![exec(LockPoint, &["216"])],
            ..ActivityCondRow::default()
        };
        let island = ActivityCondRow {
            cond_id: 2013011,
            expire_exec: vec![exec(LockPoint, &["18", "6"]), exec(LockPoint, &["x"])],
            ..ActivityCondRow::default()
        };
        let rerun = ActivityCondRow {
            cond_id: 2001303,
            expire_exec: vec![exec(LockPoint, &["216"]), exec(UnlockPoint, &["217"])],
            ..ActivityCondRow::default()
        };
        let tables = ActivityTables {
            conds: Table::from_rows("conds", vec![aster, island, rerun]).unwrap(),
            ..ActivityTables::default()
        };

        let expected = BTreeMap::from([
            ((SceneId(3), PointId(216)), vec![2001302, 2001303]),
            ((SceneId(6), PointId(18)), vec![2013011]),
        ]);
        assert_eq!(tables.expiring_points(), expected);
    }

    #[test]
    fn a_cond_row_reads_the_obfuscated_param_key_and_drops_the_padding() {
        let json = r#"{"cond": [{}, {"BGLJBDDGCPF": ["70661", "1"],
            "type": "NEW_ACTIVITY_COND_QUEST_GLOBAL_VAR_EQUAL"}, {}], "condId": 5041002}"#;

        let row: ActivityCondRow = serde_json::from_str(json).unwrap();

        let item = &row.items[..];
        assert_eq!(item.len(), 1);
        assert_eq!(
            item[0].cond_type,
            TypeName::Known(NewActivityCondType::QuestGlobalVarEqual)
        );
        assert_eq!((item[0].param(0), item[0].param(1)), (Some(70661), Some(1)));
        assert_eq!(row.cond_comb, LogicType::None);
    }

    #[test]
    fn a_mechanicus_difficulty_keys_its_level_by_each_dungeon() {
        let json = r#"[{"buildGearLimit": 14, "coinRate": 140, "descTextMapHash": 914443223,
            "dungeonList": [7003, 7009], "level": 3},
            {"buildGearLimit": 14, "descTextMapHash": 568261511, "dungeonList": [7000],
            "level": 9999}]"#;
        let rows: Vec<MechanicusDifficultyRow> = serde_json::from_str(json).unwrap();
        let tables = ActivityTables {
            mechanicus_difficulties: Table::from_rows("difficulties", rows).unwrap(),
            ..ActivityTables::default()
        };

        let levels = [7003, 7009, 7000, 7001].map(|id| tables.mechanicus_difficult_level(id));

        assert_eq!(levels, [3, 3, 9999, 0]);
    }

    #[test]
    fn a_mechanicus_row_reads_its_upper_case_id_and_teach_level() {
        let json = r#"[{"matchPlayerLimit": 2, "mechanicusID": 1, "openMapList": [1, 2],
            "teachDifficultLevel": 9999, "ticketItemID": 200004}, {"mechanicusID": 2}]"#;
        let rows: Vec<MechanicusRow> = serde_json::from_str(json).unwrap();

        let read: Vec<(u32, u32)> = rows
            .iter()
            .map(|row| (row.mechanicus_id, row.teach_difficult_level))
            .collect();

        assert_eq!(read, [(1, 9999), (2, 0)]);
    }

    #[test]
    fn a_post_3_4_type_keeps_its_name() {
        let json = r#"{"activityId": 5343, "activityType": "NEW_ACTIVITY_NATLAN_TOUR",
            "condGroupId": [5343001], "watcherId": [15343001]}"#;

        let row: NewActivityRow = serde_json::from_str(json).unwrap();

        let name = TypeName::Unknown("NEW_ACTIVITY_NATLAN_TOUR".into());
        assert_eq!(row.activity_type, name);
        assert_eq!(
            (row.cond_group, row.watchers),
            (vec![5343001], vec![15343001])
        );
    }

    #[test]
    fn a_row_reads_the_coins_it_owns() {
        let json = r#"{"activityId": 2017, "activityType": "NEW_ACTIVITY_FUNGUS_FIGHTER",
            "activityCoinIdList": [151, 152]}"#;

        let row: NewActivityRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.coins, [ItemId(151), ItemId(152)]);
    }

    #[test]
    fn expedition_path_rows_read_their_elements_rewards_and_scrambled_refresh_count() {
        let path = r#"{"basicRewardId": 3007001, "bonusRewardId": 3007101, "difficultyId": 1,
            "id": 1, "levelRewardList": [3007101, 3007201, 3007301], "superElement": "1;4"}"#;
        let difficulty = r#"{"GGFGHDCGOND": 2, "KOBKFAOOHPJ": 2, "coef": 0.4, "id": 2,
            "maxPlayer": 4, "minPlayer": 2, "needHours": 10}"#;
        let bonus = r#"{"avatarLevel": 21, "id": 2, "probability": 0.4}"#;

        let path: ExpeditionPathRow = serde_json::from_str(path).unwrap();
        let difficulty: ExpeditionDifficultyRow = serde_json::from_str(difficulty).unwrap();
        let bonus: ExpeditionBonusRow = serde_json::from_str(bonus).unwrap();

        assert_eq!(
            (path.id, path.difficulty_id, path.super_element),
            (1, 1, vec![1, 4])
        );

        let rewards = [3007101, 3007201, 3007301].map(RewardId);
        assert_eq!(path.level_reward_list, rewards);

        let team = (difficulty.min_player, difficulty.max_player);
        assert_eq!(
            (difficulty.need_hours, team, difficulty.refresh_count),
            (10, (2, 4), 2)
        );
        assert_eq!(difficulty.coef, 0.4);
        assert_eq!((bonus.avatar_level, bonus.probability), (21, 0.4));
    }

    #[test]
    fn an_expedition_challenge_row_reads_its_group_unlock_hour_and_reward() {
        let json = r#"{"centerRadius": 40, "groupId": 133209052, "id": 2,
            "rewardChallengeIndex": 233, "rewardId": 3007402, "superElement": "1;4;5",
            "unlockTime": 24}"#;

        let row: ExpeditionChallengeRow = serde_json::from_str(json).unwrap();

        assert_eq!((row.id, row.group_id), (2, GroupId(133209052)));
        assert_eq!((row.unlock_time, row.reward_id), (24, RewardId(3007402)));
    }

    #[test]
    fn a_vintage_bargain_row_reads_its_scrambled_keys() {
        let json = r#"{"HEIFLGOBHPF": 120049, "HMAMKCBOLJC": 3000, "OEOGFELFNOD": 7,
            "questId": 70518}"#;

        let row: VintageBargainRow = serde_json::from_str(json).unwrap();

        assert_eq!((row.bargain_id, row.quest_id), (7, MainQuestId(70518)));
        assert_eq!(
            (row.quest_item_id, row.fail_coin_num),
            (ItemId(120049), 3000)
        );
    }

    #[test]
    fn a_vintage_deal_row_drops_its_empty_trader_slot() {
        let json = r#"{"itemId": 100016, "traderConfig": [{},
            {"id": 30236, "num": 5, "price": 140}]}"#;

        let row: VintageDealRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.item_id, ItemId(100016));

        let demand = VintageTraderDemand { id: 30236, num: 5, price: 140 };
        assert_eq!(row.trader_config, [demand]);
    }

    #[test]
    fn a_vintage_present_row_reads_its_stage_day_groups_and_reward() {
        let json = r#"{"center": [1948, 226, -862], "circleRadius": 80,
            "groupIdList": [133004080, 201004010], "openDay": 5, "openOrder": 2,
            "presentId": 14, "presentType": "PRESENT_TYPE_SPECIAL", "rewardId": 3057317}"#;

        let row: VintagePresentRow = serde_json::from_str(json).unwrap();

        assert_eq!((row.present_id, row.open_order, row.open_day), (14, 2, 5));
        assert_eq!(row.group_id_list, [GroupId(133004080), GroupId(201004010)]);
        assert_eq!(row.reward_id, RewardId(3057317));
    }

    #[test]
    fn an_arena_challenge_row_reads_its_gallery_watcher_and_extra_flag() {
        let json = r#"{"arenaChallengeId": 1, "arenaChallengeLevel": 4,
            "challengeTarget1TextMapHash": 1, "galleryId": 5013, "id": 25, "isExtraLevel": true,
            "scheduleId": 5034001, "watcherId": 1503404}"#;

        let row: ArenaChallengeRow = serde_json::from_str(json).unwrap();

        let level = (
            row.schedule_id,
            row.arena_challenge_id,
            row.arena_challenge_level,
        );
        assert_eq!((row.id, level), (25, (5034001, 1, 4)));
        assert_eq!((row.gallery_id, row.watcher_id), (5013, 1503404));
        assert!(row.is_extra_level);
    }

    #[test]
    fn an_arena_challenge_preview_row_reads_its_center_only_from_three_numbers() {
        let json = r#"{"MIDDBMDMFKL": 7065503, "centerPosList": [1564.328, 252.1966, -1641.672],
            "rewardId": 30800, "scheduleId": 5019001}"#;
        let dungeon = r#"{"dungeonId": 9150, "scheduleId": 5214001}"#;

        let row: ArenaChallengePreviewRow = serde_json::from_str(json).unwrap();
        let dungeon: ArenaChallengePreviewRow = serde_json::from_str(dungeon).unwrap();

        assert_eq!(row.schedule_id, 5019001);
        assert_eq!(row.center(), Some(Vec3::new(1564.328, 252.1966, -1641.672)));
        assert_eq!(dungeon.center(), None);
    }

    #[test]
    fn a_luminance_stage_row_reads_its_bundle_and_day() {
        let json = r#"{"bundleID": 50790102, "dayIndex": 2, "pushTipsID": 11055,
            "questList": [71502, 71507], "stageId": 2, "watcherList": [1507902]}"#;

        let row: LuminanceStageRow = serde_json::from_str(json).unwrap();

        assert_eq!(
            (row.stage_id, row.bundle_id, row.day_index),
            (2, 50790102, 2)
        );
    }

    #[test]
    fn a_luminance_overall_row_reads_its_activity_and_final_gallery() {
        let json = r#"{"CNHGHCHNFJL": 5, "activityId": 5079, "finalGalleryId": 19001, "id": 1,
            "parentQuestIdList": [71501], "rewardPreviewId": 33350}"#;

        let row: LuminanceOverallRow = serde_json::from_str(json).unwrap();

        assert_eq!(
            (row.id, row.activity_id, row.final_gallery_id),
            (1, 5079, 19001)
        );
    }

    #[test]
    fn a_push_tips_row_reads_its_id_and_activity() {
        let json = r#"{"activityId": 2014, "pushTipsId": 2014001, "tutorialId": 1167}"#;

        let row: ActivityPushTipsRow = serde_json::from_str(json).unwrap();

        assert_eq!((row.push_tips_id, row.activity_id), (2014001, 2014));
    }

    #[test]
    fn a_score_limit_row_reads_its_scrambled_limit() {
        let json = r#"{"EFOPAOLAGCL": 1800, "activityID": 5023, "id": 5023002}"#;

        let row: ScoreLimitRow = serde_json::from_str(json).unwrap();

        assert_eq!(
            (row.id, row.activity_id, row.limit_value),
            (5023002, 5023, 1800)
        );
    }

    #[test]
    fn a_treasure_seelie_region_reads_the_scrambled_chest_group_key() {
        let json = r#"{"BCOAHGHJBDM": 133315072, "BDFHBDDOOAE": 72035,
            "FLCEHMHBBLC": [72017, 72028, 72034], "galleryId": 26001, "id": 1, "openDay": 1,
            "scheduleId": 5091001}"#;

        let row: TreasureSeelieRegionRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.chest_group_id, GroupId(133315072));

        let chests = [72017, 72028, 72034].map(ConfigId);
        assert_eq!(row.chest_config_id_list, chests);
        assert_eq!((row.id, row.schedule_id, row.open_day), (1, 5091001, 1));
    }

    #[test]
    fn a_treasure_hunt_v4_region_reads_its_scrambled_group_and_chests() {
        let json = r#"{"BLKLKAKAKPG": 713017, "KCIFJKDMCMF": 133403713,
            "NAPIHAHBOPC": [713030, 713007], "galleryId": 68004, "id": 1, "openDay": 1}"#;

        let row: TreasureHuntV4RegionRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.chest_group_id, GroupId(133403713));
        assert_eq!(row.chest_config_id_list, [713030, 713007].map(ConfigId));
        assert_eq!((row.id, row.open_day), (1, 1));
    }

    #[test]
    fn a_summer_time_float_signal_reads_its_capitalised_id_and_group() {
        let json = r#"{"Id": 1, "configId": 71001, "groupId": 144004071, "mistZoneId": 1,
            "vehicleConfigId": 71005, "vehicleGadgetId": 45001001}"#;

        let row: SummerTimeFloatSignalRow = serde_json::from_str(json).unwrap();

        assert_eq!((row.id, row.group_id), (1, GroupId(144004071)));
        assert_eq!((row.config_id, row.mist_zone_id), (ConfigId(71001), 1));
        assert!(!row.is_transfer_anchor);
        assert_eq!(row.relative_order, 0);
    }

    #[test]
    fn a_summer_time_float_signal_reads_its_anchor_flag_and_3_4_relative_order() {
        let json = r#"{"Id": 31, "configId": 93001, "groupId": 144002093, "mistZoneId": 1,
            "isTransferAnchor": true, "relativeOrder": 20}"#;

        let row: SummerTimeFloatSignalRow = serde_json::from_str(json).unwrap();

        assert!(row.is_transfer_anchor);
        assert_eq!(row.relative_order, 20);
    }

    #[test]
    fn a_summer_time_race_reads_its_7_2_shape() {
        let json = r#"{"Id": 1, "activityCondId": 2005021, "boatPointConfigId": 108096,
            "goldFactor": 1500, "levelTitleTextMapHash": 1443788822,
            "medalPoint": [10000, 20000, 30000], "medalWatcher": [1200501, 1200502, 1200503],
            "playerPointConfigId": 108100, "timeFactor": 150, "worldCoord": [604.0, 120.0, 233.0]}"#;

        let row: SummerTimeRaceRow = serde_json::from_str(json).unwrap();

        let expected = SummerTimeRaceRow {
            id: 1,
            activity_cond_id: 2005021,
            medal_watcher: vec![1200501, 1200502, 1200503],
            gold_factor: 1500,
            time_factor: 150,
        };
        assert_eq!(row, expected);
    }

    #[test]
    fn a_summer_time_preview_reads_its_content_duration() {
        let json = r#"{"Id": 1, "contentDuration": 21, "personalPreQuest": 1020204,
            "questIdList": [10200, 10201, 10202], "rewardPreview": 31703,
            "unlockPlayerLevel": 21, "unlockQuestID": 39604}"#;

        let row: SummerTimePreviewRow = serde_json::from_str(json).unwrap();

        assert_eq!((row.id, row.content_duration), (1, 21));
    }

    #[test]
    fn a_coin_collect_level_reads_its_gallery_coin_count_and_skills() {
        let json = r#"{"cutsceneId": 133004067, "galleryId": 33001, "id": 1,
            "skillNoList": [1, 2, 3], "totalBalloonsNum": 40, "totalTime": 120,
            "watcherList": [1511201]}"#;

        let row: CoinCollectLevelRow = serde_json::from_str(json).unwrap();

        assert_eq!(
            (row.id, row.gallery_id, row.total_balloons_num),
            (1, 33001, 40)
        );
        assert_eq!(row.skill_no_list, [1, 2, 3]);
    }

    #[test]
    fn a_coin_collect_skill_reads_its_abilities_and_leaves_the_unmapped_recharge_flag_false() {
        let json = r#"{"BBMGMBFLGFE": true, "abilityName": ["ActivityAbility_CoinCollect_Range_Eff"],
            "collectRangeBigger": true, "id": 3, "skillDescTextMapHash": 1}"#;

        let row: CoinCollectSkillRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.id, 3);
        assert_eq!(row.ability_name, ["ActivityAbility_CoinCollect_Range_Eff"]);
        assert!(!row.recharge_speed_faster);
        assert!(row.collect_range_bigger);
    }

    #[test]
    fn an_instable_spray_buff_reads_its_sgv() {
        let json = r#"{"abilityGroupName": "ActivityAbility_InstableSprayV2_ElecDamageUp",
            "countDownTime": 3.0, "elementType": 2, "id": 22, "sgv": "SGV_ELEC_BUFF"}"#;

        let row: InstableSprayBuffRow = serde_json::from_str(json).unwrap();

        assert_eq!((row.id, row.sgv.as_str()), (22, "SGV_ELEC_BUFF"));
    }

    #[test]
    fn an_instable_spray_level_and_gacha_stage_read_their_weights() {
        let level = r#"{"buffIdList": [22, 23, 40, 33], "buffWeightList": [40, 40, 10, 10],
            "galleryId": 46001, "levelId": 101, "trailAvatarList": [6053, 6047]}"#;
        let gacha = r#"{"buffCountWeightList": [80, 20, 0, 0], "stage": 1, "stageEndTime": 40}"#;

        let level: InstableSprayLevelRow = serde_json::from_str(level).unwrap();
        let gacha: InstableSprayGachaRow = serde_json::from_str(gacha).unwrap();

        assert_eq!((level.level_id, level.gallery_id), (101, 46001));
        assert_eq!(level.buff_id_list, [22, 23, 40, 33]);
        assert_eq!(level.buff_weight_list, [40, 40, 10, 10]);
        assert_eq!((gacha.stage, gacha.stage_end_time), (1, 40));
        assert_eq!(gacha.buff_count_weight_list, [80, 20, 0, 0]);
    }

    #[test]
    fn the_instable_spray_rows_read_their_7_2_shapes() {
        let stage = r#"{"dungeonId": 9102, "levelIdList": [107, 108, 109], "openDay": 1,
            "stageDescTextMapHash": 2330058402, "stageId": 1, "watcherList": [1512901]}"#;
        let difficulty = r#"{"difficultyDescTextMapHash": 3031540594, "difficultyLevel": 2,
            "initialDungeonLevel": 69, "scoreRatio": 2.0}"#;
        let level = r#"{"buffIdList": [22], "galleryId": 46001, "levelId": 101,
            "trailAvatarList": [6053, 6047]}"#;
        let buff = r#"{"abilityGroupName": "ActivityAbility_InstableSprayV2_ElecDamageUp",
            "id": 22, "sgv": "SGV_ELEC_BUFF"}"#;

        let stage: InstableSprayStageRow = serde_json::from_str(stage).unwrap();
        let difficulty: InstableSprayDifficultyRow = serde_json::from_str(difficulty).unwrap();
        let level: InstableSprayLevelRow = serde_json::from_str(level).unwrap();
        let buff: InstableSprayBuffRow = serde_json::from_str(buff).unwrap();

        assert_eq!(
            (stage.stage_id, stage.dungeon_id, stage.open_day),
            (1, 9102, 1)
        );
        assert_eq!(stage.level_id_list, [107, 108, 109]);
        assert_eq!(difficulty.key(), 2);
        assert_eq!(difficulty.initial_dungeon_level, 69);
        assert_eq!(difficulty.score_ratio, 2.0);
        assert_eq!(level.trail_avatar_list, [6053, 6047]);
        assert_eq!(
            buff.ability_group_name,
            "ActivityAbility_InstableSprayV2_ElecDamageUp"
        );
    }

    #[test]
    fn an_activity_ability_group_reads_its_index_and_server_name() {
        let json = r#"{"abilityGroup": "ActivityAbility_FleurFair_FireSubHurtUp",
            "activityId": 2003, "index": 13, "nameTextMapHash": 3273341469}"#;

        let row: ActivityAbilityGroupRow = serde_json::from_str(json).unwrap();

        assert_eq!((row.index, row.activity_id), (13, 2003));
        assert_eq!(row.ability_group, "ActivityAbility_FleurFair_FireSubHurtUp");
        assert_eq!(row.avatar_id, AvatarId(0));
    }

    #[test]
    fn an_aster_ability_group_row_reads_its_avatar() {
        let json = r#"{"activityId": 2001, "avatarId": 10000031, "index": 1,
            "nameTextMapHash": 3008118725}"#;

        let row: ActivityAbilityGroupRow = serde_json::from_str(json).unwrap();

        assert_eq!((row.index, row.avatar_id), (1, AvatarId(10_000_031)));
        assert!(row.ability_group.is_empty());
    }

    #[test]
    fn a_mist_trial_level_reads_its_schedule_dungeon_and_key() {
        let json = r#"{"dungeonId": 8303, "floorLevelList": [12, 13], "id": 16, "levelId": 3,
            "openDay": 3, "scheduleId": 5114001, "serverGlobalValueKey": "SGV_ABILITY_Mist_Level",
            "statisticsIdList": [27], "trialAvatarIdList": [32, 33, 15]}"#;

        let row: ActivityMistTrialLevelRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.id, 16);
        assert_eq!(row.schedule_id, 5_114_001);
        assert_eq!(row.dungeon_id, DungeonId(8303));
        assert_eq!(row.server_global_value_key, "SGV_ABILITY_Mist_Level");
        assert_eq!(row.open_day, 3);
        assert_eq!(row.trial_avatar_id_list, [32, 33, 15]);
        assert_eq!(row.statistics_id_list, [27]);
    }

    #[test]
    fn a_mist_trial_stat_reads_its_type_and_param_list() {
        let json = r#"{"id": 20, "param": ["2,7", "", ""], "scheduleId": 5054001,
            "statName": "MIST_TRIAL_STAT_TYPE_ELEMENT_REACTION_COUNT"}"#;
        let newer = r#"{"id": 33, "param": ["ExtraAttack", "", ""],
            "statName": "MIST_TRIAL_STAT_TYPE_HIT_MONSTER_BY_ATTACK_TAG"}"#;

        let row: ActivityMistTrialStatRow = serde_json::from_str(json).unwrap();
        let newer: ActivityMistTrialStatRow = serde_json::from_str(newer).unwrap();

        assert_eq!(row.key(), 20);
        assert_eq!(
            row.stat_name.known(),
            Some(MistTrialStatType::ElementReactionCount)
        );
        assert_eq!(row.param[0], "2,7");
        assert_eq!(newer.stat_name.known(), None);
    }

    #[test]
    fn a_mist_trial_avatar_reads_its_schedule_and_trial_avatar() {
        let json = r#"{"id": 62, "scheduleId": 5114001, "trialAvatarId": 6001}"#;

        let row: ActivityMistTrialAvatarRow = serde_json::from_str(json).unwrap();

        assert_eq!(
            (row.key(), row.schedule_id, row.trial_avatar_id),
            (62, 5_114_001, 6001)
        );
    }

    #[test]
    fn a_dungeon_bonus_lists_its_dungeons_and_a_blossom_bonus_none() {
        let dungeon = r#"{"bonusId": 1005, "bonusRatio": 2, "openLevel": 25,
            "sourceParam": "4200,4201,4202", "sourceType": "SOURCE_TYPE_DUNGEON", "tabId": 2}"#;
        let blossom = r#"{"bonusId": 1001, "bonusRatio": 2, "sourceParam": "1",
            "sourceType": "SOURCE_TYPE_BLOSSOM"}"#;

        let dungeon: OpActivityBonusRow = serde_json::from_str(dungeon).unwrap();
        let blossom: OpActivityBonusRow = serde_json::from_str(blossom).unwrap();

        assert_eq!(dungeon.key(), 1005);
        assert_eq!(
            dungeon.dungeons(),
            [DungeonId(4200), DungeonId(4201), DungeonId(4202)]
        );
        assert!(blossom.dungeons().is_empty());
    }

    #[test]
    fn a_reliquary_dungeon_bonus_lists_its_dungeons_and_no_blossom() {
        let json = r#"{"bonusId": 1019, "bonusRatio": 2, "openLevel": 20,
            "sourceParam": "5000,5001,5002", "sourceType": "SOURCE_TYPE_RELIQUARY_DUNGEON",
            "tabId": 3}"#;

        let row: OpActivityBonusRow = serde_json::from_str(json).unwrap();

        assert_eq!(
            row.dungeons(),
            [DungeonId(5000), DungeonId(5001), DungeonId(5002)]
        );
        assert!(row.blossom_refreshes().is_empty());
    }

    #[test]
    fn a_bonus_reads_its_ratio_and_open_level() {
        let json = r#"{"bonusId": 1005, "bonusRatio": 2, "openLevel": 25,
            "sourceParam": "4200", "sourceType": "SOURCE_TYPE_DUNGEON"}"#;

        let row: OpActivityBonusRow = serde_json::from_str(json).unwrap();

        assert_eq!((row.bonus_ratio, row.open_level), (2, 25));
    }

    #[test]
    fn a_blossom_bonus_lists_its_refresh_ids_and_a_dungeon_bonus_none() {
        let blossom = r#"{"bonusId": 1002, "bonusRatio": 2, "openLevel": 18,
            "sourceParam": "3;5", "sourceType": "SOURCE_TYPE_BLOSSOM"}"#;
        let dungeon = r#"{"bonusId": 1005, "sourceParam": "4200",
            "sourceType": "SOURCE_TYPE_DUNGEON"}"#;

        let blossom: OpActivityBonusRow = serde_json::from_str(blossom).unwrap();
        let dungeon: OpActivityBonusRow = serde_json::from_str(dungeon).unwrap();

        assert_eq!(blossom.blossom_refreshes(), [3, 5]);
        assert!(dungeon.blossom_refreshes().is_empty());
    }

    #[test]
    fn a_find_hilichurl_level_reads_its_day_and_group() {
        let json = r#"{"dayIndex": 2, "durationHint": "Unta mosi dada", "groupId": 133107170,
            "id": 5024002, "positionRadius": 45, "watcherID": 1502402}"#;
        let activity = r#"{"HiliWeiIdList": [5024001, 5024002], "activityId": 5024,
            "assignmentIdList": [5024001, 5024002], "endQuestId": 70025, "id": 1}"#;

        let row: FindHilichurlLevelRow = serde_json::from_str(json).unwrap();
        let activity: FindHilichurlRow = serde_json::from_str(activity).unwrap();

        assert_eq!((row.id, row.day_index), (5024002, 2));
        assert_eq!(row.group_id, GroupId(133107170));
        assert_eq!(
            (activity.key(), activity.level_ids),
            (5024, vec![5024001, 5024002])
        );
        assert_eq!(activity.assignment_id_list, [5024001, 5024002]);
        assert_eq!(activity.end_quest_id, 70025);
    }

    #[test]
    fn a_find_hilichurl_assignment_reads_its_day_order_and_quest() {
        let json = r#"{"assignmentType": "ASSIGNMENT_TYPE_FIGHT", "dayIndex": 2,
            "hintSubQuestId": 7001301, "id": 5024008, "index": 4, "keyWord": "",
            "questID": 70013}"#;

        let row: FindHilichurlAssignmentRow = serde_json::from_str(json).unwrap();

        assert_eq!((row.id, row.day_index, row.index), (5024008, 2, 4));
        assert_eq!(row.quest_id, 70013);
    }

    #[test]
    fn an_aster_mid_difficulty_reads_its_drop_reward_and_resin() {
        let json = r#"{"dropId": 210010000, "id": 1, "monsterLevel": 14, "recommendLevel": 15,
            "resin": 20, "rewardId": 9101, "worldLevelVec": [1]}"#;

        let row: AsterMidDifficultyRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.id, 1);
        assert_eq!(row.drop_id, DropId(210_010_000));
        assert_eq!((row.reward_id, row.resin), (RewardId(9101), 20));
    }

    #[test]
    fn an_irodori_flower_theme_is_keyed_by_its_theme_id() {
        let json = r#"[{"flowerId": [373841, 373842, 373843], "gadgetId": 70290313,
            "questId": 72687, "themeId": 1, "timeLimit": 60, "unlockDay": 5,
            "watcherId": 12012301}]"#;

        let rows: Vec<IrodoriFlowerThemeRow> = serde_json::from_str(json).unwrap();
        let themes = Table::from_rows(IRODORI_FLOWER_THEME_EXCEL, rows).unwrap();

        assert!(themes.get(1).is_some());
        assert!(themes.get(72687).is_none());

        let theme = themes.get(1).unwrap();
        assert_eq!(
            (theme.gadget_id, theme.unlock_day, theme.group_id()),
            (70290313, 5, 1)
        );
    }

    #[test]
    fn the_irodori_flower_group_and_master_level_rows_read_their_shapes() {
        let group = r#"{"groupId": 2, "flowerList": [{"slotIdentifier": "FrontScene",
            "configId": 10002}, {"slotIdentifier": "VitalFlower1", "configId": 10021}]}"#;
        let stripped = r#"{"groupId": 1}"#;
        let master = r#"{"galleryId": 17002, "groupId": 133209085, "id": 2, "pointId": 85006,
            "sceneId": 3, "trialAvatarList": [10000, 10001]}"#;

        let group: IrodoriFlowerGroupRow = serde_json::from_str(group).unwrap();
        let stripped: IrodoriFlowerGroupRow = serde_json::from_str(stripped).unwrap();
        let master: IrodoriMasterLevelRow = serde_json::from_str(master).unwrap();

        assert_eq!(group.flower_list[1].slot_identifier, "VitalFlower1");
        assert_eq!(group.flower_list[1].config_id, 10021);
        assert!(stripped.flower_list.is_empty());

        assert_eq!(master.id, 2);
        assert_eq!(
            (master.scene_id, master.group_id),
            (SceneId(3), GroupId(133_209_085))
        );
        assert_eq!(
            (master.point_id, master.gallery_id),
            (PointId(85006), 17002)
        );
        assert_eq!(master.trial_avatar_list, [10000, 10001]);
    }

    #[test]
    fn the_3_4_codes_match_their_names() {
        let codes = [
            (NewActivityType::SeaLamp, 1),
            (NewActivityType::GeneralBanner, 2100),
            (NewActivityType::TeamChain, 3403),
        ];
        for (kind, code) in codes {
            assert_eq!(NewActivityType::from_code(code), Some(kind));
        }

        let conds = [
            (NewActivityCondType::QuestFinish, 4),
            (NewActivityCondType::PlayerLevelGreatEqual, 14),
            (NewActivityCondType::QuestGlobalVarEqual, 32),
        ];
        for (kind, code) in conds {
            assert_eq!(kind.code(), code);
        }
    }
}
