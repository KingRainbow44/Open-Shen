//! Test-only activity tables over made-up rows, and a `Harness` with one restored level 30 player.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use open_shen_ecs::prelude::*;
use open_shen_ecs::world::WorldInit;
use open_shen_player_core::avatar::{self, AddNotify, AvatarCore};
use open_shen_player_core::basic::props::PlayerProp;
use open_shen_player_core::basic::set_prop;
use open_shen_player_core::event::{PlayerEventKind, emit_player};
use open_shen_player_core::intent::SendMail;
use open_shen_player_core::item;
use open_shen_player_quest::intent::{
    RefreshGroupSuite, RegisterDynamicGroup, SetSceneTag, UnregisterDynamicGroup,
};
use open_shen_player_watcher::{
    self as player_watcher, WatcherConfig, WatcherId, WatcherKind, report,
};
use open_shen_proto::Packet;
use open_shen_proto::game::ActionReasonType;
use open_shen_resources::{
    AbilityGroup, AbilityGroupTable, ActivityAbilityGroupRow, ActivityCondExec,
    ActivityCondGroupRow, ActivityCondItem, ActivityCondRow, ActivityDayExec,
    ActivityMistTrialAvatarRow, ActivityMistTrialLevelRow, ActivityPushTipsRow, ActivitySaleRow,
    ActivityScheduleRow, ActivityTables, ActivityWatcherRow, ArenaChallengeRow, AvatarRow,
    AvatarSkillDepotRow, AvatarSkillRow, AvatarTables, BlossomRefreshCond, BlossomRefreshCondType,
    BlossomRefreshRow, BonusTreasureSolutionRow, BounceConjuringChapterRow,
    BounceConjuringPreviewRow, BounceConjuringTables, ChallengeDifficulty, CharAmusementLevelRow,
    CharAmusementOverallRow, CharAmusementStageRow, CharAmusementTables, ChessLevelRow,
    ChessMapRow, ChessPreviewRow, ChessScheduleRow, ChessTables, CoinCollectLevelRow,
    ConstValueRow, ConstValues, CrystalLinkBuffRow, CrystalLinkDifficultyRow, CrystalLinkLevelRow,
    CrystalLinkTables, DeliveryDayRow, DeliveryQuest, DeliveryRow, DeliveryTables,
    DeliveryWatcherRow, DropTables, DungeonRow, DungeonTables, EffigyChallengeRow,
    EffigyConditionRow, EffigyConditionType, EffigyDifficultyRow, EffigyTables,
    EffigyV2DifficultyRow, EffigyV2LevelRow, ExhibitionKeyType, ExhibitionLuaStorageRow,
    ExhibitionSeriesRow, ExhibitionSeriesType, ExhibitionTables, ExpeditionBonusRow,
    ExpeditionChallengeRow, ExpeditionDifficultyRow, ExpeditionMarkRow, ExpeditionPathRow,
    ExplorationTables, FindHilichurlAssignmentRow, FindHilichurlLevelRow, FindHilichurlRow,
    FleurFairChapterRow, FleurFairDungeonRow, FleurFairMiniGameRow, FleurFairPreviewRow,
    FungusBaseRow, FungusCampRow, FungusCultivateRow, FungusPlotDungeonRow, FungusRow,
    FungusTables, FungusTrainingDungeonRow, FungusTrainingType, FurnitureRow, GachaActivityTables,
    GachaBaseRow, GachaRobotKind, GachaRobotRow, GachaRobotTrait, GachaStageRow, GachaTargetRow,
    GachaTargetType, GalleryRow, GearGadgetRow, GearJigsawRow, GearLevelRow, GearTables,
    GravenInnocenceCampLevelRow, GravenInnocenceCampStageRow, GravenInnocenceCarveStageRow,
    GravenInnocencePhotoObjectRow, GravenInnocencePhotoStageRow, GravenInnocenceRaceLevelRow,
    GravenInnocenceRow, GroupLinksBundleRow, H5ActivityTables, HideAndSeekBasicRow,
    HideAndSeekCamp, HideAndSeekSkillRow, HideAndSeekSlot, HideAndSeekTables, InstableSprayBuffRow,
    InstableSprayDifficultyRow, InstableSprayLevelRow, InstableSprayStageRow, IrodoriChessCardRow,
    IrodoriChessLevelRow, IrodoriChessMapRow, IrodoriChessTables, IrodoriFlowerGroupRow,
    IrodoriFlowerSlot, IrodoriFlowerThemeRow, IrodoriMasterLevelRow, IrodoriPoetryEntityType,
    IrodoriPoetryLineRow, IrodoriPoetryRow, IrodoriPoetryScanConfig, IrodoriPoetryTables,
    ItemTables, ItemUse, ItemUseOp, LeyLineConstRow, LeyLineDifficultyRow, LeyLineDungeonRow,
    LeyLineLevelRow, LeyLineReliquaryRow, LeyLineScheduleRow, LeyLineTables, LocalTime, LogicType,
    LuminanceOverallRow, LuminanceStageRow, MaterialRow, MechanicusDifficultyRow, MultiTable,
    MusicGameBasicRow, MusicInfoRow, NewActivityActionType, NewActivityCondType, NewActivityRow,
    NewActivitySaleType, NewActivityType, OpActivityRow, OpActivityTables, PlayerExhibitionRow,
    QualityType, QuestTables, RankedMatchTables, ResourcePack, RewardRow, SalvageChallengeRow,
    SalvagePlayType, SalvageStageRow, SalvageTables, ScoreLimitRow, ScoreRewardRow, SignInCond,
    SignInCondRow, SignInCondType, SignInDayRow, SignInScheduleRow, SlabBuffCostRow,
    SlabBuffEnergyRow, SlabBuffRow, SlabCampRow, SlabChapterRow, SlabConditionRow,
    SlabConditionType, SlabLoopDifficultyRow, SlabLoopDungeonRow, SlabLoopPreviewRow,
    SlabLoopRewardRow, SlabOneoffDungeonRow, SlabPreviewRow, SlabTables, SpecialFurnitureType,
    SummerTimeFloatSignalRow, SummerTimePreviewRow, SummerTimeRaceRow, Table,
    TreasureHuntV4RegionRow, TreasureMapBonusRegionRow, TreasureMapRegionRow, TreasureMapRow,
    TreasureMapTables, TreasureSeelieRegionRow, TrialAvatarActivityDataRow, TrialAvatarActivityRow,
    TrialAvatarActivityTables, TrialAvatarRow, TriggerConfig, TypeName, VintageBargainRow,
    VintageCampRow, VintageDealRow, VintageDecoRow, VintageHuntingRow, VintagePresentRow,
    VintageTraderDemand, WatcherTables, WatcherTriggerType, WeaponRow, WeaponTables,
    WinterCampBattleRow, WinterCampDropGroup, WinterCampExploreRow, WinterCampRaceRow,
    WinterCampSnowmanRow, WinterCampTables,
};
use open_shen_types::{
    AvatarId, ClientSeq, ConfigId, DungeonId, ElementType, GadgetId, GroupId, ItemCount, ItemId,
    ItemType, MainQuestId, MonsterId, PointId, QuestId, Retcode, RewardId, SceneId, SkillDepotId,
    SkillId, Uid, UnixMillis, Vec3,
};

use crate::ability_group::ChangeActivityAbilityGroups;
use crate::assist::FetchFriendBriefs;
use crate::bartender::LockRoomScene;
use crate::calendar::{RawActivityEntry, apply_calendar};
use crate::event::{
    ActivityCondChanged, ActivityPlaySettled, ActivitySettled, ActivityStarted,
    ActivityTriggerFailed, ActivityTriggerUpdated, ExhibitionAccumulated,
    IrodoriFlowerThemeFinished, IrodoriPoetryFilled, IrodoriPoetryMinReached,
};
use crate::expedition_path::SendExpeditionAssist;
use crate::graven_innocence::RefreshPhotoGroups;
use crate::group_bundle::{
    ActivateGroupBundle, GroupBundleReads, RegisterGroupBundle, ShowGroupBundleMark,
    UnregisterActivityBundles, UnregisterGroupBundle,
};
use crate::ids::ActivityId;
use crate::index::ActivityIndex;
use crate::lifecycle::{on_group_bundle_finished, on_region_search_finished};
use crate::mp_play::{ScenePlayReads, ToggleMpPlay, ToggleScenePlay};
use crate::record::{Activities, ActivityRecord};
use crate::region_search::{CloseRegionSearch, OpenRegionSearch, RegionSearchFinishReads};
use crate::rogue_diary_run::{ChangeRogueDiaryBuffs, RaiseRogueDiaryEvent};
use crate::vintage_market::SendVintageDividend;
use crate::watcher::{take_watcher_reward, watcher_info};
use crate::winter_camp::WinterCampReads;

pub(crate) const UID: Uid = Uid(10001);
/// 2026-11-18 12:00 UTC.
pub(crate) const NOW: UnixMillis = UnixMillis(1_795_003_200_000);
/// The 04:00 reset that day.
pub(crate) const BEGIN: UnixMillis = UnixMillis(1_794_974_400_000);
pub(crate) const DAY_MS: u64 = 86_400_000;
pub(crate) const ROGUE_DIARY_TEAM_GROUP: &str = "ActivityAbility_RogueV2_Blue_NormalAttackDamageUp";
pub(crate) const ROGUE_DIARY_AVATAR_GROUP: &str = "ActivityAbility_RogueV2_FallingWindZone";

/// A `GENERAL_BANNER`: three watchers, three conds, a dungeon, two score rows.
pub(crate) const BANNER: u32 = 5072;
/// A `DIG` with one watcher of its own.
pub(crate) const OTHER: u32 = 5073;
/// `BANNER`'s ability group rows naming both an avatar and a group, by index.
pub(crate) const BANNER_AVATAR: AvatarId = AvatarId(10_000_031);
pub(crate) const BANNER_AVATAR_GROUP: &str = "ActivityAbility_Test_Avatar";
pub(crate) const BANNER_SECOND_AVATAR: AvatarId = AvatarId(10_000_006);
pub(crate) const BANNER_SECOND_GROUP: &str = "ActivityAbility_Test_Second";
/// Real 5177 is a `NEW_ACTIVITY_FURNITURE_BROADCAST` holding only 1517701, which lacks `progress`.
pub(crate) const ZERO_BANNER: u32 = 5177;
/// The `SUMMER_TIME_2_8` whose exhibition series `exhibition.rs` recovers.
pub(crate) const SUMMER: u32 = 2014;
/// A `MISTTRIAL` with nothing else; schedule 1's level row is `MIST_TRIAL_LEVEL`.
pub(crate) const MIST_TRIAL: u32 = 5022;
/// Schedule 1's mist trial dungeon.
pub(crate) const MIST_TRIAL_DUNGEON: DungeonId = DungeonId(7100);
/// Day 1; lends `MIST_TRIAL_PICKS`, `MIST_TRIAL_OTHER_SCHEDULE` and `MIST_TRIAL_NO_TRIAL`.
pub(crate) const MIST_TRIAL_LEVEL: u32 = 16;
/// Day 3, schedule 1, on dungeon 7102.
pub(crate) const MIST_TRIAL_LATE_LEVEL: u32 = 17;
/// Its only server key rows are `MIST_TRIAL_TWIN_SHORTEST`.
pub(crate) const MIST_TRIAL_LATE_DUNGEON: DungeonId = DungeonId(7102);
/// Schedule 1's mist trial avatar rows, standing for `MIST_TRIAL_AVATARS` by `MIST_TRIAL_TRIALS`.
pub(crate) const MIST_TRIAL_PICKS: [u32; 2] = [1, 2];
pub(crate) const MIST_TRIAL_TRIALS: [u32; 2] = [1001, 1002];
pub(crate) const MIST_TRIAL_AVATARS: [AvatarId; 2] = [AvatarId(10_000_002), AvatarId(10_000_003)];
/// A schedule 2 row.
pub(crate) const MIST_TRIAL_OTHER_SCHEDULE: u32 = 3;
/// Its trial avatar row is missing.
pub(crate) const MIST_TRIAL_NO_TRIAL: u32 = 4;
/// `MIST_TRIAL`'s refreshed series of server keys, each on `MIST_TRIAL_DUNGEON` unless named.
pub(crate) const MIST_TRIAL_SERIES: u32 = 10701;
pub(crate) const MIST_TRIAL_SHORTEST: u32 = 10_701_001;
pub(crate) const MIST_TRIAL_BLOW: u32 = 10_701_002;
pub(crate) const MIST_TRIAL_DAMAGE: u32 = 10_701_003;
/// Sums reactions 2 and 7.
pub(crate) const MIST_TRIAL_REACTIONS: u32 = 10_701_004;
pub(crate) const MIST_TRIAL_BURSTS: u32 = 10_701_020;
pub(crate) const MIST_TRIAL_SUCCESS: u32 = 10_701_029;
/// Two shortest time ids on dungeon 7102.
pub(crate) const MIST_TRIAL_TWIN_SHORTEST: [u32; 2] = [10_701_005, 10_701_009];
pub(crate) const WATCHER: u32 = 15_072_001;
/// Auto-grant; moves only on `AUTO_PARAM`.
pub(crate) const AUTO_WATCHER: u32 = 15_072_002;
pub(crate) const DISUSED_WATCHER: u32 = 15_072_003;
/// Pays one `MARKET_QUEST_ITEM` and three `GEM`.
pub(crate) const MIXED_WATCHER: u32 = 15_072_004;
pub(crate) const OTHER_WATCHER: u32 = 15_073_001;
/// Listed by `BANNER` with no watcher row.
pub(crate) const ROWLESS_WATCHER: u32 = 15_072_005;
pub(crate) const ZERO_WATCHER: u32 = 1_517_701;
/// Test-only auto-grant twin of 1517701.
pub(crate) const ZERO_AUTO_WATCHER: u32 = 1_517_702;
/// The `PLAYER_LEVEL` both `ZERO_BANNER` watchers name.
pub(crate) const ZERO_WATCHER_LEVEL: u32 = 5;
pub(crate) const AUTO_PARAM: u32 = 7;
/// `SUMMER`'s accumulable exhibition watcher on `SUMMER_VALUE`, to 3.
pub(crate) const SUMMER_ACCUMULATE: u32 = 12_014_002;
/// `SUMMER`'s replaceable exhibition watcher: `SUMMER_RUN` reaching 10, twice.
pub(crate) const SUMMER_SETTLE: u32 = 12_014_003;
/// `SUMMER`'s accumulable exhibition watcher on the permanent `NURSERY_LEVEL`, to 5.
pub(crate) const SUMMER_NURSERY: u32 = 12_014_004;
pub(crate) const SUMMER_VALUE: u32 = 11_401_101;
pub(crate) const SUMMER_RUN: u32 = 11_401_102;
pub(crate) const NURSERY_LEVEL: u32 = 11_601_101;
pub(crate) const NURSERY_LEVEL_KEY: &str = "Permanent_SumeruNurseryPlay_LevelCount";
pub(crate) const NURSERY_FARM: u32 = 11_601_102;
pub(crate) const NURSERY_FARM_KEY: &str = "Permanent_SumeruNurseryPlay_FarmCount";
/// A permanent id whose number names no series; its row puts it in 11601.
pub(crate) const NURSERY_ODD: u32 = 10_201_041;
pub(crate) const NURSERY_SERIES: u32 = 11601;
/// A permanent series no exhibition row names.
pub(crate) const EMPTY_SERIES: u32 = 11602;
/// `SUMMER`'s `refreshEachTime` series, holding `SUMMER_VALUE`, `SUMMER_RUN` and this.
pub(crate) const SUMMER_GUIDE: u32 = 11_401_108;
/// `SUMMER`'s series without `refreshEachTime`.
pub(crate) const SUMMER_BOAT_GUIDE: u32 = 11_405_108;
/// Names `NURSERY_SHARED` and `SUMMER_SHARED`; tag 3 groups write it.
pub(crate) const SHARED_KEY: &str = "is_hunter";
pub(crate) const NURSERY_SHARED: u32 = 11_601_136;
pub(crate) const SUMMER_SHARED: u32 = 11_401_136;
/// A Lua key with a storage row and no exhibition.
pub(crate) const IDLESS_KEY: &str = "Activity_BD_SoilCount7013";
/// The `DUNGEON` series' Lua-keyed id.
pub(crate) const DUNGEON_BLITZ: u32 = 10_401_003;
pub(crate) const DUNGEON_BLITZ_KEY: &str = "SLC_Activity_BlitzRush_WeakTrigger";
/// The one group that may write `NURSERY_LEVEL_KEY`.
pub(crate) const NURSERY_GROUP: GroupId = GroupId(133_301_110);
/// Day 1 onward.
pub(crate) const COND_DAY_ONE: u32 = 5_072_001;
/// `WATCHER` finished.
pub(crate) const COND_WATCHER: u32 = 5_072_002;
/// Before day 3.
pub(crate) const COND_EARLY: u32 = 5_072_003;
/// Day 1 onward; outside `SUMMER`'s cond group, only blossom refresh 17 pairs it with `SUMMER`.
pub(crate) const COND_ISLAND: u32 = 2_014_041;
/// `OTHER`'s: quest global var `VAR_KEY` equals 2; meeting loads `VAR_GROUP` and adds `VAR_TAG`.
pub(crate) const COND_VAR: u32 = 5_073_001;
pub(crate) const VAR_KEY: u32 = 9;
pub(crate) const VAR_GROUP: GroupId = GroupId(133_209_077);
/// Scene 3's tag 119.
pub(crate) const VAR_TAG: u32 = 119;
/// `COND_VAR` activates it on meeting and deactivates it on expiring: weapon 13419 at 1.5.
pub(crate) const VAR_SALE: u32 = 8;
/// Weapon 13419 at 2.0.
pub(crate) const DOUBLE_SALE: u32 = 9;
/// Weapon 11422 at 0.5, below official's floor of 1.
pub(crate) const HALF_SALE: u32 = 11;
pub(crate) const SALE_WEAPON: ItemId = ItemId(13_419);
pub(crate) const HALF_SALE_WEAPON: ItemId = ItemId(11_422);
/// `COND_VAR` sends it on meeting.
pub(crate) const VAR_MAIL: u32 = 84;
pub(crate) const DUNGEON: DungeonId = DungeonId(4_501);
pub(crate) const SCORE_100: u32 = 5_072_101;
pub(crate) const SCORE_200: u32 = 5_072_102;
/// `BANNER`'s score limit row, 300.
pub(crate) const SCORE_LIMIT_300: u32 = 5_072_001;
pub(crate) const PUSH_TIP: u32 = 5_072_001;
pub(crate) const OTHER_PUSH_TIP: u32 = 5_073_001;
/// An `EXPEDITION` with three daily challenges, one per `CHALLENGE_GROUPS` entry.
pub(crate) const EXPEDITION: u32 = 5017;
/// Days 1 to 3; day 2's reward holds `NOT_MATERIAL`, so no grant check passes it.
pub(crate) const CHALLENGE_GROUPS: [GroupId; 3] = [
    GroupId(133_209_058),
    GroupId(133_209_052),
    GroupId(133_209_057),
];

/// Days the expedition's content stays open, as the 7.2 client's const has it.
pub(crate) const EXPEDITION_DAYS: u64 = 7;
/// Difficulty 1's two paths, `PYRO` their super element; one is drawn a day, never twice.
pub(crate) const EASY_PATHS: [u32; 2] = [1, 2];
/// Difficulty 2's three paths, `ELECTRO` their super element; two are drawn a day.
pub(crate) const HARD_PATHS: [u32; 3] = [11, 12, 13];
/// The three map marks, one per path drawn a day.
pub(crate) const EXPEDITION_MARKS: [u32; 3] = [1, 2, 3];
/// Starts a day, as `CONST_VALUE_ACTIVITY_EXPEDITION_DAILY_COUNT_LIMIT` has it here.
pub(crate) const EXPEDITION_DAILY_STARTS: u32 = 2;
/// `EXPEDITION`'s `ACTIVITY_EXPEDITION_FINISH` watcher, far from its target.
pub(crate) const EXPEDITION_FINISH_WATCHER: u32 = 7_501_701;
/// Paths' level rewards: `FIVE_GEMS`, `WATCHER_REWARD` (10), `LOOP_FIRST_PASS_REWARD` (10).
pub(crate) const PATH_LEVEL_REWARDS: [RewardId; 3] =
    [FIVE_GEMS, WATCHER_REWARD, LOOP_FIRST_PASS_REWARD];
/// Pyro and electro avatars, alternating, each with its own energy skill.
pub(crate) const EXPEDITION_AVATARS: [AvatarId; 6] = [
    AvatarId(10_000_001),
    AvatarId(10_000_002),
    AvatarId(10_000_003),
    AvatarId(10_000_004),
    AvatarId(10_000_005),
    AvatarId(10_000_006),
];
const PYRO_DEPOT: SkillDepotId = SkillDepotId(101);
const ELECTRO_DEPOT: SkillDepotId = SkillDepotId(104);
const AVATAR_WEAPON: ItemId = ItemId(11_301);

/// Balloon gallery 1001's revive point, as official's row.
pub(crate) const FLEUR_FAIR_REVIVE: (GroupId, ConfigId) = (GroupId(133_003_795), ConfigId(795_002));
/// A `SEA_LAMP_2_4`, official's Lantern Rite.
pub(crate) const LANTERN: u32 = 2010;
/// 7.2's blessing activity.
pub(crate) const BLESSING: u32 = 5016;
/// The Lantern Rite's salvage stage 1 land bundles, then stage 2's only one.
pub(crate) const SALVAGE_LAND: [u32; 3] = [20_104_101, 20_104_102, 20_104_104];
/// Stage 1's only sea bundle; stages 2 and 3 have none.
pub(crate) const SALVAGE_SEA: u32 = 20_104_201;
/// Stage 1's carriage, stage 2's escort and stage 3's boss challenge bundles.
pub(crate) const SALVAGE_CHALLENGES: [u32; 3] = [20_104_301, 20_104_401, 20_104_501];
/// Stage 1 on quest global var `VAR_KEY` at 1, stage 2 from day 3 after stage 1, 3 from day 1.
const SALVAGE_UNLOCK_CONDS: [u32; 3] = [2_010_402, 2_010_403, 2_010_404];
/// 7.2's hide and seek activity; its defaults are hunter 11, 3, 5 and prey 7, 9, 10.
pub(crate) const HIDE_AND_SEEK: u32 = 5111;
/// 7.2's coin collect: level 1 offers skills 3 and 1, level 2 none.
pub(crate) const COIN_COLLECT: u32 = 5112;
pub(crate) const FLEUR_FAIR: u32 = 2003;
/// Section 1's `FLEUR_FAIR_DUNGEON_FINISH_IN_LIMIT_TIME`, listed by no activity row.
pub(crate) const FLEUR_SECTION_WATCHER: u32 = 1_200_351;
/// Section 2's, on the same kind.
pub(crate) const FLEUR_LATE_SECTION_WATCHER: u32 = 1_200_355;
/// The 7.2 `successRewardId`, 200 of token 119; a section caps them at 300 times its number.
pub(crate) const FLEUR_FAIR_TOKENS: RewardId = RewardId(3_011_401);
pub(crate) const GRAVEN: u32 = 2015;
/// Camp levels 1, 2 (stage 1) and 3 (stage 2), each bundle on its own group.
pub(crate) const GRAVEN_CAMP_BUNDLES: [u32; 3] = [20_150_101, 20_150_102, 20_150_103];
pub(crate) const GRAVEN_CAMP_GROUPS: [GroupId; 3] = [
    GroupId(133_304_101),
    GroupId(133_304_102),
    GroupId(133_304_103),
];
pub(crate) const GRAVEN_RACE_BUNDLE: u32 = 20_150_121;
/// `GRAVEN_INNOCENCE_CAMP_FINISH_LEVEL` watchers of camp levels 1 and 2, to 1.
pub(crate) const GRAVEN_CAMP_WATCHERS: [u32; 2] = [12_015_101, 12_015_102];
/// `GRAVEN_INNOCENCE_PHOTO_COMPLETE_NUM` over objects 22 and 23, to 2.
pub(crate) const GRAVEN_PHOTO_WATCHER: u32 = 12_015_401;
/// Photo stage 1's bundles: object 22 in the first, 23 and 24 in the second.
pub(crate) const GRAVEN_PHOTO_BUNDLES: [u32; 2] = [20_150_128, 20_150_139];
pub(crate) const FLEUR_FAIR_DUNGEON: DungeonId = DungeonId(5310);
/// Section 3's, a made-up `DUNGEON_FLEUR_FAIR` dungeon.
pub(crate) const FLEUR_FAIR_LATE_DUNGEON: DungeonId = DungeonId(5320);
/// A `VINTAGE`: presents 1 and 2 in stage 1 from day 1, present 3 in stage 2 from day 3.
pub(crate) const VINTAGE: u32 = 2016;
/// One group per present; present 2's reward holds `NOT_MATERIAL`, so no grant check passes it.
pub(crate) const PRESENT_GROUPS: [GroupId; 3] = [
    GroupId(133_002_168),
    GroupId(133_002_167),
    GroupId(133_004_075),
];
/// The vintage's: stage 2 all taken.
pub(crate) const COND_SEEK: u32 = 2_016_001;
/// The vintage's camps 1 to 3: 1 and 2 in stage 1 from day 1, 3 alone in stage 2 from day 3.
pub(crate) const VINTAGE_CAMP_BUNDLES: [u32; 3] = [20_160_107, 20_160_108, 20_160_112];
/// Names no camp.
pub(crate) const NO_CAMP_BUNDLE: u32 = 20_160_101;
/// The vintage's: camp 1's bundle finished.
pub(crate) const COND_CAMP_BUNDLE: u32 = 2_016_002;
/// The vintage's finish camp watcher on camp 2, two steps long.
pub(crate) const VINTAGE_CAMP_WATCHER: u32 = 12_016_019;
/// The vintage's collect decoration watcher: three booth pieces.
pub(crate) const VINTAGE_DECO_WATCHER: u32 = 12_016_016;
/// The vintage's decoration watcher: a booth of five nodes or more.
pub(crate) const VINTAGE_DECORATION_WATCHER: u32 = 12_016_015;
/// The vintage's hunting stages: the first from day 1, the late one from day 4.
pub(crate) const HUNTING_STAGE: u32 = 1;
pub(crate) const HUNTING_LATE_STAGE: u32 = 2;
pub(crate) const HUNTING_GALLERY: u32 = 27_001;
/// The first hunting stage's group, whose script holds `HUNTING_POINT`.
pub(crate) const HUNTING_GROUP: GroupId = GroupId(133_002_075);
pub(crate) const HUNTING_POINT: PointId = PointId(75_028);
/// The first and boss hunting stages' bundles, as the 7.2 rows list them.
pub(crate) const HUNTING_BUNDLES: [u32; 2] = [20_160_101, 20_160_106];
/// The first hunting stage's quest trigger.
pub(crate) const HUNTING_TRIGGER: u32 = 101;
/// The boss hunting stage, from day 5.
pub(crate) const HUNTING_BOSS_STAGE: u32 = 3;
/// The first stage's score watcher, 500 points; its row lists one more watcher, unknown.
pub(crate) const HUNTING_SCORE_WATCHER: u32 = 12_016_006;
/// The boss stage's watchers: a won boss, and three weak times over every boss run.
pub(crate) const HUNTING_BOSS_WATCHER: u32 = 12_016_012;
pub(crate) const HUNTING_WEAK_WATCHER: u32 = 12_016_013;
/// Schedule 1's booth gadget group.
pub(crate) const BOOTH_GROUP: GroupId = GroupId(133_002_149);
/// Schedule 1's booth furniture.
pub(crate) const BOOTH_FURNITURE: [ItemId; 2] = [ItemId(374_702), ItemId(374_703)];
/// The vintage market's bargain, paid by `MARKET_QUEST`; a loss pays `MARKET_FAIL_COIN`.
pub(crate) const MARKET_BARGAIN: u32 = 7;
pub(crate) const MARKET_QUEST: MainQuestId = MainQuestId(70_518);
pub(crate) const MARKET_QUEST_ITEM: ItemId = ItemId(120_049);
pub(crate) const MARKET_FAIL_COIN: u32 = 3_000;
/// The vintage's: coin A at least 5000.
pub(crate) const COND_COIN_A: u32 = 2_016_024;
/// The vintage's coin A watcher, at 5000.
pub(crate) const VINTAGE_COIN_WATCHER: u32 = 12_016_033;
/// A `DIG` whose `condGroupId` names `DIG_COND_GROUP`, as 7.2's 5049 does.
pub(crate) const GROUPED_DIG: u32 = 5049;
pub(crate) const DIG_COND_GROUP: u32 = 504_901;
pub(crate) const DIG_BUNDLE: u32 = 50_490_401;
/// In `DIG_COND_GROUP` only: `DIG_BUNDLE` finished.
pub(crate) const COND_DIG_BUNDLE: u32 = 50_490_402;
/// A `LUMINANCE_STONE_CHALLENGE` with stages 1 to 3, one bundle each.
pub(crate) const LUMINANCE: u32 = 5079;
pub(crate) const STAGE_BUNDLES: [u32; 3] = [50_790_101, 50_790_102, 50_790_103];
/// The luminance's: current stage 2, stage 2 or later, final gallery complete.
pub(crate) const COND_STAGE_TWO: u32 = 5_079_001;
pub(crate) const COND_STAGE_TWO_UP: u32 = 5_079_002;
pub(crate) const COND_FINAL_GALLERY: u32 = 5_079_003;
/// The luminance's overall row's `finalGalleryId`.
pub(crate) const LUMINANCE_FINAL_GALLERY: u32 = 19_001;

pub(crate) const EFFIGY: u32 = 5014;
pub(crate) const EFFIGY_V2: u32 = 5107;
pub(crate) const SLAB: u32 = 2004;
pub(crate) const PRIMER: u32 = 1;
/// The slab's `LOOP_INDEX` only.
pub(crate) const NORMAL: u32 = 2;
pub(crate) const HARD: u32 = 3;
/// `CHALLENGE`'s difficulties' `finishChallengeIndex` and the slab's `finishChallengeId`.
pub(crate) const FINISH_INDEX: u32 = 1;
/// `EFFIGY`'s `EFFIGY_CHALLENGE_SCORE` watcher, far from its target.
pub(crate) const EFFIGY_SCORE_WATCHER: u32 = 7_520_901;
/// The slab's loop total score watcher on its own schedule, 1, far from its target.
pub(crate) const SLAB_LOOP_SCORE_WATCHER: u32 = 7_550_501;
/// The slab's loop total score watcher on schedule 2.
pub(crate) const SLAB_OTHER_LOOP_SCORE_WATCHER: u32 = 7_550_502;
/// Day 1, in `EFFIGY_DUNGEON`; picks `TIME_300`, `TIME_240`, `MONSTER_A` and `MONSTER_B`.
pub(crate) const CHALLENGE: u32 = 1;
/// Day 3.
pub(crate) const LATE_CHALLENGE: u32 = 2;
pub(crate) const EFFIGY_DUNGEON: DungeonId = DungeonId(4030);
/// Exclusive with `TIME_240`.
pub(crate) const TIME_300: u32 = 21;
pub(crate) const TIME_240: u32 = 22;
/// `AFFIX_A` on `POOL_A` and `POOL_B`.
pub(crate) const MONSTER_A: u32 = 58;
/// `AFFIX_B` on `POOL_A`.
pub(crate) const MONSTER_B: u32 = 59;
/// `LATE_CHALLENGE`'s only.
pub(crate) const OTHER_CHALLENGE_CONDITION: u32 = 60;
/// A `LEVEL_CONFIG` pick scoring -100, as 7.2's id 7; no challenge lists it.
pub(crate) const LEVEL_EASED: u32 = 7;
pub(crate) const POOL_A: u32 = 15_007;
pub(crate) const POOL_B: u32 = 15_008;
pub(crate) const AFFIX_A: u32 = 5014;
pub(crate) const AFFIX_B: u32 = 5016;
/// Day 1; skill `V2_SKILL`.
pub(crate) const V2_LEVEL: u32 = 1;
/// Day 3.
pub(crate) const V2_LATE_LEVEL: u32 = 2;
pub(crate) const V2_SKILL: u32 = 11;
pub(crate) const V2_NORMAL_DUNGEON: DungeonId = DungeonId(4052);
pub(crate) const V2_CHALLENGE_DUNGEON: DungeonId = DungeonId(4048);
/// `V2_LATE_LEVEL`'s normal and challenge dungeon.
pub(crate) const V2_LATE_DUNGEON: DungeonId = DungeonId(4053);
/// An effigy V2 dungeon no level lists.
pub(crate) const V2_UNLISTED_DUNGEON: DungeonId = DungeonId(4099);
/// A `DUNGEON_CHESS` dungeon: `CHESS`'s teach map `CHESS_TEACH_MAP`, open on day 1.
pub(crate) const CHESS_DUNGEON: DungeonId = DungeonId(20_021);
/// A `CHESS` on 7.2's id 5037: levels 1 to 3, schedule rows up to day `CHESS_LAST_DAY`.
pub(crate) const CHESS: u32 = 5037;
pub(crate) const CHESS_TEACH_MAP: u32 = 9999;
/// Day 1, after the teach map.
pub(crate) const CHESS_FIRST_MAP: u32 = 1;
pub(crate) const CHESS_FIRST_DUNGEON: DungeonId = DungeonId(7401);
/// Day 2, after `CHESS_FIRST_MAP`.
pub(crate) const CHESS_LATE_MAP: u32 = 2;
pub(crate) const CHESS_LATE_DUNGEON: DungeonId = DungeonId(7402);
/// A `DUNGEON_CHESS` dungeon no map names.
pub(crate) const CHESS_UNMAPPED_DUNGEON: DungeonId = DungeonId(7499);
pub(crate) const CHESS_MAX_LEVEL: u32 = 3;
/// Each level's `expToNext`, from level 1.
pub(crate) const CHESS_EXP_TO_NEXT: [u32; 3] = [500, 2000, 1000];
/// Days 1, 2 and `CHESS_LAST_DAY`'s `expUpLimit`.
pub(crate) const CHESS_DAY_EXP: [u32; 3] = [1200, 1000, 2000];
pub(crate) const CHESS_LAST_DAY: u32 = 14;
/// Both on difficulty level 3, as 7.2's 7003 and 7009.
pub(crate) const MECHANICUS_DUNGEON: DungeonId = DungeonId(7003);
pub(crate) const MECHANICUS_LATE_DUNGEON: DungeonId = DungeonId(7009);
/// On level 9999, the teach level.
pub(crate) const MECHANICUS_TEACH_DUNGEON: DungeonId = DungeonId(7000);
/// A `TRIGGER_CHESS_REACH_LEVEL` watcher of the chess: level 2, once.
pub(crate) const CHESS_LEVEL_WATCHER: u32 = 5_037_901;
/// The chess's close cond: met on `CHESS_CLOSE_DAY`, before its last schedule day.
pub(crate) const COND_CHESS_CLOSE: u32 = 50_370_104;
pub(crate) const CHESS_CLOSE_DAY: u32 = 3;
/// The chess preview row's `punishTime`.
pub(crate) const CHESS_PUNISH_S: u64 = 600;
pub(crate) const V2_REVISE_LEVEL: u32 = 38;
pub(crate) const V2_ROOM_GALLERY: u32 = 29_015;
/// `EFFIGY_V2`'s finish room watchers on `V2_ROOM_GALLERY`, from difficulty 0 and from `HARD`.
pub(crate) const V2_ROOM_WATCHER: u32 = 1_510_701;
pub(crate) const V2_HARD_ROOM_WATCHER: u32 = 1_510_705;
/// Day 1, primer in `LOOP_DUNGEON`; picks `SLAB_LIMIT`, `SLAB_CONFIG_A` and `SLAB_CONFIG_B`.
pub(crate) const LOOP_INDEX: u32 = 5;
/// Day 3.
pub(crate) const LATE_LOOP_INDEX: u32 = 6;
/// Each loop dungeon's `firstPassRewardId`: 10 `GEM`.
pub(crate) const LOOP_FIRST_PASS_REWARD: RewardId = RewardId(3_015_201);
/// A `useOnGain` material adding slab buff `SLAB_BUFF`.
pub(crate) const SLAB_BUFF_MATERIAL: ItemId = ItemId(200_241);
pub(crate) const SLAB_BUFF: u32 = 38;
pub(crate) const SLAB_BUFF_ABILITY: &str = "SlabPurpleBerserker";
pub(crate) const SLAB_PURPLE_BUFF: u32 = 39;
pub(crate) const SLAB_BLUE_BUFF: u32 = 43;
pub(crate) const SLAB_GREEN_BUFF: u32 = 50;
pub(crate) const SLAB_GREEN_BUFF_ABILITY: &str = "SlabGreen";
pub(crate) const SLAB_GREEN_BUFF_TWO: u32 = 51;
/// Grades 400 and 1000, each paying `FIVE_GEMS`.
pub(crate) const SLAB_SCORE_REWARD: u32 = 1;
pub(crate) const SLAB_HIGH_SCORE_REWARD: u32 = 2;
/// `CONST_VALUE_CHANNELLER_SLAB_MP_BUFF_ENERGY_LIMIT`; the single limit is 1000.
pub(crate) const SLAB_MP_ENERGY_LIMIT: u32 = 230;
/// A `useOnGain` material naming slab buff 1, which has no buff row.
pub(crate) const ROWLESS_BUFF_MATERIAL: ItemId = ItemId(200_201);
pub(crate) const LOOP_DUNGEON: DungeonId = DungeonId(7223);
pub(crate) const SLAB_LIMIT: u32 = 1;
/// Exclusive with `SLAB_CONFIG_B`.
pub(crate) const SLAB_CONFIG_A: u32 = 11;
pub(crate) const SLAB_CONFIG_B: u32 = 12;
/// A `CONFIG` pick scoring -100; no loop dungeon lists it.
pub(crate) const SLAB_EASED: u32 = 13;
pub(crate) const AMUSEMENT: u32 = 5099;
/// Day 1, its first level on gallery 28009 of scene 51008.
pub(crate) const AMUSEMENT_STAGE: u32 = 1;
/// Day 2.
pub(crate) const LATE_AMUSEMENT_STAGE: u32 = 2;
/// No `levelList`, as 7.2's random stages.
pub(crate) const RANDOM_AMUSEMENT_STAGE: u32 = 5;
/// Its first level's gallery is on a scene with no char amusement dungeon.
pub(crate) const STRAY_AMUSEMENT_STAGE: u32 = 6;
/// Its first level lends no trial avatar.
pub(crate) const NO_TRIAL_AMUSEMENT_STAGE: u32 = 7;
pub(crate) const AMUSEMENT_DUNGEON: DungeonId = DungeonId(5311);
/// `AMUSEMENT`'s finish stage watcher on `AMUSEMENT_STAGE`.
pub(crate) const AMUSEMENT_WATCHER: u32 = 1_509_901;
pub(crate) const CRYSTAL_LINK: u32 = 5067;
/// Day 1 of `CRYSTAL_LINK`'s schedule, lending `CRYSTAL_TRIALS`, conds 1 and 2, effects 4 and 5.
pub(crate) const CRYSTAL_LEVEL: u32 = 1;
/// Day 2.
pub(crate) const CRYSTAL_LATE_LEVEL: u32 = 2;
pub(crate) const CRYSTAL_DUNGEON: DungeonId = DungeonId(3040);
pub(crate) const CRYSTAL_DIFFICULTY: u32 = 2;
pub(crate) const CRYSTAL_DUNGEON_LEVEL: u32 = 69;
pub(crate) const CRYSTAL_TRIALS: [u32; 2] = MIST_TRIAL_TRIALS;
pub(crate) const CRYSTAL_FORMAL_AVATAR: AvatarId = AvatarId(10_000_021);
pub(crate) const FORMAL_GUID: u64 = 7;
pub(crate) const CRYSTAL_COND_GROUPS: [&str; 2] =
    ["CrystalLink_Trigger_A", "CrystalLink_Trigger_B"];
pub(crate) const CRYSTAL_EFFECT_GROUP: &str = "CrystalLink_Action_A";
/// `CRYSTAL_LEVEL` at 500.
pub(crate) const CRYSTAL_LEVEL_WATCHER: u32 = 15_067_001;
pub(crate) const CRYSTAL_TOTAL_WATCHER: u32 = 15_067_019;
pub(crate) const INSTABLE_SPRAY: u32 = 5129;
/// Day 1, on `SPRAY_DUNGEON`, playing `SPRAY_LEVELS` in order.
pub(crate) const SPRAY_STAGE: u32 = 1;
/// Day 3.
pub(crate) const SPRAY_LATE_STAGE: u32 = 2;
pub(crate) const SPRAY_DUNGEON: DungeonId = DungeonId(9102);
/// The first lends `MIST_TRIAL_TRIALS` with buffs 1 and 2; the second's buff 9 has no row.
pub(crate) const SPRAY_LEVELS: [u32; 3] = [107, 108, 109];
pub(crate) const SPRAY_GALLERY: u32 = 46007;
pub(crate) const SPRAY_DIFFICULTY: u32 = 2;
pub(crate) const SPRAY_DUNGEON_LEVEL: u32 = 69;
pub(crate) const SPRAY_GROUPS: [&str; 2] = ["InstableSpray_ElecUp", "InstableSpray_FireUp"];
/// `SPRAY_STAGE` at 1000.
pub(crate) const SPRAY_WATCHER: u32 = 1_512_901;
/// A `BOUNCE_CONJURING` listing no watcher of its own; its content stays open 10 days.
pub(crate) const BOUNCE: u32 = 5032;
/// Chapter 1's, open from day 1.
pub(crate) const BOUNCE_GALLERY: u32 = 7006;
/// Chapter 2's, open from day 3.
pub(crate) const LATE_BOUNCE_GALLERY: u32 = 7013;
/// Chapter 1's `BOUNCE_CONJURING_SCORE` of 1600 on `BOUNCE_GALLERY`.
pub(crate) const BOUNCE_SCORE_WATCHER: u32 = 1_503_203;
/// Chapter 2's `BOUNCE_CONJURING_SCORE` of 2100 on `LATE_BOUNCE_GALLERY`.
pub(crate) const LATE_BOUNCE_WATCHER: u32 = 1_503_212;
pub(crate) const CRUCIBLE: u32 = 5001;
/// A second Crucible, as 7.2 lists two.
pub(crate) const LATE_CRUCIBLE: u32 = 5005;
pub(crate) const GCG_FESTIVAL: u32 = 5119;
pub(crate) const GCG_AUTO_BATTLE_CARD: u32 = 5230;
/// A `WATER_SPIRIT_CHALLENGE` with 7.2's two region search conds on `REGION_PLAY`.
pub(crate) const WATER_SPIRIT: u32 = 5020;
pub(crate) const REGION_PLAY: u32 = 1001;
pub(crate) const REGION_SEARCH: u32 = 10_010_101;
/// `FINISH_REGION_SEARCH_LOGIC` of `REGION_PLAY`'s `REGION_SEARCH`.
pub(crate) const COND_SEARCH_FINISHED: u32 = 5_020_003;
/// `FINISH_REGION_SEARCH` of `REGION_PLAY`.
pub(crate) const COND_PLAY_FINISHED: u32 = 5_020_008;
/// A kind with no settle hook, so only its cond's expire exec closes `REGION_PLAY`.
pub(crate) const SEARCH_DIG: u32 = 5021;
/// 7.2's 5020002 open and 5020001 close of `REGION_PLAY` in one day one cond.
pub(crate) const COND_SEARCH_PLAY: u32 = 5_021_001;
/// 7.2's 3001203 alone: opens `SCENE_PLAY` while it is activated, closes it on expiry.
pub(crate) const DRAGONSPINE: u32 = 3001;
pub(crate) const SCENE_PLAY: u32 = 3;
pub(crate) const COND_SCENE_PLAY_OPEN: u32 = 3_001_203;
pub(crate) const GCG_PVE: u32 = 5143;
pub(crate) const GCG_PVE_INFINITE: u32 = 5148;
pub(crate) const GCG_PVE_PUZZLE: u32 = 5152;
/// Each card game PvE kind's reward watcher of a schedule 1 stage, then the one its row lists.
pub(crate) const PVE_STAGE_WATCHER: u32 = 1_514_301;
pub(crate) const PVE_LAST_WATCHER: u32 = 15_143_181;
pub(crate) const INFINITE_STAGE_WATCHER: u32 = 1_514_801;
pub(crate) const INFINITE_LAST_WATCHER: u32 = 15_148_181;
pub(crate) const PUZZLE_STAGE_WATCHER: u32 = 1_515_201;
pub(crate) const PUZZLE_LAST_WATCHER: u32 = 15_152_071;
pub(crate) const LEY_LINE: u32 = 5269;
/// Its window holds `NOW`; levels for difficulties 1, 4 and 6 only, 4 opening at 3.
pub(crate) const LEY_LINE_SEASON: u32 = 5_269_013;
pub(crate) const LEY_LINE_DUNGEON: DungeonId = DungeonId(20_000);
/// Difficulty 1's own dungeon; difficulty 6 names none.
pub(crate) const LEY_LINE_DIFFICULTY_DUNGEON: DungeonId = DungeonId(20_003);
/// The artifact claim's player level.
pub(crate) const LEY_LINE_CLAIM_LEVEL: u32 = 45;
/// Hard (3) or harder cleared.
pub(crate) const LEY_LINE_HARD_WATCHER: u32 = 1_526_903;
/// Dire (6) cleared within 180 s.
pub(crate) const LEY_LINE_TIMED_WATCHER: u32 = 1_526_907;
/// 1200 resin spent on artifact claims.
pub(crate) const LEY_LINE_RESIN_WATCHER: u32 = 1_526_911;
/// Stage 2's first camp, open on day 3.
pub(crate) const CAMP_GROUP: GroupId = GroupId(133_103_293);
pub(crate) const CAMP_REWARD: RewardId = RewardId(3_031_008);
/// Stage 1's first camp, open on day 1.
pub(crate) const FIRST_CAMP_GROUP: GroupId = GroupId(133_104_674);
/// Stage 1's next camp in the same round.
pub(crate) const SECOND_CAMP_GROUP: GroupId = GroupId(133_104_668);
/// The slab activity's `levelRewardGadgetID`.
pub(crate) const CAMP_REWARD_GADGET: GadgetId = GadgetId(70_360_163);
/// The slab's one cond: day 2 onward.
pub(crate) const COND_SLAB_DAY_TWO: u32 = 2_004_002;
/// The slab's finish all camp watcher on its own schedule, 1.
pub(crate) const SLAB_ALL_CAMP_WATCHER: u32 = 7_550_301;
/// The slab's finish all camp watcher on schedule 2.
pub(crate) const SLAB_OTHER_SCHEDULE_WATCHER: u32 = 7_550_302;
/// The slab activity's `activityStayTime`, as 7.2's 2004.
pub(crate) const SLAB_STAY_DAYS: u32 = 17;
/// The slab activity's loop dungeon preview `openDay`.
pub(crate) const LOOP_STAGE_OPEN_DAY: u32 = 3;
pub(crate) const ONEOFF_DUNGEON: DungeonId = DungeonId(7201);
pub(crate) const ONEOFF_REWARD: RewardId = RewardId(3_015_101);

/// An `ARENA_CHALLENGE` on schedule 1: arena 1's two normal levels and its extra level 4, arena
/// 2's level 1 from day 2, arena 3's lone extra level.
pub(crate) const ARENA: u32 = 5034;
pub(crate) const ARENA_GALLERY: u32 = 5006;
pub(crate) const ARENA_SECOND_GALLERY: u32 = 5002;
pub(crate) const ARENA_EXTRA_GALLERY: u32 = 5013;
pub(crate) const ARENA_EXTRA_LEVEL: u32 = 4;
/// Arena 1's level 3 is a row of schedule 2 only.
pub(crate) const ARENA_OTHER_SCHEDULE_LEVEL: u32 = 3;
/// Arena 1's extra level 5 names a gallery the dungeon tables lack.
pub(crate) const ARENA_NO_GALLERY_LEVEL: u32 = 5;
/// The watchers of arena 1's normal levels 1 and 2.
pub(crate) const ARENA_NORMAL_WATCHERS: [u32; 2] = [1_503_401, 1_503_402];
/// Scene 3's group whose challenges at these indexes finish arena 1's levels 1 and 2.
pub(crate) const ARENA_GROUP: GroupId = GroupId(133_209_011);
pub(crate) const ARENA_INDEXES: [u32; 2] = [111, 112];
/// Finishes arena 1's level 3 of schedule 2.
pub(crate) const ARENA_OTHER_SCHEDULE_INDEX: u32 = 113;
/// An `IRODORI`, with flower themes 1 to 4 and `poetry_themes`.
pub(crate) const IRODORI: u32 = 2012;
/// Poetry theme 1's parent quest; theme 2's is the next one.
pub(crate) const POETRY_MAIN: MainQuestId = MainQuestId(72_691);
/// The Irodori's finish flower theme watcher on theme 3, two steps long.
pub(crate) const IRODORI_THEME_WATCHER: u32 = 12_012_303;
pub(crate) const IRODORI_DUNGEON: DungeonId = DungeonId(7500);
pub(crate) const IRODORI_HARD_DUNGEON: DungeonId = DungeonId(7504);
/// Opens the Irodori's chess on `IRODORI_CHESS_DAY`, official cond 2012104.
pub(crate) const COND_IRODORI_CHESS: u32 = 2_012_104;
pub(crate) const IRODORI_CHESS_DAY: u32 = 3;
/// Opens master level 1 on `IRODORI_MASTER_DAY`, official cond 2012108.
pub(crate) const COND_IRODORI_MASTER: u32 = 2_012_108;
pub(crate) const IRODORI_MASTER_DAY: u32 = 5;
/// Master level 1's gallery, group, point and trials, as 7.2's row.
pub(crate) const MASTER_GALLERY: u32 = 17_001;
pub(crate) const MASTER_GROUP: GroupId = GroupId(133_209_075);
pub(crate) const MASTER_POINT: PointId = PointId(75_001);
pub(crate) const MASTER_TRIALS: [u32; 2] = [10_000, 10_001];
/// Level 1 finished at difficulty 2 or above within 60 seconds.
pub(crate) const MASTER_FINISH_WATCHER: u32 = 12_012_201;
/// Level 1 settled unfinished at any difficulty, five times.
pub(crate) const MASTER_TRY_WATCHER: u32 = 12_012_202;
/// Level 1's normal map reaching 300.
pub(crate) const CHESS_SCORE_WATCHER: u32 = 12_012_218;
/// Level 1's hard map reaching 100.
pub(crate) const CHESS_HARD_SCORE_WATCHER: u32 = 12_012_220;
/// Flower theme 1's shelf; theme `n`'s is `n` past the one before it.
pub(crate) const FLOWER_SHELF: u32 = 70_290_313;
pub(crate) const FUNGUS: u32 = 2017;
/// A `TRIAL_AVATAR`; schedule 1 lists `TRIAL_INDEXES` paying `FIVE_GEMS` and `WATCHER_REWARD`.
pub(crate) const TRIAL_AVATAR: u32 = 5002;
/// A `GEAR` on 7.2's id 5082: level 1 opens on day 1, level 2 on day 2.
pub(crate) const GEAR: u32 = 5082;
/// The gear's `TRIGGER_GEAR_FINISH_LEVEL_ID` watcher on level 1.
pub(crate) const GEAR_LEVEL_WATCHER: u32 = 15_082_001;
pub(crate) const GEAR_PICTURE_WATCHER: u32 = 15_082_007;
/// The jigsaw row's quest state trigger.
pub(crate) const GEAR_PICTURE_TRIGGER: u32 = 101;
/// A `GACHA` on 7.2's id 5080: stages 1 to 3 open on day 1, 4 to 6 on day 3.
pub(crate) const GACHA: u32 = 5080;
pub(crate) const GACHA_WIDGET: ItemId = ItemId(220_052);
/// The base row's `task_content_id`, counted by the first robot.
pub(crate) const GACHA_TASK: u32 = 508_000;
/// Stage 1's two tech groups' task contents, then stage 2's and stage 3's.
pub(crate) const GACHA_STAGE_TASKS: [u32; 4] = [508_011, 508_012, 508_021, 508_031];
/// Counts in stage 1's first group and stage 4's.
pub(crate) const GACHA_GATHER: u32 = 101_001;
/// Counts in stage 1's second group.
pub(crate) const GACHA_GATHER_B: u32 = 101_002;
pub(crate) const GACHA_ELEM: u32 = 2;
/// Counts double, in stage 3 and stage 6.
pub(crate) const GACHA_MONSTER: u32 = 20_010_101;
/// Shape 1, colour 1, action 1, as every target here weighs.
pub(crate) const GACHA_NORMAL_ROBOT: u32 = 1;
pub(crate) const GACHA_OTHER_ROBOT: u32 = 2;
pub(crate) const GACHA_HIDDEN_ROBOTS: [u32; 2] = [10, 20];
/// Robot `n` converts to furniture `GACHA_FURNITURE + n`.
pub(crate) const GACHA_FURNITURE: u32 = 364_600;
/// `TRIGGER_GACHA_FINISH_STAGE_ID` on stage 1.
pub(crate) const GACHA_STAGE_WATCHER: u32 = 1_508_001;
pub(crate) const GACHA_MAKE_WATCHER: u32 = 1_508_011;
pub(crate) const GACHA_GET_WATCHER: u32 = 1_508_024;
pub(crate) const GACHA_CONVERT_WATCHER: u32 = 1_508_034;
const GACHA_OPEN_CONDS: [u32; 2] = [5_080_011, 5_080_012];
pub(crate) const COND_GACHA_ROBOT: u32 = 5_080_030;
pub(crate) const TRIAL_INDEXES: [u32; 2] = [1, 2];
pub(crate) const TRIAL_DUNGEONS: [DungeonId; 2] = [DungeonId(6131), DungeonId(6001)];
/// An index of schedule 2 only, on `TRIAL_OTHER_DUNGEON`.
pub(crate) const TRIAL_OTHER_INDEX: u32 = 3;
pub(crate) const TRIAL_OTHER_DUNGEON: DungeonId = DungeonId(6145);
/// Index 1's lent team: its row lists `MIST_TRIAL_TRIALS`, and its `trialAvatarId` 1002 leads.
pub(crate) const TRIAL_TEAM: [u32; 2] = [1002, 1001];
/// Camp 1's `taskId`, counted once fungus 1, 5, 9 and 11 are all held; camp 3 has none.
pub(crate) const FUNGUS_CAMP_TASK: u32 = 4_008_106;
/// Cultivate row 1's `taskId`, of fungus 1; the other rows have none.
pub(crate) const FUNGUS_CULTIVATE_TASK: u32 = 4_008_120;
/// The fungus fighter's capture watcher on fungus 1, two steps long.
pub(crate) const FUNGUS_CAPTURE_WATCHER: u32 = 1_201_701;
/// The cultivate watcher on fungus 1's row at any step, two steps long.
pub(crate) const FUNGUS_CULTIVATE_WATCHER: u32 = 1_201_711;
/// The cultivate watcher on fungus 10's row at any step.
pub(crate) const FUNGUS_OTHER_CULTIVATE_WATCHER: u32 = 1_201_712;
/// The cultivate watcher on fungus 1's row at step 7 or less, two steps long.
pub(crate) const FUNGUS_CULTIVATE_STEP_WATCHER: u32 = 1_201_721;
/// A `TREASURE_MAP`: one region of one spot group, one bonus spot with one solution.
pub(crate) const TREASURE_MAP: u32 = 5011;
pub(crate) const TREASURE_SPOT_GROUP: GroupId = GroupId(133_220_219);
pub(crate) const TREASURE_SPOT_TOKENS: u32 = 20;
pub(crate) const TREASURE_BONUS_GROUP: GroupId = GroupId(133_220_387);
pub(crate) const TREASURE_SOLUTION: [u32; 3] = [1, 0, 1];
/// Region 2's one spot; region 2 unlocks on day 2.
pub(crate) const TREASURE_NEXT_GROUP: GroupId = GroupId(133_220_220);
pub(crate) const TREASURE_WORKTOP: GadgetId = GadgetId(70_220_042);
pub(crate) const TREASURE_BONUS_INDEX: u32 = 233;
/// Bonus 1's fragments, all region 1's.
pub(crate) const TREASURE_FRAGMENTS: u32 = 3;
pub(crate) const TREASURE_REGION_RADIUS: u32 = 80;
pub(crate) const TREASURE_REVISE_LEVEL: u32 = 1;
/// A `WINTER_CAMP`: explores 1 and 2 on the drift group and battles 1 and 2 from day 1.
pub(crate) const WINTER_CAMP: u32 = 2009;
pub(crate) const WINTER_DRIFT_GROUP: GroupId = GroupId(133_001_061);
/// What `WinterCampReads` answers for the drift group.
pub(crate) const WINTER_DRIFT_GADGETS: u32 = 2;
pub(crate) const WINTER_EXPLORE_BUNDLES: [u32; 2] = [20_090_102, 20_090_103];
/// Each battle's challenge index is 1.
pub(crate) const WINTER_BATTLE_BUNDLES: [u32; 2] = [20_090_201, 20_090_202];
/// Race 1 opens on day 1, race 2 on day 2.
pub(crate) const WINTER_RACE_BUNDLES: [u32; 2] = [20_090_301, 20_090_302];
pub(crate) const WINTER_RACE_GALLERIES: [u32; 2] = [13_002, 13_003];
/// The winter camp's: met on day 1, opening the explores, battles and races.
pub(crate) const COND_WINTER_OPEN: u32 = 2_009_005;
/// The winter camp's: met on `WINTER_CLOSE_DAY`, closing the content.
pub(crate) const COND_WINTER_CLOSE: u32 = 2_009_014;
pub(crate) const WINTER_CLOSE_DAY: u64 = 3;
/// Drop ids with no drop row, so a drift that picks one grants nothing.
pub(crate) const WINTER_DROPS: [u32; 2] = [21_801_001, 21_801_011];
/// Schedule 1's snowman row lists this group and `WINTER_SNOWMAN_ITEMS`.
pub(crate) const WINTER_SNOWMAN_GROUP: GroupId = GroupId(133_001_059);
pub(crate) const WINTER_SNOWMAN_ITEMS: [ItemId; 2] = [ItemId(374_009), ItemId(374_010)];
/// Two snowmen of at least two parts each.
pub(crate) const SNOWMAN_WATCHER: u32 = 12_009_302;
/// A `FIND_HILICHURL` with one level on each of days 1 and 2.
pub(crate) const HILICHURL: u32 = 5024;
pub(crate) const HILICHURL_GROUPS: [GroupId; 2] = [GroupId(133_001_603), GroupId(133_107_170)];
/// The find hilichurl's: exactly two levels finished.
pub(crate) const COND_HILICHURL_TWO: u32 = 5_024_001;
/// The find hilichurl's: met on `HILICHURL_CLOSE_DAY`, closing the stage.
pub(crate) const COND_HILICHURL_CLOSE: u32 = 5_024_003;
pub(crate) const HILICHURL_CLOSE_DAY: u32 = 3;
/// Its assignments' quests by day, then by `index`.
pub(crate) const HILICHURL_ASSIGNMENT_QUESTS: [u32; 4] = [70_006, 70_020, 70_017, 70_013];
/// The find hilichurl's finish level watcher on day 2.
pub(crate) const HILICHURL_DAY_WATCHER: u32 = 1_502_402;
/// The find hilichurl's finish level watcher on any day (param 0), three steps long.
pub(crate) const HILICHURL_ANY_WATCHER: u32 = 1_502_400;
/// Fungus 1, camp 1, open on day 1; locked in both plot dungeons.
pub(crate) const FUNGUS_ONE_MONSTER: MonsterId = MonsterId(26_090_191);
/// Fungus 2, camp 3, open on day 2.
pub(crate) const FUNGUS_TWO_MONSTER: MonsterId = MonsterId(26_090_291);
pub(crate) const FUNGUS_FIVE_MONSTER: MonsterId = MonsterId(26_090_591);
/// Fungus 10, whose camp 9 has no row.
pub(crate) const FUNGUS_NO_CAMP_MONSTER: MonsterId = MonsterId(26_091_091);
/// Open on day 1 for fungus 1, 5, 9 and 10.
pub(crate) const TRAINING_DUNGEON: DungeonId = DungeonId(8101);
/// A one-round defend dungeon, open on day 2 for fungus 1 and 2.
pub(crate) const LATE_TRAINING_DUNGEON: DungeonId = DungeonId(8102);
pub(crate) const FUNGUS_TRAINING_GALLERY: u32 = 28_021;
pub(crate) const FUNGUS_TRAINING_GROUP: GroupId = GroupId(247_101_002);
pub(crate) const FUNGUS_TRAINING_POINTS: [u32; 4] = [2001, 2002, 2003, 2004];
pub(crate) const FUNGUS_TRANSFER_POINT: u32 = 2006;
pub(crate) const FUNGUS_SKILL_NAME: &str = "SGV_Fungus_Burst_Count";
/// `TRIGGER_FUNGUS_FIGHTER_TRAINING_REACH_SCORE` on `TRAINING_DUNGEON` at 3000, once.
pub(crate) const FUNGUS_TRAINING_SCORE_WATCHER: u32 = 1_201_731;
/// Open on day 1 for fungus 1, 2, 5, 9, 10, 11 and 12 (no row), locking 1.
pub(crate) const PLOT_DUNGEON: DungeonId = DungeonId(8111);
pub(crate) const PLOT_STAGE: u32 = 1;
pub(crate) const LATE_PLOT_DUNGEON: DungeonId = DungeonId(8116);
pub(crate) const LATE_PLOT_STAGE: u32 = 6;
/// Camp 1's bundle group, at revise level 20.
pub(crate) const CAMP_ONE_GROUP: GroupId = GroupId(133_302_690);
pub(crate) const CAMP_ONE_REVISE: u32 = 20;
/// Camp 3's bundle group, open on day 2.
pub(crate) const LATE_CAMP_GROUP: GroupId = GroupId(133_315_305);
/// A `TREASURE_SEELIE` whose regions open on days 1 and 2 of schedule `SEELIE_SCHEDULE` only.
pub(crate) const SEELIE: u32 = 5091;
pub(crate) const SEELIE_SCHEDULE: u32 = 5_091_001;
pub(crate) const SEELIE_GROUPS: [GroupId; 2] = [GroupId(133_315_072), GroupId(133_301_019)];
/// Each region's `chestConfigIdList`.
pub(crate) const SEELIE_CHESTS: [[ConfigId; 2]; 2] = [
    [ConfigId(72_017), ConfigId(72_028)],
    [ConfigId(19_017), ConfigId(19_028)],
];
/// A `TRIGGER_TREASURE_SEELIE_DONE_REGION` watcher of each region of `SEELIE_SCHEDULE`.
pub(crate) const SEELIE_REGION_WATCHERS: [u32; 2] = [5_091_901, 5_091_902];
/// A `TREASURE_HUNT_V4` whose regions 1 and 2 open on days 1 and 2.
pub(crate) const HUNT_V4: u32 = 5174;
pub(crate) const HUNT_V4_SCHEDULE: u32 = 5_174_001;
pub(crate) const HUNT_V4_GROUPS: [GroupId; 2] = [GroupId(133_403_713), GroupId(133_401_538)];
/// Each region's `chestConfigIdList`.
pub(crate) const HUNT_V4_CHESTS: [[ConfigId; 2]; 2] = [
    [ConfigId(713_030), ConfigId(713_007)],
    [ConfigId(538_013), ConfigId(538_014)],
];
/// A `DELIVERY`: day 1 lists quests 0 (fly) and 1 (fly, dash), day 2 quest 2 (dash).
pub(crate) const DELIVERY: u32 = 5006;
pub(crate) const DELIVERY_SCHEDULE: u32 = 5_006_001;
/// Fly, then dash.
pub(crate) const DELIVERY_WATCHERS: [u32; 2] = [5_006_002, 5_006_003];
pub(crate) const DELIVERY_QUESTS: [QuestId; 3] =
    [QuestId(4_112_102), QuestId(4_114_102), QuestId(4_114_302)];
/// Each delivery quest's talk step, which is also its talk's id.
pub(crate) const DELIVERY_TALKS: [QuestId; 3] =
    [QuestId(4_112_101), QuestId(4_114_101), QuestId(4_114_301)];
pub(crate) const DELIVERY_STARTS: [QuestId; 3] =
    [QuestId(4_112_104), QuestId(4_114_104), QuestId(4_114_304)];
pub(crate) const DELIVERY_PARENTS: [MainQuestId; 3] = [
    MainQuestId(41_121),
    MainQuestId(41_141),
    MainQuestId(41_143),
];
/// A `TRIGGER_FINISH_DAILY_DELIVERY_NUM` watcher of the delivery, to 9.
pub(crate) const DELIVERY_FINISH_WATCHER: u32 = 5_006_901;
/// A `SUMMER_TIME` with six float signals on `SIGNAL_GROUPS`, odd ids on the first: zone 1 in
/// order 1 to 4, zone 2 holding 6 then 5.
pub(crate) const SUMMER_TIME: u32 = 2005;
pub(crate) const SIGNAL_GROUPS: [GroupId; 2] = [GroupId(144_004_071), GroupId(144_004_072)];
/// Zone 1's transfer anchor, its last signal.
pub(crate) const SIGNAL_ANCHOR: u32 = 4;
/// Race 1 from day 1 on `RACE_GROUP`: medal watchers to 10000 and 30000, time 150, gold 1500.
pub(crate) const RACE_GROUP: GroupId = GroupId(144_001_108);
pub(crate) const RACE_WATCHERS: [u32; 2] = [1_200_501, 1_200_502];
/// Race 2 from day 3 on `LATE_RACE_GROUP`, one medal watcher.
pub(crate) const LATE_RACE_GROUP: GroupId = GroupId(144_004_063);
pub(crate) const LATE_RACE_WATCHER: u32 = 1_200_504;
const RACE_CONDS: [u32; 2] = [2_005_021, 2_005_022];
pub(crate) const GEM: ItemId = ItemId(9001);
/// Above `GEM` and in no material table.
pub(crate) const NOT_MATERIAL: ItemId = ItemId(11_101);
pub(crate) const WATCHER_REWARD: RewardId = RewardId(50_001);
pub(crate) const FIVE_GEMS: RewardId = RewardId(50_002);
const MIXED_REWARD: RewardId = RewardId(50_003);
const QUEST_ITEM_AND_GEMS: RewardId = RewardId(50_004);

pub(crate) fn cond_item(cond_type: NewActivityCondType, params: &[&str]) -> ActivityCondItem {
    ActivityCondItem {
        cond_type: TypeName::Known(cond_type),
        params: params.iter().map(|param| (*param).into()).collect(),
    }
}

pub(crate) fn kind_exec(action: NewActivityActionType) -> ActivityCondExec {
    ActivityCondExec {
        exec_type: TypeName::Known(action),
        param: Vec::new(),
    }
}

pub(crate) fn cond_exec(
    action: NewActivityActionType,
    first: u32,
    second: Option<u32>,
) -> ActivityCondExec {
    let params = [Some(first), second].into_iter().flatten();
    ActivityCondExec {
        exec_type: TypeName::Known(action),
        param: params.map(|param| param.to_string()).collect(),
    }
}

/// Gives `activity` a cond met from its first day that runs `execs`.
pub(crate) fn add_day_one_cond(
    tables: &mut ActivityTables,
    activity: u32,
    cond_id: u32,
    execs: Vec<ActivityCondExec>,
) {
    let row = ActivityCondRow {
        cond_id,
        items: vec![cond_item(NewActivityCondType::DaysGreatEqual, &["1"])],
        meet_exec: execs,
        ..ActivityCondRow::default()
    };
    add_cond(tables, activity, row);
}

/// Appends `row` to the conds and its id to `activity`'s cond group.
pub(crate) fn add_cond(tables: &mut ActivityTables, activity: u32, row: ActivityCondRow) {
    let mut activities: Vec<NewActivityRow> = tables.activities.iter().cloned().collect();
    let listed = activities
        .iter_mut()
        .find(|listed| listed.activity_id == activity);
    listed
        .expect("the activity has a row")
        .cond_group
        .push(row.cond_id);
    tables.activities = Table::from_rows("activities", activities).unwrap();

    let mut conds: Vec<ActivityCondRow> = tables.conds.iter().cloned().collect();
    conds.push(row);
    tables.conds = Table::from_rows("conds", conds).unwrap();
}

pub(crate) fn watcher_row(id: u32, param: &str, is_auto_grant: bool) -> ActivityWatcherRow {
    let mut params: [Box<str>; 5] = Default::default();
    params[0] = param.into();
    ActivityWatcherRow {
        id,
        trigger_config: TriggerConfig {
            trigger: TypeName::Known(WatcherTriggerType::GachaNum),
            params,
        },
        progress: 1,
        reward_id: WATCHER_REWARD,
        is_disuse: false,
        is_auto_grant,
    }
}

/// Finishes `ARENA_GROUP`'s challenge at `index` in scene 3.
fn arena_watcher(id: u32, index: u32) -> ActivityWatcherRow {
    let place = [
        format!("0,{},0", ARENA_GROUP.0),
        "3".to_owned(),
        index.to_string(),
    ];
    let mut params: [Box<str>; 5] = Default::default();
    for (slot, param) in params.iter_mut().zip(place) {
        *slot = param.into();
    }

    ActivityWatcherRow {
        trigger_config: TriggerConfig {
            trigger: TypeName::Known(WatcherTriggerType::FinishChallenge),
            params,
        },
        ..watcher_row(id, "", false)
    }
}

/// Params `[id, value]`, a value of 0 left empty.
fn exhibition_watcher(
    id: u32,
    trigger: WatcherTriggerType,
    [exhibition, value]: [u32; 2],
    progress: u32,
) -> ActivityWatcherRow {
    let mut params: [Box<str>; 5] = Default::default();
    params[0] = exhibition.to_string().into();
    if value != 0 {
        params[1] = value.to_string().into();
    }

    let trigger_config = TriggerConfig {
        trigger: TypeName::Known(trigger),
        params,
    };

    ActivityWatcherRow {
        trigger_config,
        progress,
        ..watcher_row(id, "", false)
    }
}

/// `TRIGGER_IRODORI_FINISH_MASTER_STAGE`: level, least difficulty, finish, time limit.
fn master_watcher(id: u32, params: [&str; 4], progress: u32) -> ActivityWatcherRow {
    let mut slots: [Box<str>; 5] = Default::default();
    for (slot, param) in slots.iter_mut().zip(params) {
        *slot = param.into();
    }

    ActivityWatcherRow {
        trigger_config: TriggerConfig {
            trigger: TypeName::Known(WatcherTriggerType::IrodoriFinishMasterStage),
            params: slots,
        },
        progress,
        ..watcher_row(id, "", false)
    }
}

fn params_watcher(
    id: u32,
    trigger: WatcherTriggerType,
    params: &[&str],
    progress: u32,
) -> ActivityWatcherRow {
    let mut slots: [Box<str>; 5] = Default::default();
    for (slot, param) in slots.iter_mut().zip(params) {
        *slot = (*param).into();
    }

    ActivityWatcherRow {
        trigger_config: TriggerConfig {
            trigger: TypeName::Known(trigger),
            params: slots,
        },
        progress,
        ..watcher_row(id, "", false)
    }
}

/// Params `[SEELIE, SEELIE_SCHEDULE, region]`.
fn seelie_watcher(id: u32, region: u32) -> ActivityWatcherRow {
    let mut params: [Box<str>; 5] = Default::default();
    let place = [SEELIE, SEELIE_SCHEDULE, region];
    for (slot, param) in params.iter_mut().zip(place) {
        *slot = param.to_string().into();
    }

    let trigger_config = TriggerConfig {
        trigger: TypeName::Known(WatcherTriggerType::TreasureSeelieDoneRegion),
        params,
    };

    ActivityWatcherRow {
        trigger_config,
        ..watcher_row(id, "", false)
    }
}

fn score_limit_300() -> ScoreLimitRow {
    ScoreLimitRow {
        id: SCORE_LIMIT_300,
        activity_id: BANNER,
        limit_value: 300,
    }
}

pub(crate) fn sign_in(schedule_id: u32, config_id: u32, begin: u64, end: u64) -> SignInScheduleRow {
    SignInScheduleRow {
        schedule_id,
        config_id,
        begin_time: UnixMillis(begin),
        end_time: UnixMillis(end),
    }
}

pub(crate) fn op(schedule_id: u32, activity_id: u32, begin: u64, end: u64) -> ActivityScheduleRow {
    ActivityScheduleRow {
        schedule_id,
        activity_id,
        begin_time: UnixMillis(begin),
        end_time: UnixMillis(end),
    }
}

fn level_cond(config_id: u32, level: u32) -> SignInCondRow {
    let cond = SignInCond {
        kind: TypeName::Known(SignInCondType::PlayerLevel),
        param_list: vec![level, 0],
    };
    SignInCondRow {
        config_id,
        cond_list: vec![cond],
    }
}

fn day(config_id: u32, day_count: u32, item: u32) -> SignInDayRow {
    let reward = ItemCount {
        item: ItemId(item),
        count: day_count * 5,
    };
    SignInDayRow {
        config_id,
        day_count,
        reward_item_list: vec![reward],
    }
}

/// 1001 needs level 10, 1002 level 40; 1003 has a 3.4 type 7.2 never uses, 1004 no params.
pub(crate) fn op_tables(
    sign_ins: Vec<SignInScheduleRow>,
    ops: Vec<ActivityScheduleRow>,
) -> OpActivityTables {
    let unknown = SignInCond {
        kind: TypeName::Unknown("SIGN_IN_COND_AVATAR_NUM".into()),
        param_list: vec![4],
    };
    let conds = vec![
        level_cond(1001, 10),
        level_cond(1002, 40),
        SignInCondRow {
            config_id: 1003,
            cond_list: vec![unknown],
        },
        SignInCondRow {
            config_id: 1004,
            cond_list: vec![SignInCond {
                kind: TypeName::Known(SignInCondType::PlayerLevel),
                param_list: Vec::new(),
            }],
        },
    ];
    let days = vec![
        day(1001, 2, 104_012),
        day(1001, 1, 104_002),
        day(1002, 1, 223),
    ];
    let activity = |op_activity_id| OpActivityRow {
        op_activity_id,
        bonus_value: 3,
        ..OpActivityRow::default()
    };

    OpActivityTables {
        sign_in_schedules: Table::from_rows("sign-ins", sign_ins).unwrap(),
        op_activity_schedules: Table::from_rows("ops", ops).unwrap(),
        sign_in_conds: Table::from_rows("conds", conds).unwrap(),
        sign_in_days: MultiTable::from_rows("days", days),
        op_activities: Table::from_rows("activities", vec![activity(201), activity(202)]).unwrap(),
        ..OpActivityTables::default()
    }
}

pub(crate) fn activity_tables() -> ActivityTables {
    let banner = NewActivityRow {
        activity_id: BANNER,
        activity_type: TypeName::Known(NewActivityType::GeneralBanner),
        cond_group: vec![COND_DAY_ONE, COND_WATCHER, COND_EARLY],
        watchers: vec![
            WATCHER,
            AUTO_WATCHER,
            DISUSED_WATCHER,
            MIXED_WATCHER,
            ROWLESS_WATCHER,
        ],
        dungeons: vec![DUNGEON],
        ..NewActivityRow::default()
    };
    let zero_banner = NewActivityRow {
        activity_id: ZERO_BANNER,
        activity_type: TypeName::Known(NewActivityType::GeneralBanner),
        watchers: vec![ZERO_WATCHER, ZERO_AUTO_WATCHER],
        ..NewActivityRow::default()
    };
    let other = NewActivityRow {
        activity_id: OTHER,
        activity_type: TypeName::Known(NewActivityType::Dig),
        cond_group: vec![COND_VAR],
        watchers: vec![OTHER_WATCHER],
        ..NewActivityRow::default()
    };
    let summer = NewActivityRow {
        activity_id: SUMMER,
        activity_type: TypeName::Known(NewActivityType::SummerTime28),
        watchers: vec![SUMMER_ACCUMULATE, SUMMER_SETTLE, SUMMER_NURSERY],
        ..NewActivityRow::default()
    };
    let cond = |cond_id, items| ActivityCondRow {
        cond_id,
        items,
        cond_comb: LogicType::None,
        ..ActivityCondRow::default()
    };
    let gacha_open = |cond_id, day: u32, stages: &[&str]| ActivityCondRow {
        meet_exec: vec![ActivityCondExec {
            exec_type: TypeName::Known(NewActivityActionType::OpenGachaStage),
            param: stages.iter().map(|&stage| stage.into()).collect(),
        }],
        ..cond(
            cond_id,
            vec![cond_item(
                NewActivityCondType::DaysGreatEqual,
                &[&day.to_string()],
            )],
        )
    };
    let conds = vec![
        cond(
            COND_DAY_ONE,
            vec![cond_item(NewActivityCondType::DaysGreatEqual, &["1"])],
        ),
        cond(
            COND_WATCHER,
            vec![cond_item(
                NewActivityCondType::FinishWatcher,
                &[&WATCHER.to_string()],
            )],
        ),
        cond(
            COND_EARLY,
            vec![cond_item(NewActivityCondType::DaysLess, &["3"])],
        ),
        cond(
            COND_ISLAND,
            vec![cond_item(NewActivityCondType::DaysGreatEqual, &["1"])],
        ),
        cond(
            RACE_CONDS[0],
            vec![cond_item(NewActivityCondType::DaysGreatEqual, &["1"])],
        ),
        cond(
            RACE_CONDS[1],
            vec![
                cond_item(NewActivityCondType::DaysLess, &["18"]),
                cond_item(NewActivityCondType::DaysGreatEqual, &["3"]),
            ],
        ),
        ActivityCondRow {
            meet_exec: vec![
                cond_exec(NewActivityActionType::LoadDynamicGroup, VAR_GROUP.0, None),
                cond_exec(NewActivityActionType::AddSceneTag, 3, Some(VAR_TAG)),
                cond_exec(NewActivityActionType::ActivateSale, VAR_SALE, None),
                cond_exec(NewActivityActionType::SendMail, VAR_MAIL, None),
            ],
            expire_exec: vec![
                cond_exec(NewActivityActionType::UnloadDynamicGroup, VAR_GROUP.0, None),
                cond_exec(NewActivityActionType::DeactivateSale, VAR_SALE, None),
            ],
            ..cond(
                COND_VAR,
                vec![cond_item(
                    NewActivityCondType::QuestGlobalVarEqual,
                    &[&VAR_KEY.to_string(), "2"],
                )],
            )
        },
        cond(
            COND_SEEK,
            vec![cond_item(
                NewActivityCondType::FinishSeekPresentStage,
                &["2"],
            )],
        ),
        cond(
            COND_COIN_A,
            vec![cond_item(
                NewActivityCondType::VintageMarketCoinA,
                &["5000"],
            )],
        ),
        cond(
            COND_STAGE_TWO,
            vec![cond_item(
                NewActivityCondType::CurrentLuminanceStoneChallengeStage,
                &["2"],
            )],
        ),
        cond(
            COND_STAGE_TWO_UP,
            vec![cond_item(
                NewActivityCondType::LuminanceStoneChallengeStageGreatEqual,
                &["2"],
            )],
        ),
        cond(
            COND_HILICHURL_TWO,
            vec![cond_item(
                NewActivityCondType::FinishFindHilichurlLevelEqual,
                &["2"],
            )],
        ),
        ActivityCondRow {
            meet_exec: vec![kind_exec(NewActivityActionType::CloseChessContent)],
            ..cond(
                COND_CHESS_CLOSE,
                vec![cond_item(
                    NewActivityCondType::DaysGreatEqual,
                    &[&CHESS_CLOSE_DAY.to_string()],
                )],
            )
        },
        ActivityCondRow {
            meet_exec: vec![kind_exec(NewActivityActionType::OpenIrodoriChessStage)],
            ..cond(
                COND_IRODORI_CHESS,
                vec![cond_item(
                    NewActivityCondType::DaysGreatEqual,
                    &[&IRODORI_CHESS_DAY.to_string()],
                )],
            )
        },
        ActivityCondRow {
            meet_exec: vec![cond_exec(
                NewActivityActionType::OpenIrodoriMasterStage,
                1,
                None,
            )],
            ..cond(
                COND_IRODORI_MASTER,
                vec![cond_item(
                    NewActivityCondType::DaysGreatEqual,
                    &[&IRODORI_MASTER_DAY.to_string()],
                )],
            )
        },
        ActivityCondRow {
            meet_exec: vec![kind_exec(NewActivityActionType::CloseFindHilichurlStage)],
            ..cond(
                COND_HILICHURL_CLOSE,
                vec![cond_item(
                    NewActivityCondType::DaysGreatEqual,
                    &[&HILICHURL_CLOSE_DAY.to_string()],
                )],
            )
        },
        ActivityCondRow {
            meet_exec: vec![
                kind_exec(NewActivityActionType::OpenWinterCampExplore),
                kind_exec(NewActivityActionType::OpenWinterCampBattle),
                kind_exec(NewActivityActionType::OpenWinterCampRace),
            ],
            ..cond(
                COND_WINTER_OPEN,
                vec![cond_item(NewActivityCondType::DaysGreatEqual, &["1"])],
            )
        },
        ActivityCondRow {
            meet_exec: vec![kind_exec(NewActivityActionType::CloseWinterCampContent)],
            ..cond(
                COND_WINTER_CLOSE,
                vec![cond_item(
                    NewActivityCondType::DaysGreatEqual,
                    &[&WINTER_CLOSE_DAY.to_string()],
                )],
            )
        },
        cond(
            COND_FINAL_GALLERY,
            vec![cond_item(
                NewActivityCondType::LuminanceStoneChallengeFinalGalleryComplete,
                &[],
            )],
        ),
        cond(
            COND_CAMP_BUNDLE,
            vec![cond_item(
                NewActivityCondType::GroupBundleFinished,
                &[&VINTAGE_CAMP_BUNDLES[0].to_string()],
            )],
        ),
        cond(
            COND_DIG_BUNDLE,
            vec![cond_item(
                NewActivityCondType::GroupBundleFinished,
                &[&DIG_BUNDLE.to_string()],
            )],
        ),
        cond(
            COND_SEARCH_FINISHED,
            vec![cond_item(
                NewActivityCondType::FinishRegionSearchLogic,
                &[&REGION_PLAY.to_string(), &REGION_SEARCH.to_string()],
            )],
        ),
        cond(
            COND_PLAY_FINISHED,
            vec![cond_item(
                NewActivityCondType::FinishRegionSearch,
                &[&REGION_PLAY.to_string()],
            )],
        ),
        ActivityCondRow {
            meet_exec: vec![cond_exec(
                NewActivityActionType::OpenRegionSearch,
                REGION_PLAY,
                None,
            )],
            expire_exec: vec![cond_exec(
                NewActivityActionType::CloseRegionSearch,
                REGION_PLAY,
                None,
            )],
            ..cond(
                COND_SEARCH_PLAY,
                vec![cond_item(NewActivityCondType::DaysGreatEqual, &["1"])],
            )
        },
        ActivityCondRow {
            meet_exec: vec![cond_exec(
                NewActivityActionType::OpenSceneMpPlay,
                SCENE_PLAY,
                None,
            )],
            expire_exec: vec![cond_exec(
                NewActivityActionType::CloseSceneMpPlay,
                SCENE_PLAY,
                None,
            )],
            ..cond(
                COND_SCENE_PLAY_OPEN,
                vec![cond_item(
                    NewActivityCondType::SceneMpPlayActivated,
                    &[&SCENE_PLAY.to_string()],
                )],
            )
        },
        cond(
            SALVAGE_UNLOCK_CONDS[0],
            vec![cond_item(
                NewActivityCondType::QuestGlobalVarEqual,
                &[&VAR_KEY.to_string(), "1"],
            )],
        ),
        cond(
            SALVAGE_UNLOCK_CONDS[1],
            vec![
                cond_item(NewActivityCondType::DaysGreatEqual, &["3"]),
                cond_item(NewActivityCondType::FinishSalvageStage, &["1"]),
            ],
        ),
        cond(
            SALVAGE_UNLOCK_CONDS[2],
            vec![cond_item(NewActivityCondType::DaysGreatEqual, &["1"])],
        ),
        cond(
            COND_SLAB_DAY_TWO,
            vec![cond_item(NewActivityCondType::DaysGreatEqual, &["2"])],
        ),
        gacha_open(GACHA_OPEN_CONDS[0], 1, &["1", "2", "3"]),
        gacha_open(GACHA_OPEN_CONDS[1], 3, &["4", "5", "6"]),
        cond(
            COND_GACHA_ROBOT,
            vec![cond_item(NewActivityCondType::GachaCanCreateRobot, &[])],
        ),
    ];
    let disused = ActivityWatcherRow {
        is_disuse: true,
        ..watcher_row(DISUSED_WATCHER, "", false)
    };
    let mixed = ActivityWatcherRow {
        reward_id: QUEST_ITEM_AND_GEMS,
        ..watcher_row(MIXED_WATCHER, "", false)
    };
    let accumulable = WatcherTriggerType::ExhibitionAccumulableValue;
    let settle = WatcherTriggerType::ExhibitionReplaceableValueSettleNum;
    let stage = WatcherTriggerType::CharAmusementFinishStageId;
    let bounce = WatcherTriggerType::BounceConjuringScore;
    let room = WatcherTriggerType::EffigyChallengeV2FinishRoom;
    let finish_level = WatcherTriggerType::FinishFindHilichurlLevel;
    let capture = WatcherTriggerType::FungusFighterCaptureFungus;
    let cultivate = WatcherTriggerType::FungusFighterCultivateFungus;
    let finish_camp = WatcherTriggerType::VintageFinishCamp;
    let collect_deco = WatcherTriggerType::VintageCollectDecorationNum;
    let decoration = WatcherTriggerType::VintageDecorationComplete;
    let gear_level = WatcherTriggerType::GearFinishLevelId;
    let gear_picture = WatcherTriggerType::GearFinishJigsawPicture;
    let gacha_stage = WatcherTriggerType::GachaFinishStageId;
    let gacha_make = WatcherTriggerType::GachaMakeRobotNum;
    let gacha_get = WatcherTriggerType::GachaGetRobotNum;
    let gacha_convert = WatcherTriggerType::GachaConvertRobotNum;
    let coin_a = WatcherTriggerType::VintageMarketCoinA;
    let hunting_score = WatcherTriggerType::VintageHuntingScore;
    let hunting_boss = WatcherTriggerType::VintageHuntingFinishBoss;
    let hunting_weak = WatcherTriggerType::VintageHuntingBossGoWeak;
    let flower_theme = WatcherTriggerType::IrodoriFinishFlowerTheme;
    let chess_score = WatcherTriggerType::IrodoriChessStageReachScore;
    let snowman = WatcherTriggerType::WinterCampSnowmanCompleiet;
    let finish_delivery = TriggerConfig {
        trigger: TypeName::Known(WatcherTriggerType::FinishDailyDeliveryNum),
        params: Default::default(),
    };
    let all_camp = WatcherTriggerType::ActivityChannellerSlabFinishAllCamp;
    let effigy_score = WatcherTriggerType::EffigyChallengeScore;
    let loop_score = WatcherTriggerType::ActivityChannellerSlabLoopDungeonTotalScore;
    let expedition_finish = WatcherTriggerType::ActivityExpeditionFinish;
    let chess_level = WatcherTriggerType::ChessReachLevel;
    let sprint_boat = WatcherTriggerType::GroupSummerTimeSprintBoatReachPoints;
    let camp_level = WatcherTriggerType::GravenInnocenceCampFinishLevel;
    let in_limit_time = WatcherTriggerType::FleurFairDungeonFinishInLimitTime;
    let finish_difficulty = WatcherTriggerType::LeyLineChallengeFinishDifficulty;
    let zero_level = TriggerConfig {
        trigger: TypeName::Known(WatcherTriggerType::PlayerLevel),
        params: [&*ZERO_WATCHER_LEVEL.to_string(), "", "", "", ""].map(Box::from),
    };
    let watchers = vec![
        watcher_row(WATCHER, "", false),
        watcher_row(AUTO_WATCHER, &AUTO_PARAM.to_string(), true),
        disused,
        mixed,
        watcher_row(OTHER_WATCHER, "", false),
        exhibition_watcher(SUMMER_ACCUMULATE, accumulable, [SUMMER_VALUE, 0], 3),
        exhibition_watcher(SUMMER_SETTLE, settle, [SUMMER_RUN, 10], 2),
        exhibition_watcher(SUMMER_NURSERY, accumulable, [NURSERY_LEVEL, 0], 5),
        ActivityWatcherRow {
            trigger_config: zero_level.clone(),
            progress: 0,
            ..watcher_row(ZERO_WATCHER, "", false)
        },
        ActivityWatcherRow {
            trigger_config: zero_level,
            progress: 0,
            ..watcher_row(ZERO_AUTO_WATCHER, "", true)
        },
        exhibition_watcher(AMUSEMENT_WATCHER, stage, [AMUSEMENT_STAGE, 0], 1),
        exhibition_watcher(BOUNCE_SCORE_WATCHER, bounce, [BOUNCE_GALLERY, 1600], 1),
        exhibition_watcher(LATE_BOUNCE_WATCHER, bounce, [LATE_BOUNCE_GALLERY, 2100], 1),
        exhibition_watcher(V2_ROOM_WATCHER, room, [V2_ROOM_GALLERY, 0], 1),
        exhibition_watcher(V2_HARD_ROOM_WATCHER, room, [V2_ROOM_GALLERY, HARD], 1),
        exhibition_watcher(HILICHURL_DAY_WATCHER, finish_level, [2, 0], 1),
        exhibition_watcher(HILICHURL_ANY_WATCHER, finish_level, [0, 0], 3),
        exhibition_watcher(FUNGUS_CAPTURE_WATCHER, capture, [1, 0], 2),
        exhibition_watcher(FUNGUS_CULTIVATE_WATCHER, cultivate, [1, 0], 2),
        exhibition_watcher(FUNGUS_OTHER_CULTIVATE_WATCHER, cultivate, [2, 0], 1),
        exhibition_watcher(FUNGUS_CULTIVATE_STEP_WATCHER, cultivate, [1, 7], 2),
        exhibition_watcher(
            FUNGUS_TRAINING_SCORE_WATCHER,
            WatcherTriggerType::FungusFighterTrainingReachScore,
            [TRAINING_DUNGEON.0, 3_000],
            1,
        ),
        exhibition_watcher(VINTAGE_CAMP_WATCHER, finish_camp, [2, 0], 2),
        exhibition_watcher(VINTAGE_DECO_WATCHER, collect_deco, [3, 0], 1),
        exhibition_watcher(VINTAGE_DECORATION_WATCHER, decoration, [5, 0], 1),
        exhibition_watcher(GEAR_LEVEL_WATCHER, gear_level, [1, 0], 1),
        exhibition_watcher(GEAR_PICTURE_WATCHER, gear_picture, [0, 0], 1),
        exhibition_watcher(GACHA_STAGE_WATCHER, gacha_stage, [1, 0], 1),
        exhibition_watcher(GACHA_MAKE_WATCHER, gacha_make, [0, 0], 2),
        exhibition_watcher(GACHA_GET_WATCHER, gacha_get, [0, 0], 3),
        exhibition_watcher(GACHA_CONVERT_WATCHER, gacha_convert, [0, 0], 2),
        exhibition_watcher(VINTAGE_COIN_WATCHER, coin_a, [5_000, 0], 1),
        exhibition_watcher(HUNTING_SCORE_WATCHER, hunting_score, [500, 0], 1),
        exhibition_watcher(HUNTING_BOSS_WATCHER, hunting_boss, [0, 0], 1),
        exhibition_watcher(HUNTING_WEAK_WATCHER, hunting_weak, [3, 0], 1),
        exhibition_watcher(IRODORI_THEME_WATCHER, flower_theme, [3, 0], 2),
        master_watcher(MASTER_FINISH_WATCHER, ["1", "2", "1", "60"], 1),
        master_watcher(MASTER_TRY_WATCHER, ["1", "1", "0", ""], 5),
        params_watcher(CHESS_SCORE_WATCHER, chess_score, &["1", "0", "300"], 1),
        params_watcher(CHESS_HARD_SCORE_WATCHER, chess_score, &["1", "1", "100"], 1),
        params_watcher(SNOWMAN_WATCHER, snowman, &["2"], 2),
        ActivityWatcherRow {
            trigger_config: finish_delivery,
            progress: 9,
            ..watcher_row(DELIVERY_FINISH_WATCHER, "", false)
        },
        exhibition_watcher(SLAB_ALL_CAMP_WATCHER, all_camp, [SLAB, 1], 1),
        exhibition_watcher(CHESS_LEVEL_WATCHER, chess_level, [2, 0], 1),
        exhibition_watcher(RACE_WATCHERS[0], sprint_boat, [RACE_GROUP.0, 0], 10_000),
        exhibition_watcher(RACE_WATCHERS[1], sprint_boat, [RACE_GROUP.0, 0], 30_000),
        exhibition_watcher(
            LATE_RACE_WATCHER,
            sprint_boat,
            [LATE_RACE_GROUP.0, 0],
            10_000,
        ),
        exhibition_watcher(FLEUR_SECTION_WATCHER, in_limit_time, [0, 0], 1),
        exhibition_watcher(FLEUR_LATE_SECTION_WATCHER, in_limit_time, [0, 0], 1),
        exhibition_watcher(GRAVEN_CAMP_WATCHERS[0], camp_level, [1, 0], 1),
        exhibition_watcher(GRAVEN_CAMP_WATCHERS[1], camp_level, [2, 0], 1),
        graven_photo_watcher(),
        seelie_watcher(SEELIE_REGION_WATCHERS[0], 1),
        seelie_watcher(SEELIE_REGION_WATCHERS[1], 2),
        exhibition_watcher(SLAB_OTHER_SCHEDULE_WATCHER, all_camp, [SLAB, 2], 1),
        exhibition_watcher(EFFIGY_SCORE_WATCHER, effigy_score, [0, 0], 100_000),
        exhibition_watcher(SLAB_LOOP_SCORE_WATCHER, loop_score, [SLAB, 1], 100_000),
        exhibition_watcher(
            SLAB_OTHER_LOOP_SCORE_WATCHER,
            loop_score,
            [SLAB, 2],
            100_000,
        ),
        exhibition_watcher(EXPEDITION_FINISH_WATCHER, expedition_finish, [0, 0], 100),
        exhibition_watcher(
            CRYSTAL_LEVEL_WATCHER,
            WatcherTriggerType::CrystalLinkLevelScoreReach,
            [CRYSTAL_LEVEL, 500],
            1,
        ),
        exhibition_watcher(
            CRYSTAL_TOTAL_WATCHER,
            WatcherTriggerType::CrystalLinkTotalMaxScoreReach,
            [0, 0],
            100_000,
        ),
        exhibition_watcher(
            SPRAY_WATCHER,
            WatcherTriggerType::InstableSprayReachScore,
            [SPRAY_STAGE, 1000],
            1,
        ),
        arena_watcher(ARENA_NORMAL_WATCHERS[0], ARENA_INDEXES[0]),
        arena_watcher(ARENA_NORMAL_WATCHERS[1], ARENA_INDEXES[1]),
        arena_watcher(1_503_405, ARENA_OTHER_SCHEDULE_INDEX),
        exhibition_watcher(LEY_LINE_HARD_WATCHER, finish_difficulty, [3, 0], 1),
        exhibition_watcher(LEY_LINE_TIMED_WATCHER, finish_difficulty, [6, 180], 1),
        ActivityWatcherRow {
            trigger_config: TriggerConfig {
                trigger: TypeName::Known(WatcherTriggerType::LeyLineChallengeConsumeResin),
                params: Default::default(),
            },
            progress: 1200,
            ..watcher_row(LEY_LINE_RESIN_WATCHER, "", false)
        },
        watcher_row(PVE_STAGE_WATCHER, "", false),
        watcher_row(PVE_LAST_WATCHER, "", false),
        watcher_row(INFINITE_STAGE_WATCHER, "", false),
        watcher_row(INFINITE_LAST_WATCHER, "", false),
        watcher_row(PUZZLE_STAGE_WATCHER, "", false),
        watcher_row(PUZZLE_LAST_WATCHER, "", false),
    ];
    let score = |id, score, reward_id| ScoreRewardRow {
        id,
        activity_id: BANNER,
        score,
        reward_id,
    };
    let tip = |push_tips_id, activity_id| ActivityPushTipsRow {
        push_tips_id,
        activity_id,
    };
    let tips = vec![tip(PUSH_TIP, BANNER), tip(OTHER_PUSH_TIP, OTHER)];
    let challenge = |id: u32, reward_id| ExpeditionChallengeRow {
        id,
        group_id: CHALLENGE_GROUPS[id as usize - 1],
        unlock_time: (id - 1) * 24,
        reward_id,
    };
    let challenges = vec![
        challenge(1, FIVE_GEMS),
        challenge(2, MIXED_REWARD),
        challenge(3, FIVE_GEMS),
    ];

    let present = |present_id: u32, open_order, open_day, reward_id| VintagePresentRow {
        present_id,
        open_order,
        open_day,
        group_id_list: vec![PRESENT_GROUPS[present_id as usize - 1]],
        reward_id,
    };
    let presents = vec![
        present(1, 1, 1, FIVE_GEMS),
        present(2, 1, 1, MIXED_REWARD),
        present(3, 2, 3, FIVE_GEMS),
    ];
    let stage = |stage_id: u32| LuminanceStageRow {
        stage_id,
        bundle_id: STAGE_BUNDLES[stage_id as usize - 1],
        day_index: stage_id,
    };
    let stages = vec![stage(1), stage(2), stage(3)];
    let region = |id: u32, open_day, chest_group_id| TreasureSeelieRegionRow {
        id,
        schedule_id: SEELIE_SCHEDULE,
        open_day,
        chest_group_id,
        chest_config_id_list: SEELIE_CHESTS[id as usize - 1].to_vec(),
    };
    let regions = vec![
        region(1, 1, SEELIE_GROUPS[0]),
        region(2, 2, SEELIE_GROUPS[1]),
    ];
    let hunt_region = |id: u32, chest_group_id| TreasureHuntV4RegionRow {
        id,
        open_day: id,
        chest_group_id,
        chest_config_id_list: HUNT_V4_CHESTS[id as usize - 1].to_vec(),
    };
    let hunt_regions = vec![
        hunt_region(1, HUNT_V4_GROUPS[0]),
        hunt_region(2, HUNT_V4_GROUPS[1]),
    ];
    let signal = |id: u32, mist_zone_id, relative_order| SummerTimeFloatSignalRow {
        id,
        group_id: SIGNAL_GROUPS[(id as usize + 1) % 2],
        config_id: ConfigId(id * 1000 + 70_001),
        mist_zone_id,
        is_transfer_anchor: id == SIGNAL_ANCHOR,
        relative_order,
    };
    let signals = vec![
        signal(1, 1, 1),
        signal(2, 1, 2),
        signal(3, 1, 3),
        signal(SIGNAL_ANCHOR, 1, 4),
        signal(5, 2, 2),
        signal(6, 2, 1),
    ];
    let camp = |id: u32, open_stage_id, open_order, open_day| VintageCampRow {
        id,
        group_bundle_id: VINTAGE_CAMP_BUNDLES[id as usize - 1],
        open_day,
        open_order,
        open_stage_id,
    };
    let camps = vec![camp(1, 1, 1, 1), camp(2, 1, 2, 1), camp(3, 2, 1, 3)];

    let kind = |activity_id, activity_type| NewActivityRow {
        activity_id,
        activity_type: TypeName::Known(activity_type),
        ..NewActivityRow::default()
    };
    let with_conds = |activity_id, activity_type, cond_group| NewActivityRow {
        cond_group,
        ..kind(activity_id, activity_type)
    };
    let with_watchers = |activity_id, activity_type, watchers| NewActivityRow {
        watchers,
        ..kind(activity_id, activity_type)
    };
    let activities = vec![
        banner,
        other,
        zero_banner,
        summer,
        with_watchers(EFFIGY, NewActivityType::Effigy, vec![EFFIGY_SCORE_WATCHER]),
        with_watchers(
            EFFIGY_V2,
            NewActivityType::EffigyChallengeV2,
            vec![V2_ROOM_WATCHER, V2_HARD_ROOM_WATCHER],
        ),
        NewActivityRow {
            cond_group: vec![COND_SLAB_DAY_TWO],
            ..with_watchers(
                SLAB,
                NewActivityType::ChannelerSlab,
                vec![
                    SLAB_ALL_CAMP_WATCHER,
                    SLAB_OTHER_SCHEDULE_WATCHER,
                    SLAB_LOOP_SCORE_WATCHER,
                    SLAB_OTHER_LOOP_SCORE_WATCHER,
                ],
            )
        },
        with_watchers(
            AMUSEMENT,
            NewActivityType::CharAmusement,
            vec![AMUSEMENT_WATCHER],
        ),
        with_watchers(
            EXPEDITION,
            NewActivityType::Expedition,
            vec![EXPEDITION_FINISH_WATCHER],
        ),
        with_watchers(
            CRYSTAL_LINK,
            NewActivityType::CrystalLink,
            vec![CRYSTAL_LEVEL_WATCHER, CRYSTAL_TOTAL_WATCHER],
        ),
        with_watchers(
            INSTABLE_SPRAY,
            NewActivityType::InstableSpray,
            vec![SPRAY_WATCHER],
        ),
        kind(BOUNCE, NewActivityType::BounceConjuring),
        kind(CRUCIBLE, NewActivityType::Crucible),
        kind(LATE_CRUCIBLE, NewActivityType::Crucible),
        kind(GCG_FESTIVAL, NewActivityType::GcgFestival),
        kind(GCG_AUTO_BATTLE_CARD, NewActivityType::GcgAutoBattleCard),
        with_conds(
            WATER_SPIRIT,
            NewActivityType::WaterSpiritChallenge,
            vec![COND_SEARCH_FINISHED, COND_PLAY_FINISHED],
        ),
        with_conds(SEARCH_DIG, NewActivityType::Dig, vec![COND_SEARCH_PLAY]),
        with_conds(
            DRAGONSPINE,
            NewActivityType::Dragonspine,
            vec![COND_SCENE_PLAY_OPEN],
        ),
        with_watchers(GCG_PVE, NewActivityType::GcgPve, vec![PVE_LAST_WATCHER]),
        with_watchers(
            GCG_PVE_INFINITE,
            NewActivityType::GcgPveInfinite,
            vec![INFINITE_LAST_WATCHER],
        ),
        with_watchers(
            GCG_PVE_PUZZLE,
            NewActivityType::GcgPvePuzzle,
            vec![PUZZLE_LAST_WATCHER],
        ),
        with_watchers(
            LEY_LINE,
            NewActivityType::LeyLineChallenge,
            vec![
                LEY_LINE_HARD_WATCHER,
                LEY_LINE_TIMED_WATCHER,
                LEY_LINE_RESIN_WATCHER,
            ],
        ),
        kind(LANTERN, NewActivityType::SeaLamp24),
        kind(BLESSING, NewActivityType::Blessing),
        kind(HIDE_AND_SEEK, NewActivityType::Hideandseek),
        kind(COIN_COLLECT, NewActivityType::CoinCollect),
        kind(FLEUR_FAIR, NewActivityType::FleurFair),
        with_watchers(
            GRAVEN,
            NewActivityType::GravenInnocence,
            [GRAVEN_CAMP_WATCHERS.as_slice(), &[GRAVEN_PHOTO_WATCHER]].concat(),
        ),
        with_conds(GROUPED_DIG, NewActivityType::Dig, vec![DIG_COND_GROUP]),
        NewActivityRow {
            watchers: vec![
                VINTAGE_CAMP_WATCHER,
                VINTAGE_DECO_WATCHER,
                VINTAGE_DECORATION_WATCHER,
                VINTAGE_COIN_WATCHER,
                HUNTING_SCORE_WATCHER,
                HUNTING_BOSS_WATCHER,
                HUNTING_WEAK_WATCHER,
            ],
            ..with_conds(
                VINTAGE,
                NewActivityType::Vintage,
                vec![COND_SEEK, COND_CAMP_BUNDLE, COND_COIN_A],
            )
        },
        with_conds(
            LUMINANCE,
            NewActivityType::LuminanceStoneChallenge,
            vec![COND_STAGE_TWO, COND_STAGE_TWO_UP, COND_FINAL_GALLERY],
        ),
        kind(MIST_TRIAL, NewActivityType::Misttrial),
        with_watchers(
            ARENA,
            NewActivityType::ArenaChallenge,
            ARENA_NORMAL_WATCHERS.to_vec(),
        ),
        with_watchers(
            FUNGUS,
            NewActivityType::FungusFighter,
            vec![
                FUNGUS_CAPTURE_WATCHER,
                FUNGUS_CULTIVATE_WATCHER,
                FUNGUS_OTHER_CULTIVATE_WATCHER,
                FUNGUS_CULTIVATE_STEP_WATCHER,
                FUNGUS_TRAINING_SCORE_WATCHER,
            ],
        ),
        with_watchers(
            SEELIE,
            NewActivityType::TreasureSeelie,
            SEELIE_REGION_WATCHERS.to_vec(),
        ),
        with_watchers(
            SUMMER_TIME,
            NewActivityType::SummerTime,
            vec![RACE_WATCHERS[0], RACE_WATCHERS[1], LATE_RACE_WATCHER],
        ),
        kind(TREASURE_MAP, NewActivityType::TreasureMap),
        kind(HUNT_V4, NewActivityType::TreasureHuntV4),
        NewActivityRow {
            watchers: vec![SNOWMAN_WATCHER],
            ..with_conds(
                WINTER_CAMP,
                NewActivityType::WinterCamp,
                vec![COND_WINTER_OPEN, COND_WINTER_CLOSE],
            )
        },
        NewActivityRow {
            watchers: vec![HILICHURL_DAY_WATCHER, HILICHURL_ANY_WATCHER],
            ..with_conds(
                HILICHURL,
                NewActivityType::FindHilichurl,
                vec![COND_HILICHURL_TWO, COND_HILICHURL_CLOSE],
            )
        },
        with_watchers(
            DELIVERY,
            NewActivityType::Delivery,
            vec![DELIVERY_FINISH_WATCHER],
        ),
        NewActivityRow {
            watchers: vec![
                IRODORI_THEME_WATCHER,
                MASTER_FINISH_WATCHER,
                MASTER_TRY_WATCHER,
                CHESS_SCORE_WATCHER,
                CHESS_HARD_SCORE_WATCHER,
            ],
            ..with_conds(
                IRODORI,
                NewActivityType::Irodori,
                vec![COND_IRODORI_CHESS, COND_IRODORI_MASTER],
            )
        },
        NewActivityRow {
            watchers: vec![CHESS_LEVEL_WATCHER],
            ..with_conds(CHESS, NewActivityType::Chess, vec![COND_CHESS_CLOSE])
        },
        kind(TRIAL_AVATAR, NewActivityType::TrialAvatar),
        with_watchers(
            GEAR,
            NewActivityType::Gear,
            vec![GEAR_LEVEL_WATCHER, GEAR_PICTURE_WATCHER],
        ),
        NewActivityRow {
            watchers: vec![
                GACHA_STAGE_WATCHER,
                GACHA_MAKE_WATCHER,
                GACHA_GET_WATCHER,
                GACHA_CONVERT_WATCHER,
            ],
            ..with_conds(
                GACHA,
                NewActivityType::Gacha,
                vec![GACHA_OPEN_CONDS[0], GACHA_OPEN_CONDS[1], COND_GACHA_ROBOT],
            )
        },
    ];
    let level =
        |id, schedule_id, dungeon_id, open_day, trial_avatar_id_list| ActivityMistTrialLevelRow {
            id,
            schedule_id,
            dungeon_id,
            server_global_value_key: "SGV_ABILITY_Mist_Level".to_owned(),
            open_day,
            trial_avatar_id_list,
            statistics_id_list: Vec::new(),
        };
    let [first_pick, second_pick] = MIST_TRIAL_PICKS;
    let level_picks = vec![
        first_pick,
        second_pick,
        MIST_TRIAL_OTHER_SCHEDULE,
        MIST_TRIAL_NO_TRIAL,
    ];
    let levels = vec![
        level(MIST_TRIAL_LEVEL, 1, MIST_TRIAL_DUNGEON, 1, level_picks),
        level(
            MIST_TRIAL_LATE_LEVEL,
            1,
            DungeonId(7102),
            3,
            vec![first_pick],
        ),
        level(
            18,
            2,
            MIST_TRIAL_DUNGEON,
            1,
            vec![MIST_TRIAL_OTHER_SCHEDULE],
        ),
    ];
    let mist_avatar = |id, schedule_id, trial_avatar_id| ActivityMistTrialAvatarRow {
        id,
        schedule_id,
        trial_avatar_id,
    };
    let [first_trial, second_trial] = MIST_TRIAL_TRIALS;
    let mist_avatars = vec![
        mist_avatar(first_pick, 1, first_trial),
        mist_avatar(second_pick, 1, second_trial),
        mist_avatar(MIST_TRIAL_OTHER_SCHEDULE, 2, 1003),
        mist_avatar(MIST_TRIAL_NO_TRIAL, 1, 9999),
    ];

    let hilichurl = FindHilichurlRow {
        activity_id: HILICHURL,
        level_ids: vec![2, 1],
        assignment_id_list: vec![14, 11, 13, 12],
        end_quest_id: 70_025,
    };
    let assignment = |id, day_index, index, quest_id| FindHilichurlAssignmentRow {
        id,
        day_index,
        index,
        quest_id,
    };
    let [day_one_first, day_one_second, day_two_first, day_two_second] =
        HILICHURL_ASSIGNMENT_QUESTS;
    let assignments = vec![
        assignment(11, 1, 2, day_one_second),
        assignment(12, 1, 1, day_one_first),
        assignment(13, 2, 3, day_two_first),
        assignment(14, 2, 4, day_two_second),
        assignment(15, 1, 0, 70_099),
    ];
    let hilichurl_level = |id, group_id| FindHilichurlLevelRow {
        id,
        day_index: id,
        group_id,
    };
    let [first_group, second_group] = HILICHURL_GROUPS;
    let hilichurl_levels = vec![
        hilichurl_level(1, first_group),
        hilichurl_level(2, second_group),
    ];

    let dig_cond_group = ActivityCondGroupRow {
        cond_group_id: DIG_COND_GROUP,
        cond_ids: vec![COND_DIG_BUNDLE],
    };

    ActivityTables {
        activities: Table::from_rows("activities", activities).unwrap(),
        mist_trial_levels: Table::from_rows("mist trial levels", levels).unwrap(),
        mist_trial_avatars: Table::from_rows("mist trial avatars", mist_avatars).unwrap(),
        conds: Table::from_rows("conds", conds).unwrap(),
        cond_groups: Table::from_rows("cond groups", vec![dig_cond_group]).unwrap(),
        watchers: Table::from_rows("watchers", watchers).unwrap(),
        score_rewards: Table::from_rows(
            "score rewards",
            vec![
                score(SCORE_100, 100, FIVE_GEMS),
                score(SCORE_200, 200, WATCHER_REWARD),
            ],
        )
        .unwrap(),
        score_limits: Table::from_rows("score limits", vec![score_limit_300()]).unwrap(),
        push_tips: Table::from_rows("push tips", tips).unwrap(),
        expedition_challenges: Table::from_rows("challenges", challenges).unwrap(),
        expedition_paths: Table::from_rows("paths", expedition_paths()).unwrap(),
        expedition_difficulties: Table::from_rows("difficulties", expedition_difficulties())
            .unwrap(),
        expedition_bonuses: Table::from_rows("bonuses", expedition_bonuses()).unwrap(),
        expedition_marks: Table::from_rows("marks", expedition_marks()).unwrap(),
        vintage_presents: Table::from_rows("presents", presents).unwrap(),
        vintage_camps: Table::from_rows("vintage camps", camps).unwrap(),
        vintage_decos: Table::from_rows("vintage decos", vec![vintage_deco()]).unwrap(),
        vintage_hunts: Table::from_rows("vintage hunts", vintage_hunts()).unwrap(),
        vintage_bargains: Table::from_rows("vintage bargains", vintage_bargains()).unwrap(),
        vintage_deals: Table::from_rows("vintage deals", vintage_deals()).unwrap(),
        luminance_stages: Table::from_rows("stages", stages).unwrap(),
        luminance_overalls: Table::from_rows("overalls", vec![luminance_overall()]).unwrap(),
        treasure_seelie_regions: Table::from_rows("regions", regions).unwrap(),
        treasure_hunt_v4_regions: Table::from_rows("hunt regions", hunt_regions).unwrap(),
        summer_time_float_signals: Table::from_rows("float signals", signals).unwrap(),
        effigy: effigy_tables(),
        slab: slab_tables(),
        bounce_conjuring: bounce_conjuring_tables(),
        char_amusement: char_amusement_tables(),
        crystal_link: crystal_link_tables(),
        chess: chess_tables(),
        fungus: fungus_tables(),
        gacha_activity: gacha_activity_tables(),
        gear: gear_tables(),
        find_hilichurls: Table::from_rows("hilichurls", vec![hilichurl]).unwrap(),
        find_hilichurl_levels: Table::from_rows("hilichurl levels", hilichurl_levels).unwrap(),
        find_hilichurl_assignments: Table::from_rows("assignments", assignments).unwrap(),
        day_execs: MultiTable::from_rows("day execs", fleur_fair_execs()),
        fleur_fair_dungeons: fleur_fair_sections(),
        summer_time_races: Table::from_rows("races", summer_time_races()).unwrap(),
        summer_time_previews: Table::from_rows("summer previews", vec![summer_time_preview()])
            .unwrap(),
        fleur_fair_chapters: fleur_fair_chapters(),
        fleur_fair_minigames: fleur_fair_minigames(),
        fleur_fair_previews: Table::from_rows("previews", vec![fleur_fair_preview()]).unwrap(),
        music_game_basics: music_game_basics(),
        music_infos: Table::from_rows("music infos", vec![music_info()]).unwrap(),
        graven_camp_stages: graven_camp_stages(),
        graven_camp_levels: graven_camp_levels(),
        graven_race_levels: Table::from_rows("races", vec![graven_race()]).unwrap(),
        graven_photo_stages: Table::from_rows("photos", vec![graven_photo()]).unwrap(),
        graven_carve_stages: Table::from_rows("carves", vec![graven_carve()]).unwrap(),
        graven_overalls: Table::from_rows("graven", vec![graven_overall()]).unwrap(),
        graven_photo_objects: graven_photo_objects(),
        treasure_map: treasure_map_tables(),
        winter_camp: winter_camp_tables(),
        hide_and_seek: hide_and_seek_tables(),
        exhibition: exhibition_tables(),
        ley_line: ley_line_tables(),
        salvage: salvage_tables(),
        delivery: delivery_tables(),
        sales: Table::from_rows("sales", sales()).unwrap(),
        irodori_flower_themes: Table::from_rows("flower themes", flower_themes()).unwrap(),
        irodori_flower_groups: Table::from_rows("flower groups", flower_groups()).unwrap(),
        irodori_master_levels: Table::from_rows(
            "irodori master levels",
            vec![IrodoriMasterLevelRow {
                id: 1,
                scene_id: SceneId(3),
                group_id: MASTER_GROUP,
                point_id: MASTER_POINT,
                gallery_id: MASTER_GALLERY,
                trial_avatar_list: MASTER_TRIALS.to_vec(),
            }],
        )
        .unwrap(),
        irodori_poetry: poetry_tables(),
        irodori_chess: irodori_chess_tables(),
        arena_challenges: Table::from_rows("arena challenges", arena_challenges()).unwrap(),
        trial_avatar: trial_avatar_tables(),
        coin_collect_levels: Table::from_rows("coin collect levels", coin_collect_levels())
            .unwrap(),
        instable_spray_stages: Table::from_rows("spray stages", spray_stages()).unwrap(),
        instable_spray_difficulties: Table::from_rows("spray difficulties", spray_difficulties())
            .unwrap(),
        instable_spray_levels: Table::from_rows("spray levels", spray_levels()).unwrap(),
        instable_spray_buffs: Table::from_rows("spray buffs", spray_buffs()).unwrap(),
        ability_groups: Table::from_rows("ability groups", ability_groups()).unwrap(),
        mechanicus_difficulties: Table::from_rows("difficulties", mechanicus_difficulties())
            .unwrap(),
        ..ActivityTables::default()
    }
}

fn mechanicus_difficulties() -> Vec<MechanicusDifficultyRow> {
    let difficulty = |level, dungeons: &[DungeonId]| MechanicusDifficultyRow {
        level,
        dungeon_list: dungeons.iter().map(|dungeon| dungeon.0).collect(),
    };

    vec![
        difficulty(3, &[MECHANICUS_DUNGEON, MECHANICUS_LATE_DUNGEON]),
        difficulty(9999, &[MECHANICUS_TEACH_DUNGEON]),
    ]
}

/// `BANNER`'s two named rows among its 7.2-shaped and avatarless ones, out of index order.
fn ability_groups() -> Vec<ActivityAbilityGroupRow> {
    let row = |index, activity_id, avatar_id, ability_group: &str| ActivityAbilityGroupRow {
        index,
        activity_id,
        avatar_id: AvatarId(avatar_id),
        ability_group: ability_group.to_owned(),
    };
    vec![
        row(4, BANNER, BANNER_SECOND_AVATAR.0, BANNER_SECOND_GROUP),
        row(1, BANNER, BANNER_AVATAR.0, BANNER_AVATAR_GROUP),
        row(2, BANNER, 10_000_033, ""),
        row(3, BANNER, 0, "ActivityAbility_Test_NoAvatar"),
        row(5, OTHER + 1, 10_000_031, "ActivityAbility_Test_Elsewhere"),
    ]
}

/// Hard map 5 opens at score 100, level 2 a day late; maps pool cards 7-9 (2, 3, 1) up to 5.
fn irodori_chess_tables() -> IrodoriChessTables {
    let map = |map_id, dungeon_id: DungeonId| IrodoriChessMapRow {
        map_id,
        dungeon_id: dungeon_id.0,
        card_pool: vec![7, 8, 9],
        total_card_points: 5,
        ..IrodoriChessMapRow::default()
    };
    let level = |level_id, normal_map_id, hard_map_id| IrodoriChessLevelRow {
        level_id,
        normal_map_id,
        hard_map_id,
        unlock_hard_score: 100,
        ..IrodoriChessLevelRow::default()
    };
    let card = |card_id, cost_points| IrodoriChessCardRow {
        card_id,
        cost_points,
        ..IrodoriChessCardRow::default()
    };
    let maps = vec![
        map(1, IRODORI_DUNGEON),
        map(2, IRODORI_DUNGEON),
        map(5, IRODORI_HARD_DUNGEON),
        map(6, IRODORI_HARD_DUNGEON),
    ];
    let levels = vec![level(1, 1, 5), level(2, 2, 6)];
    let cards = vec![card(7, 2), card(8, 3), card(9, 1), card(10, 1)];
    IrodoriChessTables {
        maps: Table::from_rows("irodori chess maps", maps).unwrap(),
        levels: Table::from_rows("irodori chess levels", levels).unwrap(),
        cards: Table::from_rows("irodori chess cards", cards).unwrap(),
        ..IrodoriChessTables::default()
    }
}

/// Group 1 takes two slots; groups 2 to 4 are stripped.
fn flower_groups() -> Vec<IrodoriFlowerGroupRow> {
    let slot = |slot_identifier: &str, config_id| IrodoriFlowerSlot {
        slot_identifier: slot_identifier.to_owned(),
        config_id,
    };
    let answer = vec![slot("FrontScene", 10_001), slot("VitalFlower1", 10_014)];
    let group = |group_id, flower_list| IrodoriFlowerGroupRow {
        group_id,
        flower_list,
    };
    let stripped = (2..=4).map(|group_id| group(group_id, Vec::new()));
    std::iter::once(group(1, answer)).chain(stripped).collect()
}

fn coin_collect_levels() -> Vec<CoinCollectLevelRow> {
    let level = |id, skill_no_list| CoinCollectLevelRow {
        id,
        skill_no_list,
        ..CoinCollectLevelRow::default()
    };
    vec![level(1, vec![3, 1]), level(2, Vec::new())]
}

fn bounce_conjuring_tables() -> BounceConjuringTables {
    let chapter = |chapter_id, gallery_id, open_day, watcher| BounceConjuringChapterRow {
        chapter_id,
        gallery_id,
        open_day,
        watcher_id_list: vec![watcher],
    };
    let chapters = vec![
        chapter(1, BOUNCE_GALLERY, 1, BOUNCE_SCORE_WATCHER),
        chapter(2, LATE_BOUNCE_GALLERY, 3, LATE_BOUNCE_WATCHER),
    ];
    let preview = BounceConjuringPreviewRow {
        id: 1,
        activity_id: BOUNCE,
        activity_stay_time: 10,
    };

    BounceConjuringTables {
        chapters: Table::from_rows("bounce chapters", chapters).unwrap(),
        previews: Table::from_rows("bounce previews", vec![preview]).unwrap(),
    }
}

/// Schedule 1 lists `TRIAL_INDEXES`, schedule 2 `TRIAL_OTHER_INDEX`.
fn expedition_paths() -> Vec<ExpeditionPathRow> {
    let path = |id, difficulty_id, element: ElementType| ExpeditionPathRow {
        id,
        difficulty_id,
        super_element: vec![element.code()],
        level_reward_list: PATH_LEVEL_REWARDS.to_vec(),
    };
    let easy = EASY_PATHS.map(|id| path(id, 1, ElementType::Fire));
    let hard = HARD_PATHS.map(|id| path(id, 2, ElementType::Electric));

    easy.into_iter().chain(hard).collect()
}

/// Easy: 12 hours, coef 0.3, one a day; hard: 10 hours, coef 0.5, two a day; both 2 to 3 avatars.
fn expedition_difficulties() -> Vec<ExpeditionDifficultyRow> {
    let difficulty = |id, need_hours, coef, refresh_count| ExpeditionDifficultyRow {
        id,
        need_hours,
        min_player: 2,
        max_player: 3,
        coef,
        refresh_count,
    };

    vec![difficulty(1, 12, 0.3, 1), difficulty(2, 10, 0.5, 2)]
}

fn expedition_bonuses() -> Vec<ExpeditionBonusRow> {
    let bonus = |id, avatar_level, probability| ExpeditionBonusRow {
        id,
        avatar_level,
        probability,
    };

    vec![bonus(1, 1, 0.2), bonus(2, 21, 0.4), bonus(3, 41, 0.5)]
}

fn expedition_marks() -> Vec<ExpeditionMarkRow> {
    let marks = EXPEDITION_MARKS.into_iter();
    marks.map(|id| ExpeditionMarkRow { id }).collect()
}

/// `EXPEDITION_AVATARS`, their two depots and energy skills.
fn expedition_avatar_rows() -> (
    Vec<AvatarRow>,
    Vec<AvatarSkillDepotRow>,
    Vec<AvatarSkillRow>,
) {
    let avatars = EXPEDITION_AVATARS.iter().enumerate().map(|(at, &id)| {
        let depot = if at % 2 == 0 {
            PYRO_DEPOT
        } else {
            ELECTRO_DEPOT
        };
        AvatarRow {
            id,
            skill_depot_id: depot,
            initial_weapon: AVATAR_WEAPON,
            ..AvatarRow::default()
        }
    });
    let depot = |id: SkillDepotId| AvatarSkillDepotRow {
        id,
        energy_skill: SkillId(id.0 * 100),
        ..AvatarSkillDepotRow::default()
    };
    let skill = |depot: SkillDepotId, cost_elem_type| AvatarSkillRow {
        id: SkillId(depot.0 * 100),
        cost_elem_type,
        ..AvatarSkillRow::default()
    };
    let depots = vec![depot(PYRO_DEPOT), depot(ELECTRO_DEPOT)];
    let skills = vec![
        skill(PYRO_DEPOT, ElementType::Fire),
        skill(ELECTRO_DEPOT, ElementType::Electric),
    ];

    (avatars.collect(), depots, skills)
}

fn trial_avatar_tables() -> TrialAvatarActivityTables {
    let schedule = |schedule_id, avatar_index_id_list, reward_id_list| TrialAvatarActivityRow {
        schedule_id,
        avatar_index_id_list,
        reward_id_list,
    };
    let [first, second] = TRIAL_INDEXES;
    let schedules = vec![
        schedule(
            1,
            vec![first, second, 0],
            vec![FIVE_GEMS, WATCHER_REWARD, RewardId(0)],
        ),
        schedule(2, vec![TRIAL_OTHER_INDEX], vec![FIVE_GEMS]),
    ];
    let trial =
        |trial_avatar_index_id, dungeon_id, battle_avatars_list: &str| TrialAvatarActivityDataRow {
            trial_avatar_index_id,
            dungeon_id,
            trial_avatar_id: TRIAL_TEAM[0],
            battle_avatars_list: battle_avatars_list.to_owned(),
        };
    let [first_dungeon, second_dungeon] = TRIAL_DUNGEONS;
    let trials = vec![
        trial(first, first_dungeon, "1001,1002"),
        trial(second, second_dungeon, "1002,x"),
        trial(TRIAL_OTHER_INDEX, TRIAL_OTHER_DUNGEON, "1003"),
    ];

    TrialAvatarActivityTables {
        schedules: Table::from_rows("trial avatar schedules", schedules).unwrap(),
        trials: Table::from_rows("trial avatar dungeons", trials).unwrap(),
    }
}

fn arena_challenges() -> Vec<ArenaChallengeRow> {
    let row = |id, schedule_id, (arena_challenge_id, arena_challenge_level), gallery_id| {
        ArenaChallengeRow {
            id,
            schedule_id,
            arena_challenge_id,
            arena_challenge_level,
            gallery_id,
            watcher_id: 1_503_400 + id,
            is_extra_level: false,
        }
    };
    let extra = |id, schedule_id, level, gallery_id| ArenaChallengeRow {
        is_extra_level: true,
        ..row(id, schedule_id, level, gallery_id)
    };
    vec![
        row(1, 1, (1, 1), ARENA_GALLERY),
        row(2, 1, (1, 2), ARENA_GALLERY),
        extra(3, 1, (1, ARENA_EXTRA_LEVEL), ARENA_EXTRA_GALLERY),
        row(4, 1, (2, 1), ARENA_SECOND_GALLERY),
        row(5, 2, (1, ARENA_OTHER_SCHEDULE_LEVEL), ARENA_GALLERY),
        extra(6, 1, (1, ARENA_NO_GALLERY_LEVEL), 9_999),
        extra(7, 1, (3, ARENA_EXTRA_LEVEL), ARENA_EXTRA_GALLERY),
    ]
}

/// Theme 4 unlocks on day 9, the rest on day 1; theme 5 has no group row.
fn flower_themes() -> Vec<IrodoriFlowerThemeRow> {
    let theme = |theme_id| IrodoriFlowerThemeRow {
        theme_id,
        gadget_id: FLOWER_SHELF + theme_id - 1,
        unlock_day: if theme_id == 4 { 9 } else { 1 },
        ..IrodoriFlowerThemeRow::default()
    };
    (1..=5).map(theme).collect()
}

/// Theme 1 scans gadgets 701 to 703 (2 to 3), theme 2 from day 2 monsters 801 and 802 (1 to 2);
/// line 212 has no row.
fn poetry_tables() -> IrodoriPoetryTables {
    let scan = |index_id_list: Vec<u32>, line_id| IrodoriPoetryScanConfig {
        index_id_list,
        line_id,
    };
    let gadgets = IrodoriPoetryRow {
        id: 1,
        unlock_day: 1,
        entity_type: IrodoriPoetryEntityType::Gather,
        scan_config_list: vec![scan(vec![701, 702], 111), scan(vec![703], 112)],
        main_quest_id: POETRY_MAIN,
        min_inspiration: 2,
        inspiration_limit: 3,
    };
    let monsters = IrodoriPoetryRow {
        id: 2,
        unlock_day: 2,
        entity_type: IrodoriPoetryEntityType::Monster,
        scan_config_list: vec![scan(vec![801], 211), scan(vec![802], 212)],
        main_quest_id: MainQuestId(POETRY_MAIN.0 + 1),
        min_inspiration: 1,
        inspiration_limit: 2,
    };
    let line = |id, var| IrodoriPoetryLineRow { id, var };
    let lines = vec![line(111, 2), line(112, 1), line(211, 4)];
    IrodoriPoetryTables {
        themes: Table::from_rows("poetry themes", vec![gadgets, monsters]).unwrap(),
        lines: Table::from_rows("poetry lines", lines).unwrap(),
    }
}

fn sales() -> Vec<ActivitySaleRow> {
    let sale = |id, weapon: ItemId, ratio: &str| ActivitySaleRow {
        id,
        sale_type: TypeName::Known(NewActivitySaleType::WeaponUpgrade),
        sale_param: vec![weapon.0.to_string(), ratio.to_owned()],
    };

    vec![
        sale(VAR_SALE, SALE_WEAPON, "1.5"),
        sale(DOUBLE_SALE, SALE_WEAPON, "2.0"),
        sale(HALF_SALE, HALF_SALE_WEAPON, "0.5"),
    ]
}

fn vintage_bargains() -> Vec<VintageBargainRow> {
    vec![VintageBargainRow {
        bargain_id: MARKET_BARGAIN,
        quest_id: MARKET_QUEST,
        quest_item_id: MARKET_QUEST_ITEM,
        fail_coin_num: MARKET_FAIL_COIN,
    }]
}

/// Trader 30235 asks for 100001 and 100002, trader 30236 for 100001 as well.
fn vintage_deals() -> Vec<VintageDealRow> {
    let demand = |id, num| VintageTraderDemand {
        id,
        num,
        price: 140,
    };
    let deal = |item, trader_config| VintageDealRow {
        item_id: ItemId(item),
        trader_config,
    };

    vec![
        deal(100_001, vec![demand(30_235, 5), demand(30_236, 2)]),
        deal(100_002, vec![demand(30_235, 3)]),
    ]
}

fn vintage_hunts() -> Vec<VintageHuntingRow> {
    let stage = |id, gallery_id, point_id, quest_trigger_id, open_day| VintageHuntingRow {
        id,
        gallery_id,
        point_id,
        quest_trigger_id,
        open_day,
        ..VintageHuntingRow::default()
    };

    vec![
        VintageHuntingRow {
            group_id: HUNTING_GROUP,
            watcher_ids: vec![HUNTING_SCORE_WATCHER, 12_016_007],
            group_bundle_id_list: vec![HUNTING_BUNDLES[0]],
            ..stage(
                HUNTING_STAGE,
                HUNTING_GALLERY,
                HUNTING_POINT,
                HUNTING_TRIGGER,
                1,
            )
        },
        stage(HUNTING_LATE_STAGE, 27_002, PointId(81_020), 102, 4),
        VintageHuntingRow {
            watcher_ids: vec![HUNTING_BOSS_WATCHER, HUNTING_WEAK_WATCHER],
            group_bundle_id_list: vec![HUNTING_BUNDLES[1]],
            ..stage(HUNTING_BOSS_STAGE, 27_003, PointId(81_021), 103, 5)
        },
    ]
}

/// Keyed by `Harness::open`'s schedule 1.
fn vintage_deco() -> VintageDecoRow {
    VintageDecoRow {
        id: 1,
        furniture_ids: BOOTH_FURNITURE.to_vec(),
        edit_group_id_list: vec![BOOTH_GROUP],
    }
}

fn luminance_overall() -> LuminanceOverallRow {
    LuminanceOverallRow {
        id: 1,
        activity_id: LUMINANCE,
        final_gallery_id: LUMINANCE_FINAL_GALLERY,
    }
}

fn delivery_tables() -> DeliveryTables {
    let [fly, dash] = DELIVERY_WATCHERS;
    let [first, second, late] = DELIVERY_QUESTS;
    let schedule = DeliveryRow {
        schedule_id: DELIVERY_SCHEDULE,
        daily_config_id_list: vec![1, 2],
    };
    let quest = |delivery_quest_id: QuestId, watcher_id| {
        let index = DELIVERY_QUESTS
            .iter()
            .position(|&quest| quest == delivery_quest_id)
            .expect("a fixture delivery quest");
        DeliveryQuest {
            delivery_quest_id,
            parent_quest_id: DELIVERY_PARENTS[index],
            start_quest_id: DELIVERY_STARTS[index],
            talk_quest_id: DELIVERY_TALKS[index],
            watcher_id,
        }
    };
    let day = |daily_config_id, delivery_quest_config| DeliveryDayRow {
        daily_config_id,
        delivery_quest_config,
    };
    let days = vec![
        day(
            1,
            vec![quest(first, vec![fly]), quest(second, vec![fly, dash])],
        ),
        day(2, vec![quest(late, vec![dash])]),
    ];
    let watcher = |id, trigger| DeliveryWatcherRow {
        id,
        trigger_config: TriggerConfig {
            trigger: TypeName::Known(trigger),
            params: Default::default(),
        },
        progress: 1,
    };
    let watchers = vec![
        watcher(fly, WatcherTriggerType::Fly),
        watcher(dash, WatcherTriggerType::Dash),
    ];

    DeliveryTables {
        schedules: Table::from_rows("delivery schedules", vec![schedule]).unwrap(),
        days: Table::from_rows("delivery days", days).unwrap(),
        watchers: Table::from_rows("delivery watchers", watchers).unwrap(),
    }
}

/// Stage 1: two land bundles, a sea one and a carriage; 2: a land one and an escort; 3: a boss.
fn salvage_tables() -> SalvageTables {
    let [first_land, second_land, late_land] = SALVAGE_LAND;
    let stage = |stage_id: u32, land: &[u32], sea: &[u32]| SalvageStageRow {
        stage_id,
        unlock_cond_id: SALVAGE_UNLOCK_CONDS[stage_id as usize - 1],
        land_group_link_list: land.to_vec(),
        sea_group_link_list: sea.to_vec(),
        salvage_challenge_id_list: vec![stage_id],
        ..SalvageStageRow::default()
    };
    let stages = vec![
        stage(1, &[first_land, second_land], &[SALVAGE_SEA]),
        stage(2, &[late_land], &[]),
        stage(3, &[], &[]),
    ];

    let [carriage, escort, boss] = SALVAGE_CHALLENGES;
    let challenge = |id, play_type, group_link_id| SalvageChallengeRow {
        id,
        play_type,
        group_link_id,
    };
    let challenges = vec![
        challenge(1, SalvagePlayType::Carriage, carriage),
        challenge(2, SalvagePlayType::Escort, escort),
        challenge(3, SalvagePlayType::Boss, boss),
    ];

    SalvageTables {
        stages: Table::from_rows("salvage stages", stages).unwrap(),
        challenges: Table::from_rows("salvage challenges", challenges).unwrap(),
    }
}

fn treasure_map_tables() -> TreasureMapTables {
    let map = TreasureMapRow {
        activity_id: TREASURE_MAP,
        treasure_days: 10,
        reward_worktop_gadget_id: TREASURE_WORKTOP,
        bonus_challenge_index: TREASURE_BONUS_INDEX,
        ..TreasureMapRow::default()
    };
    let region = |id, group, unlock_day| TreasureMapRegionRow {
        id,
        group_list: vec![group],
        spot_num_list: vec![1],
        token_num_list: vec![TREASURE_SPOT_TOKENS],
        misc_drop_id: 200_020_004,
        misc_drop_prob_list: vec![250],
        unlock_day,
        token_num: TREASURE_SPOT_TOKENS,
        region_center: vec![100.0, 0.0, 100.0],
        region_radius: TREASURE_REGION_RADIUS,
        revise_level: TREASURE_REVISE_LEVEL,
        fragment_bonus_id: if id == 1 { 1 } else { 0 },
    };
    let bonus = TreasureMapBonusRegionRow {
        id: 1,
        group_id: TREASURE_BONUS_GROUP,
        unlock_region_id: 2,
        reward_id: 200_020_101,
        fragment_num: TREASURE_FRAGMENTS,
    };
    let solution = BonusTreasureSolutionRow {
        id: 1,
        solution: TREASURE_SOLUTION.to_vec(),
    };
    let regions = vec![
        region(1, TREASURE_SPOT_GROUP, 1),
        region(2, TREASURE_NEXT_GROUP, 2),
    ];
    TreasureMapTables {
        maps: Table::from_rows("maps", vec![map]).unwrap(),
        regions: Table::from_rows("regions", regions).unwrap(),
        bonus_regions: Table::from_rows("bonus regions", vec![bonus]).unwrap(),
        bonus_solutions: Table::from_rows("solutions", vec![solution]).unwrap(),
    }
}

fn winter_camp_tables() -> WinterCampTables {
    let explore = |id, group_link_id| WinterCampExploreRow {
        id,
        group_id: WINTER_DRIFT_GROUP,
        group_link_id,
        open_day: 1,
        priority: id,
        drop_groups: vec![WinterCampDropGroup {
            drop_id: WINTER_DROPS.to_vec(),
        }],
    };
    let [first, second] = WINTER_EXPLORE_BUNDLES;
    let battle = |id, group_link_id| WinterCampBattleRow {
        id,
        group_link_id,
        open_day: 1,
        priority: id,
        challenge_index: 1,
    };
    let [first_battle, second_battle] = WINTER_BATTLE_BUNDLES;
    let race = |id, gallery_id, group_link_id| WinterCampRaceRow {
        id,
        gallery_id,
        group_link_id,
        open_day: id,
    };
    let [first_gallery, late_gallery] = WINTER_RACE_GALLERIES;
    let [first_race, late_race] = WINTER_RACE_BUNDLES;
    let snowman = WinterCampSnowmanRow {
        id: 1,
        group_id_list: vec![WINTER_SNOWMAN_GROUP],
        item_id_list: WINTER_SNOWMAN_ITEMS.map(|item| item.0).to_vec(),
    };
    WinterCampTables {
        explores: Table::from_rows("explores", vec![explore(1, first), explore(2, second)])
            .unwrap(),
        battles: Table::from_rows(
            "battles",
            vec![battle(1, first_battle), battle(2, second_battle)],
        )
        .unwrap(),
        races: Table::from_rows(
            "races",
            vec![
                race(1, first_gallery, first_race),
                race(2, late_gallery, late_race),
            ],
        )
        .unwrap(),
        snowmen: Table::from_rows("snowmen", vec![snowman]).unwrap(),
    }
}

/// 5111's skill list; only the hunter skills carry a gallery index, which no 7.2 row has.
/// The fleur fair dungeon unlocks and opens section 1 on day 1, section 2 on day 4.
fn crystal_link_tables() -> CrystalLinkTables {
    let level = |level_id, open_day| CrystalLinkLevelRow {
        level_id,
        schedule_id: 1,
        open_day,
        dungeon_id: CRYSTAL_DUNGEON.0,
        trial_avatar_list: CRYSTAL_TRIALS.to_vec(),
        cond_buff_id_list: vec![1, 2],
        effect_buff_id_list: vec![4, 5],
        watcher_id_list: vec![CRYSTAL_LEVEL_WATCHER],
    };
    let difficulty =
        |schedule_id, difficulty_id, dungeon_level, score_ratio| CrystalLinkDifficultyRow {
            schedule_id,
            difficulty_id,
            dungeon_level,
            score_ratio,
        };
    let buff = |buff_id, name: &str| CrystalLinkBuffRow {
        buff_id,
        ability_group_name: name.to_owned(),
        ability_name: name.to_owned(),
    };
    let levels = vec![level(CRYSTAL_LEVEL, 1), level(CRYSTAL_LATE_LEVEL, 2)];
    let difficulties = vec![
        difficulty(1, CRYSTAL_DIFFICULTY, CRYSTAL_DUNGEON_LEVEL, 4.0),
        difficulty(2, 3, 89, 10.0),
    ];
    let conds = vec![
        buff(1, CRYSTAL_COND_GROUPS[0]),
        buff(2, CRYSTAL_COND_GROUPS[1]),
        buff(3, ""),
    ];
    let effects = vec![buff(4, CRYSTAL_EFFECT_GROUP), buff(5, "")];

    CrystalLinkTables {
        levels: Table::from_rows("crystal link levels", levels).unwrap(),
        difficulties: Table::from_rows("crystal link difficulties", difficulties).unwrap(),
        cond_buffs: Table::from_rows("crystal link conds", conds).unwrap(),
        effect_buffs: Table::from_rows("crystal link effects", effects).unwrap(),
    }
}

fn spray_stages() -> Vec<InstableSprayStageRow> {
    let stage = |stage_id, open_day| InstableSprayStageRow {
        stage_id,
        dungeon_id: SPRAY_DUNGEON.0,
        level_id_list: SPRAY_LEVELS.to_vec(),
        open_day,
    };

    vec![stage(SPRAY_STAGE, 1), stage(SPRAY_LATE_STAGE, 3)]
}

fn spray_difficulties() -> Vec<InstableSprayDifficultyRow> {
    vec![InstableSprayDifficultyRow {
        difficulty_level: SPRAY_DIFFICULTY,
        score_ratio: 2.0,
        initial_dungeon_level: SPRAY_DUNGEON_LEVEL,
    }]
}

fn spray_levels() -> Vec<InstableSprayLevelRow> {
    let [first, second, third] = SPRAY_LEVELS;
    let level = |level_id, buff_id_list: &[u32]| InstableSprayLevelRow {
        level_id,
        gallery_id: SPRAY_GALLERY,
        buff_id_list: buff_id_list.to_vec(),
        ..InstableSprayLevelRow::default()
    };

    vec![
        InstableSprayLevelRow {
            trail_avatar_list: MIST_TRIAL_TRIALS.to_vec(),
            ..level(first, &[1, 2])
        },
        level(second, &[1, 9]),
        level(third, &[]),
    ]
}

fn spray_buffs() -> Vec<InstableSprayBuffRow> {
    let buff = |id, group: &str| InstableSprayBuffRow {
        id,
        ability_group_name: group.to_owned(),
        ..InstableSprayBuffRow::default()
    };

    vec![buff(1, SPRAY_GROUPS[0]), buff(2, SPRAY_GROUPS[1])]
}

pub(crate) fn fleur_fair_execs() -> Vec<ActivityDayExec> {
    let exec = |open_day, exec_type, param: &[&str]| ActivityDayExec {
        activity_id: FLEUR_FAIR,
        open_day,
        exec_type: TypeName::Known(exec_type),
        param: param.iter().map(|param| (*param).to_owned()).collect(),
    };

    vec![
        exec(1, NewActivityActionType::UnlockFleurFairDungeon, &[]),
        exec(
            1,
            NewActivityActionType::FleurFairOpenDungeonSection,
            &["1"],
        ),
        exec(
            4,
            NewActivityActionType::FleurFairOpenDungeonSection,
            &["2"],
        ),
    ]
}

/// Sections 1 and 2 in `FLEUR_FAIR_DUNGEON` from days 1 and 4 with a watcher each, 3 from day 7.
pub(crate) fn fleur_fair_sections() -> Table<FleurFairDungeonRow> {
    let section = |id, section_id, dungeon_id, open_day, watcher_id_list| FleurFairDungeonRow {
        id,
        activity_id: FLEUR_FAIR,
        section_id,
        dungeon_id,
        open_day,
        watcher_id_list,
        obtain_coin_limit: 300 * section_id,
        ..FleurFairDungeonRow::default()
    };
    let rows = vec![
        section(20031, 1, FLEUR_FAIR_DUNGEON, 1, vec![FLEUR_SECTION_WATCHER]),
        section(
            20032,
            2,
            FLEUR_FAIR_DUNGEON,
            4,
            vec![FLEUR_LATE_SECTION_WATCHER],
        ),
        section(20033, 3, FLEUR_FAIR_LATE_DUNGEON, 7, Vec::new()),
    ];

    Table::from_rows("fleur fair dungeons", rows).unwrap()
}

/// The summer time's content closes on day 21.
fn summer_time_preview() -> SummerTimePreviewRow {
    SummerTimePreviewRow {
        id: 1,
        content_duration: 21,
    }
}

fn summer_time_races() -> Vec<SummerTimeRaceRow> {
    let race = |id, activity_cond_id, medal_watcher| SummerTimeRaceRow {
        id,
        activity_cond_id,
        medal_watcher,
        gold_factor: 1500,
        time_factor: 150,
    };

    vec![
        race(1, RACE_CONDS[0], RACE_WATCHERS.to_vec()),
        race(2, RACE_CONDS[1], vec![LATE_RACE_WATCHER]),
    ]
}

/// Stage 1 plays levels 1 then 2 from day 1, stage 2 level 3 from day 3.
fn graven_camp_stages() -> Table<GravenInnocenceCampStageRow> {
    let stage = |id, level_id_list, open_day| GravenInnocenceCampStageRow {
        id,
        level_id_list,
        open_day,
    };
    let rows = vec![stage(1, vec![1, 2], 1), stage(2, vec![3], 3)];

    Table::from_rows("camp stages", rows).unwrap()
}

fn graven_camp_levels() -> Table<GravenInnocenceCampLevelRow> {
    let level = |id, group_link_id| GravenInnocenceCampLevelRow {
        id,
        challenge_index: 99,
        group_link_id,
    };
    let rows = (1..)
        .zip(GRAVEN_CAMP_BUNDLES)
        .map(|(id, bundle)| level(id, bundle));

    Table::from_rows("camp levels", rows.collect()).unwrap()
}

fn graven_race() -> GravenInnocenceRaceLevelRow {
    GravenInnocenceRaceLevelRow {
        id: 1,
        gallery_id: 24_001,
        group_link_id: GRAVEN_RACE_BUNDLE,
        open_day: 1,
    }
}

fn graven_photo() -> GravenInnocencePhotoStageRow {
    GravenInnocencePhotoStageRow {
        id: 1,
        object_id_list: vec![22, 23, 24],
        object_limit_num: 2,
        open_day: 1,
    }
}

fn graven_overall() -> GravenInnocenceRow {
    GravenInnocenceRow {
        activity_id: GRAVEN,
        photo_succ_reminder_id: 600_140,
        photo_fail_reminder_id: 600_141,
        photo_group_var_name: "Act_GI_Photo_MonsterClear".into(),
    }
}

fn graven_photo_objects() -> Table<GravenInnocencePhotoObjectRow> {
    let [first, second] = GRAVEN_PHOTO_BUNDLES;
    let object = |id, group_bundle_id| GravenInnocencePhotoObjectRow {
        id,
        group_bundle_id,
    };
    let rows = vec![object(22, first), object(23, second), object(24, second)];

    Table::from_rows("photo objects", rows).unwrap()
}

fn graven_photo_watcher() -> ActivityWatcherRow {
    let mut params: [Box<str>; 5] = Default::default();
    params[0] = "22,23".into();
    let trigger_config = TriggerConfig {
        trigger: TypeName::Known(WatcherTriggerType::GravenInnocencePhotoCompleteNum),
        params,
    };

    ActivityWatcherRow {
        trigger_config,
        progress: 2,
        ..watcher_row(GRAVEN_PHOTO_WATCHER, "", false)
    }
}

fn graven_carve() -> GravenInnocenceCarveStageRow {
    GravenInnocenceCarveStageRow { id: 1, open_day: 1 }
}

/// 2003's 18 day stay.
fn fleur_fair_preview() -> FleurFairPreviewRow {
    FleurFairPreviewRow {
        activity_id: FLEUR_FAIR,
        activity_stay_time: 18,
    }
}

/// 7.2's first two chapters, from days 1 and 4.
fn fleur_fair_chapters() -> Table<FleurFairChapterRow> {
    let chapter = |chapter_id, open_day| FleurFairChapterRow {
        chapter_id,
        open_day,
    };

    Table::from_rows("chapters", vec![chapter(1, 1), chapter(2, 4)]).unwrap()
}

/// Balloon 1001 (gallery 1001) and 1002 (gallery 1003, day 4), fall 2001 and music 3001.
fn fleur_fair_minigames() -> Table<FleurFairMiniGameRow> {
    let minigame = |id, mini_game_type: &str, config_id, open_day| FleurFairMiniGameRow {
        id,
        mini_game_type: mini_game_type.to_owned(),
        config_id,
        open_day,
    };
    let minigames = vec![
        minigame(1001, "FLEUR_FAIR_MINI_GAME_BALLOON", 1001, 1),
        minigame(1002, "FLEUR_FAIR_MINI_GAME_BALLOON", 1003, 4),
        minigame(2001, "FLEUR_FAIR_MINI_GAME_FALL", 2001, 1),
        minigame(3001, "FLEUR_FAIR_MINI_GAME_MUSIC", 1, 1),
    ];

    Table::from_rows("minigames", minigames).unwrap()
}

/// Music 1's levels: 1 (to 100 and 200), 2 (to 150) and 3, which names no score level.
fn music_game_basics() -> Table<MusicGameBasicRow> {
    let basic = |id, music_level, score_level_list: &[u32]| MusicGameBasicRow {
        id,
        music_id: 1,
        music_level,
        score_level_list: score_level_list.to_vec(),
    };
    let basics = vec![
        basic(1, 1, &[100, 200]),
        basic(2, 2, &[150]),
        basic(3, 3, &[]),
    ];

    Table::from_rows("music basics", basics).unwrap()
}

/// Music 1, minigame 3001's, padded with 0 as the 7.2 rows are.
fn music_info() -> MusicInfoRow {
    MusicInfoRow {
        music_id: 1,
        level_id: vec![1, 2, 3, 0],
        ..MusicInfoRow::default()
    }
}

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
    let mut exhibitions = vec![
        exhibition(NURSERY_LEVEL, NURSERY_SERIES, NURSERY_LEVEL_KEY),
        exhibition(NURSERY_FARM, NURSERY_SERIES, NURSERY_FARM_KEY),
        exhibition(NURSERY_ODD, NURSERY_SERIES, "Permanent_Odd"),
        exhibition(NURSERY_SHARED, NURSERY_SERIES, SHARED_KEY),
        exhibition(SUMMER_VALUE, 11401, "Activity_SummerTimeV2_Value"),
        exhibition(SUMMER_RUN, 11401, "Activity_SummerTimeV2_Run"),
        exhibition(SUMMER_GUIDE, 11401, "Activity_SummerTimeV2_Kazuha_Guide1"),
        exhibition(SUMMER_SHARED, 11401, SHARED_KEY),
        exhibition(
            SUMMER_BOAT_GUIDE,
            11405,
            "Activity_SummerTimeV2_BoatRace_Guide1",
        ),
        exhibition(DUNGEON_BLITZ, 10401, DUNGEON_BLITZ_KEY),
    ];
    let server = |id, key: &str, params: &[&str]| PlayerExhibitionRow {
        key_type: ExhibitionKeyType::Server,
        param: params.iter().map(|param| (*param).to_owned()).collect(),
        ..exhibition(id, MIST_TRIAL_SERIES, key)
    };
    let dungeon = MIST_TRIAL_DUNGEON.0.to_string();
    let on_dungeon = ["", dungeon.as_str()];
    let [first_twin, second_twin] = MIST_TRIAL_TWIN_SHORTEST;
    exhibitions.extend([
        server(
            MIST_TRIAL_SHORTEST,
            "迷城战线单次挑战最短通关时间",
            &on_dungeon,
        ),
        server(MIST_TRIAL_BLOW, "迷城战线单次挑战最强一击", &on_dungeon),
        server(MIST_TRIAL_DAMAGE, "迷城战线单次挑战最少承伤", &on_dungeon),
        server(
            MIST_TRIAL_REACTIONS,
            "迷城战线单次挑战指定元素反应类型最多次数",
            &["", dungeon.as_str(), "2,7"],
        ),
        server(
            MIST_TRIAL_BURSTS,
            "迷城战线单次挑战元素爆发最多次数",
            &on_dungeon,
        ),
        server(
            MIST_TRIAL_SUCCESS,
            "迷城战线累计成功通过本关次数",
            &on_dungeon,
        ),
        server(first_twin, "迷城战线单次挑战最短通关时间", &["", "7102"]),
        server(second_twin, "迷城战线单次挑战最短通关时间", &["", "7102"]),
    ]);
    let series = |series_id, series_type, open_param, refresh_each_time| ExhibitionSeriesRow {
        series_id,
        series_type,
        open_param,
        refresh_each_time,
    };
    let series = vec![
        series(NURSERY_SERIES, ExhibitionSeriesType::Permanent, 0, false),
        series(EMPTY_SERIES, ExhibitionSeriesType::Permanent, 0, false),
        series(11401, ExhibitionSeriesType::Activity, SUMMER, true),
        series(11405, ExhibitionSeriesType::Activity, SUMMER, false),
        series(10401, ExhibitionSeriesType::Dungeon, DUNGEON.0, false),
        series(
            MIST_TRIAL_SERIES,
            ExhibitionSeriesType::Activity,
            MIST_TRIAL,
            true,
        ),
    ];
    let level = ExhibitionLuaStorageRow {
        id: 202,
        key: NURSERY_LEVEL_KEY.to_owned(),
        group_ids: vec![NURSERY_GROUP],
        ..ExhibitionLuaStorageRow::default()
    };
    let shared = ExhibitionLuaStorageRow {
        id: 130,
        key: SHARED_KEY.to_owned(),
        group_tags: vec![3],
        ..ExhibitionLuaStorageRow::default()
    };
    let idless = ExhibitionLuaStorageRow {
        id: 1,
        key: IDLESS_KEY.to_owned(),
        group_ids: vec![NURSERY_GROUP],
        ..ExhibitionLuaStorageRow::default()
    };
    let storage = vec![level, shared, idless];
    ExhibitionTables::new(exhibitions, series, storage, Vec::new()).unwrap()
}

pub(crate) fn hide_and_seek_tables() -> HideAndSeekTables {
    use HideAndSeekCamp::{Hunter, Prey};
    use HideAndSeekSlot::{Common, Skill1, Skill2};
    let skill = |id, camp, slot, is_default, index| HideAndSeekSkillRow {
        id,
        skill_category: camp,
        skill_sub_category: slot,
        is_default,
        skill_id: 20_000 + id,
        gallery_ability_group_index: index,
    };
    let skills = vec![
        skill(2, Hunter, Common, false, Some(102)),
        skill(3, Hunter, Skill1, true, Some(103)),
        skill(5, Hunter, Skill2, true, Some(105)),
        skill(7, Prey, Common, true, None),
        skill(9, Prey, Skill1, true, None),
        skill(10, Prey, Skill2, true, None),
        skill(11, Hunter, Common, true, Some(111)),
    ];
    let basic = HideAndSeekBasicRow {
        id: 2,
        activity_id: HIDE_AND_SEEK,
        skill_list: vec![2, 3, 5, 7, 9, 10, 11],
        map_list: Vec::new(),
    };
    let v4_skills = vec![
        HideAndSeekSkillRow {
            skill_id: 20_002,
            ..skill(31, Hunter, Common, false, None)
        },
        HideAndSeekSkillRow {
            skill_id: 29_999,
            ..skill(32, Hunter, Skill2, false, None)
        },
    ];
    HideAndSeekTables {
        skills: Table::from_rows("hide and seek skills", skills).unwrap(),
        basics: Table::from_rows("hide and seek basics", vec![basic]).unwrap(),
        v4_skills: Table::from_rows("hide and seek v4 skills", v4_skills).unwrap(),
        ..HideAndSeekTables::default()
    }
}

pub(crate) fn ley_line_tables() -> LeyLineTables {
    let schedule = LeyLineScheduleRow {
        schedule_id: LEY_LINE_SEASON,
        begin_time: LocalTime::parse("2026-11-11 10:00:00").unwrap(),
        end_time: LocalTime::parse("2026-12-23 09:59:59").unwrap(),
        level_id_list: vec![101_301, 101_304, 101_306],
        dungeon_list: vec![1, 2],
        outbreak_days: 10,
    };
    let level = |id, difficulty, revise_level| LeyLineLevelRow {
        id,
        difficulty,
        revise_level,
        level_config_ids: vec![1_013_041, 1_006_043, 1_008_041],
    };
    let dungeon = |id, dungeon_id| LeyLineDungeonRow { id, dungeon_id };
    let difficulty = |id, dungeon_id, unlock_threshold| LeyLineDifficultyRow {
        id,
        dungeon_id,
        unlock_threshold,
        exclusive_avatars: id >= 4,
        pays_reliquary: id >= 3,
    };
    let consts = LeyLineConstRow {
        activity_id: LEY_LINE,
        reliquary_player_level: LEY_LINE_CLAIM_LEVEL,
    };
    let reliquary = |id, dungeon_id| LeyLineReliquaryRow { id, dungeon_id };
    LeyLineTables {
        schedules: Table::from_rows("ley line schedules", vec![schedule]).unwrap(),
        levels: Table::from_rows(
            "ley line levels",
            vec![
                level(101_301, 1, 39),
                level(101_304, 4, 99),
                level(101_306, 6, 109),
            ],
        )
        .unwrap(),
        dungeons: Table::from_rows(
            "ley line dungeons",
            vec![dungeon(1, LEY_LINE_DUNGEON), dungeon(2, DungeonId(20_001))],
        )
        .unwrap(),
        difficulties: Table::from_rows(
            "ley line difficulties",
            vec![
                difficulty(1, Some(LEY_LINE_DIFFICULTY_DUNGEON), 0),
                difficulty(4, None, 3),
                difficulty(6, None, 0),
            ],
        )
        .unwrap(),
        reliquaries: Table::from_rows(
            "ley line reliquaries",
            vec![reliquary(1, DungeonId(5006)), reliquary(3, DungeonId(5123))],
        )
        .unwrap(),
        consts: Table::from_rows("ley line consts", vec![consts]).unwrap(),
        ..LeyLineTables::default()
    }
}

/// Schedule 1's overall row; levels 9 and 1 on scene 51008, level 2 elsewhere; 1 lends nothing.
fn char_amusement_tables() -> CharAmusementTables {
    let level = |level_id, gallery_id, trials: &[u32]| CharAmusementLevelRow {
        level_id,
        gallery_id,
        trial_avatar_list: trials.to_vec(),
        ..CharAmusementLevelRow::default()
    };
    let stage = |stage_id, day_index, level_list: &[u32]| CharAmusementStageRow {
        stage_id,
        day_index,
        level_list: level_list.to_vec(),
    };
    let stages = vec![
        stage(AMUSEMENT_STAGE, 1, &[9, 1]),
        stage(LATE_AMUSEMENT_STAGE, 2, &[1]),
        stage(RANDOM_AMUSEMENT_STAGE, 1, &[]),
        stage(STRAY_AMUSEMENT_STAGE, 1, &[2, 9]),
        stage(NO_TRIAL_AMUSEMENT_STAGE, 1, &[1, 9]),
    ];
    let overall = CharAmusementOverallRow { schedule_id: 1 };
    CharAmusementTables {
        levels: Table::from_rows(
            "levels",
            vec![
                level(9, 28009, &[6003]),
                level(1, 28001, &[]),
                level(2, 1001, &[6003]),
            ],
        )
        .unwrap(),
        stages: Table::from_rows("stages", stages).unwrap(),
        overall: Table::from_rows("overall", vec![overall]).unwrap(),
    }
}

fn chess_tables() -> ChessTables {
    let map = |chess_map_id, dungeon: DungeonId, unlock_day, prev_map_id| ChessMapRow {
        chess_map_id,
        dungeon_id: dungeon.0,
        unlock_day,
        is_teach_map: chess_map_id == CHESS_TEACH_MAP,
        prev_map_id,
        ..ChessMapRow::default()
    };
    let maps = vec![
        map(CHESS_TEACH_MAP, CHESS_DUNGEON, 1, 0),
        map(CHESS_FIRST_MAP, CHESS_FIRST_DUNGEON, 1, CHESS_TEACH_MAP),
        map(CHESS_LATE_MAP, CHESS_LATE_DUNGEON, 2, CHESS_FIRST_MAP),
    ];
    let levels = (1..=CHESS_MAX_LEVEL).map(|level| ChessLevelRow {
        level,
        exp_to_next: CHESS_EXP_TO_NEXT[level as usize - 1],
        ..ChessLevelRow::default()
    });
    let schedule = |day, exp_up_limit| ChessScheduleRow { day, exp_up_limit };
    let [first_day, second_day, last_day] = CHESS_DAY_EXP;
    let schedules = [
        schedule(1, first_day),
        schedule(2, second_day),
        schedule(CHESS_LAST_DAY, last_day),
    ];
    let preview = ChessPreviewRow {
        activity_id: CHESS,
        punish_time: CHESS_PUNISH_S as u32,
    };

    ChessTables {
        maps: Table::from_rows("chess maps", maps).unwrap(),
        levels: Table::from_rows("chess levels", levels.collect()).unwrap(),
        schedules: Table::from_rows("chess schedules", schedules.to_vec()).unwrap(),
        previews: Table::from_rows("chess previews", vec![preview]).unwrap(),
        ..ChessTables::default()
    }
}

/// Dungeon 5311 on 51008 among a fight dungeon on the same scene; gallery 1001 on scene 3.
fn dungeon_tables() -> DungeonTables {
    let gallery = |id, scene_id| GalleryRow {
        id,
        scene_id: SceneId(scene_id),
        ..GalleryRow::default()
    };
    let dungeon = |id, scene_id, dungeon_type: &str| DungeonRow {
        id: DungeonId(id),
        scene_id: SceneId(scene_id),
        dungeon_type: dungeon_type.to_owned(),
        ..DungeonRow::default()
    };
    let trial_dungeon = |id: DungeonId| DungeonRow {
        play_type: "DUNGEON_PLAY_TYPE_TRIAL_AVATAR".to_owned(),
        ..dungeon(id.0, 41131, "DUNGEON_ACTIVITY")
    };
    let galleries = vec![
        gallery(28009, 51008),
        gallery(28001, 51008),
        GalleryRow {
            revive_point_group_id: FLEUR_FAIR_REVIVE.0,
            revive_point_config_id: FLEUR_FAIR_REVIVE.1,
            ..gallery(1001, 3)
        },
        gallery(ARENA_GALLERY, 3),
        gallery(ARENA_SECOND_GALLERY, 3),
        gallery(ARENA_EXTRA_GALLERY, 3),
    ];
    let dungeons = vec![
        dungeon(5300, 51008, "DUNGEON_FIGHT"),
        dungeon(5311, 51008, "DUNGEON_CHAR_AMUSEMENT"),
        dungeon(5312, 47608, "DUNGEON_CHAR_AMUSEMENT"),
        dungeon(V2_NORMAL_DUNGEON.0, 0, "DUNGEON_EFFIGY_CHALLENGE_V2"),
        dungeon(V2_CHALLENGE_DUNGEON.0, 0, "DUNGEON_EFFIGY_CHALLENGE_V2"),
        dungeon(V2_LATE_DUNGEON.0, 0, "DUNGEON_EFFIGY_CHALLENGE_V2"),
        dungeon(V2_UNLISTED_DUNGEON.0, 0, "DUNGEON_EFFIGY_CHALLENGE_V2"),
        dungeon(LOOP_DUNGEON.0, 0, "DUNGEON_CHANNELLER_SLAB_LOOP"),
        dungeon(CHESS_DUNGEON.0, 0, "DUNGEON_CHESS"),
        dungeon(CHESS_FIRST_DUNGEON.0, 0, "DUNGEON_CHESS"),
        dungeon(CHESS_LATE_DUNGEON.0, 0, "DUNGEON_CHESS"),
        dungeon(CHESS_UNMAPPED_DUNGEON.0, 0, "DUNGEON_CHESS"),
        dungeon(FLEUR_FAIR_DUNGEON.0, 0, "DUNGEON_FLEUR_FAIR"),
        dungeon(FLEUR_FAIR_LATE_DUNGEON.0, 0, "DUNGEON_FLEUR_FAIR"),
        trial_dungeon(TRIAL_DUNGEONS[0]),
        trial_dungeon(TRIAL_DUNGEONS[1]),
        trial_dungeon(TRIAL_OTHER_DUNGEON),
        DungeonRow {
            level_revise: 20,
            ..dungeon(7601, 46201, "DUNGEON_ACTIVITY")
        },
        DungeonRow {
            level_revise: 30,
            ..dungeon(7602, 46202, "DUNGEON_ACTIVITY")
        },
    ];
    DungeonTables {
        galleries: Table::from_rows("galleries", galleries).unwrap(),
        dungeons: Table::from_rows("dungeons", dungeons).unwrap(),
        ..DungeonTables::default()
    }
}

fn effigy_tables() -> EffigyTables {
    let challenge = |id, day_index, conditions| EffigyChallengeRow {
        id,
        day_index,
        dungeon_id: EFFIGY_DUNGEON,
        conditions,
        first_pass_reward_id: FIVE_GEMS,
    };
    let difficulty = |id, difficulty, monster_level, score_ratio| EffigyDifficultyRow {
        id,
        challenge_id: CHALLENGE,
        difficulty,
        monster_level,
        base_score: 150,
        score_ratio,
        finish_challenge_index: FINISH_INDEX,
    };
    let condition = |id, condition_type, condition_param1, pools: &[u32], exclusive_id, score| {
        EffigyConditionRow {
            id,
            condition_type,
            condition_param1,
            condition_param2: pools.to_vec(),
            exclusive_id,
            score,
        }
    };
    let level = |id, day_index| EffigyV2LevelRow {
        id,
        day_index,
        normal_dungeon_id: V2_NORMAL_DUNGEON,
        challenge_dungeon_id: V2_CHALLENGE_DUNGEON,
        challenge_skill_id_list: vec![V2_SKILL],
        ..EffigyV2LevelRow::default()
    };
    let late_level = EffigyV2LevelRow {
        normal_dungeon_id: V2_LATE_DUNGEON,
        challenge_dungeon_id: V2_LATE_DUNGEON,
        ..level(V2_LATE_LEVEL, 3)
    };
    let monster = EffigyConditionType::MonsterConfig;
    let level_config = EffigyConditionType::LevelConfig;
    let conditions = vec![
        condition(TIME_300, EffigyConditionType::TimeLimit, 300, &[], 1, 50),
        condition(TIME_240, EffigyConditionType::TimeLimit, 240, &[], 1, 80),
        condition(MONSTER_A, monster, AFFIX_A, &[POOL_A, POOL_B], 0, 70),
        condition(MONSTER_B, monster, AFFIX_B, &[POOL_A], 0, 35),
        condition(OTHER_CHALLENGE_CONDITION, monster, AFFIX_B, &[], 0, 10),
        condition(LEVEL_EASED, level_config, 1330, &[], 0, -100),
    ];
    let all = vec![TIME_300, TIME_240, MONSTER_A, MONSTER_B];
    let difficulties = (1..=4).map(|id| EffigyV2DifficultyRow {
        id,
        revise_level: V2_REVISE_LEVEL + id,
        ..EffigyV2DifficultyRow::default()
    });
    let difficulties = difficulties.collect();

    EffigyTables {
        challenges: Table::from_rows(
            "effigy challenges",
            vec![
                challenge(CHALLENGE, 1, all),
                challenge(LATE_CHALLENGE, 3, vec![OTHER_CHALLENGE_CONDITION]),
            ],
        )
        .unwrap(),
        difficulties: Table::from_rows(
            "effigy difficulties",
            vec![
                difficulty(1, ChallengeDifficulty::Primer, 29, 1.0),
                difficulty(3, ChallengeDifficulty::Hard, 69, 1.5),
            ],
        )
        .unwrap(),
        conditions: Table::from_rows("effigy conditions", conditions).unwrap(),
        v2_levels: Table::from_rows("v2 levels", vec![level(V2_LEVEL, 1), late_level]).unwrap(),
        v2_difficulties: Table::from_rows("v2 difficulties", difficulties).unwrap(),
        ..EffigyTables::default()
    }
}

/// Tech stages 1 to 3 (3 makes the first robot), then 4 to 6 in a loop, 6 making a robot.
fn gacha_activity_tables() -> GachaActivityTables {
    let base = GachaBaseRow {
        activity_id: GACHA,
        material_id: GACHA_WIDGET,
        task_content_id: GACHA_TASK,
        robot_limit: 4,
        elem_time: 2,
        max_convert: 2,
        robot_guar_num: 2,
        robot_hidden_first_guar_num: 2,
        robot_hidden_guar_num: 3,
        robot_hidden_guar_rate: 0,
    };
    let robot = |robot_id, kind, shape| GachaRobotRow {
        robot_id,
        kind,
        shape_list: vec![shape],
        color_list: vec![1],
        action_list: vec![1],
        furniture_id: ItemId(GACHA_FURNITURE + robot_id),
    };
    let [first_hidden, second_hidden] = GACHA_HIDDEN_ROBOTS;
    let robots = vec![
        robot(GACHA_NORMAL_ROBOT, GachaRobotKind::Normal, 1),
        robot(GACHA_OTHER_ROBOT, GachaRobotKind::Normal, 2),
        robot(first_hidden, GachaRobotKind::Hidden, 1),
        robot(second_hidden, GachaRobotKind::Hidden, 2),
    ];
    let stage = |stage_id, target_type, groups: &[(u32, u32)], next_stage_id| GachaStageRow {
        stage_id,
        next_stage_id,
        target_type,
        group_id_list: groups.iter().map(|&(group, _)| group).collect(),
        group_num_list: groups.iter().map(|&(_, need)| need).collect(),
        ..GachaStageRow::default()
    };
    let [gather_a, gather_b, elem, monster] = GACHA_STAGE_TASKS;
    let stages = vec![
        GachaStageRow {
            task_content_list: vec![gather_a, gather_b],
            is_tech: true,
            ..stage(1, GachaTargetType::Gather, &[(101, 2), (102, 1)], 2)
        },
        GachaStageRow {
            task_content_list: vec![elem],
            is_tech: true,
            ..stage(2, GachaTargetType::Elem, &[(201, 4)], 3)
        },
        GachaStageRow {
            task_content_list: vec![monster],
            is_tech: true,
            is_need_finish: true,
            ..stage(3, GachaTargetType::Monster, &[(301, 2)], 4)
        },
        stage(4, GachaTargetType::Gather, &[(401, 1)], 5),
        stage(5, GachaTargetType::Elem, &[(501, 2)], 6),
        GachaStageRow {
            is_need_finish: true,
            ..stage(6, GachaTargetType::Monster, &[(601, 2)], 4)
        },
    ];
    let target = |target_id, target_type, groups: &[u32], robot_trait, scale| GachaTargetRow {
        target_id,
        id: target_id,
        target_type,
        group_id_list: groups.to_vec(),
        robot_trait,
        robot_num: 1,
        weight: 100,
        scale,
    };
    let targets = vec![
        target(
            GACHA_GATHER,
            GachaTargetType::Gather,
            &[101, 401],
            GachaRobotTrait::Shape,
            1,
        ),
        target(
            GACHA_GATHER_B,
            GachaTargetType::Gather,
            &[102],
            GachaRobotTrait::Shape,
            1,
        ),
        target(
            GACHA_ELEM,
            GachaTargetType::Elem,
            &[201, 501],
            GachaRobotTrait::Color,
            1,
        ),
        target(
            GACHA_MONSTER,
            GachaTargetType::Monster,
            &[301, 601],
            GachaRobotTrait::Action,
            2,
        ),
    ];

    GachaActivityTables {
        bases: Table::from_rows("gacha bases", vec![base]).unwrap(),
        robots: Table::from_rows("gacha robots", robots).unwrap(),
        stages: Table::from_rows("gacha stages", stages).unwrap(),
        targets: Table::from_rows("gacha targets", targets).unwrap(),
    }
}

fn gear_tables() -> GearTables {
    let level = |id, gear_ids: &[u32], open_day_index| GearLevelRow {
        id,
        gear_ids: gear_ids.to_vec(),
        open_day_index,
    };
    let jigsaw = GearJigsawRow {
        id: 1,
        main_quest_id: 70_515,
        quest_state_trigger_id: GEAR_PICTURE_TRIGGER,
    };
    let gears = [1, 2].map(|id| GearGadgetRow { id }).to_vec();

    GearTables {
        levels: Table::from_rows(
            "gear levels",
            vec![level(1, &[1, 1, 2], 1), level(2, &[1, 2, 2], 2)],
        )
        .unwrap(),
        jigsaws: Table::from_rows("gear jigsaws", vec![jigsaw]).unwrap(),
        gears: Table::from_rows("gears", gears).unwrap(),
    }
}

fn fungus_tables() -> FungusTables {
    let fungus = |id: u32, camp_id, capture_monster_id, config_id| FungusRow {
        id,
        camp_id,
        capture_monster_id,
        config_id,
        name_id_list: vec![id * 10 + 1, id * 10 + 2, id * 10 + 3],
    };
    let rows = vec![
        fungus(1, 1, FUNGUS_ONE_MONSTER, 10_001_023),
        fungus(2, 3, FUNGUS_TWO_MONSTER, 10_001_024),
        fungus(5, 1, FUNGUS_FIVE_MONSTER, 10_001_027),
        fungus(9, 1, MonsterId(26_090_991), 10_001_031),
        fungus(10, 9, FUNGUS_NO_CAMP_MONSTER, 10_001_032),
        fungus(11, 1, MonsterId(26_091_191), 10_001_033),
    ];
    let camp = |camp_id, unlock_day, group_link_id, task_id| FungusCampRow {
        camp_id,
        unlock_day,
        group_link_id,
        task_id,
    };
    let training = |dungeon_id, unlock_day, valid: &[u32]| FungusTrainingDungeonRow {
        dungeon_id,
        unlock_day,
        valid_fungus_id_list: valid.to_vec(),
        base_score: 700.0,
        base_time_score: 3_300.0,
        time_param: 5.0,
        die_param: 100.0,
        training_type: FungusTrainingType::Attack,
        round_count: 3,
        gallery_id: FUNGUS_TRAINING_GALLERY,
        fungus_group_id: FUNGUS_TRAINING_GROUP,
        point_config_id_list: FUNGUS_TRAINING_POINTS.to_vec(),
        transfer_point_config_id: FUNGUS_TRANSFER_POINT,
        backup_fungus_num: 1,
        ..FungusTrainingDungeonRow::default()
    };
    let defend = |row: FungusTrainingDungeonRow| FungusTrainingDungeonRow {
        training_type: FungusTrainingType::Defend,
        round_count: 1,
        transfer_point_config_id: 0,
        ..row
    };
    let plot = |dungeon_id, plot_stage_id, unlock_day, valid: &[u32]| FungusPlotDungeonRow {
        dungeon_id,
        plot_stage_id,
        unlock_day,
        valid_fungus_id_list: valid.to_vec(),
        locked_fungus_id_list: vec![1],
    };
    let cultivate = |cultivate_id, fungus_id, task_id| FungusCultivateRow {
        cultivate_id,
        fungus_id,
        min_step: 1,
        task_id,
    };
    let base = FungusBaseRow {
        activity_id: FUNGUS,
        fungus_fighter_team_num: 4,
        skill_name: FUNGUS_SKILL_NAME.into(),
        initial_skill_count: 3,
    };

    FungusTables {
        fungus: Table::from_rows("fungus", rows).unwrap(),
        camps: Table::from_rows(
            "camps",
            vec![
                camp(1, 1, 20_170_101, FUNGUS_CAMP_TASK),
                camp(3, 2, 20_170_103, 0),
            ],
        )
        .unwrap(),
        cultivates: Table::from_rows(
            "cultivates",
            vec![
                cultivate(1, 1, FUNGUS_CULTIVATE_TASK),
                cultivate(2, 10, 0),
                cultivate(3, 9, 0),
                cultivate(4, 5, 0),
                cultivate(5, 2, 0),
            ],
        )
        .unwrap(),
        bases: Table::from_rows("bases", vec![base]).unwrap(),
        training_dungeons: Table::from_rows(
            "training dungeons",
            vec![
                training(TRAINING_DUNGEON, 1, &[1, 5, 9, 10]),
                defend(training(LATE_TRAINING_DUNGEON, 2, &[1, 2])),
            ],
        )
        .unwrap(),
        plot_dungeons: Table::from_rows(
            "plot dungeons",
            vec![
                plot(PLOT_DUNGEON, PLOT_STAGE, 1, &[1, 2, 5, 9, 10, 11, 12]),
                plot(LATE_PLOT_DUNGEON, LATE_PLOT_STAGE, 5, &[1, 5, 9, 10]),
            ],
        )
        .unwrap(),
    }
}

/// The fungus camps' group link bundles and the island blossom.
fn exploration_tables() -> ExplorationTables {
    let bundle = |id, group, revise_level| GroupLinksBundleRow {
        id,
        group_list: vec![group],
        revise_level,
        ..GroupLinksBundleRow::default()
    };
    let mut bundles = vec![
        bundle(20_170_101, CAMP_ONE_GROUP, CAMP_ONE_REVISE),
        bundle(20_170_103, LATE_CAMP_GROUP, 0),
    ];
    let graven = GRAVEN_CAMP_BUNDLES.into_iter().zip(GRAVEN_CAMP_GROUPS);
    bundles.extend(graven.map(|(id, group)| bundle(id, group, 0)));

    let island = BlossomRefreshRow {
        id: 17,
        refresh_cond_vec: vec![BlossomRefreshCond {
            kind: BlossomRefreshCondType::ActivityCond,
            param: vec![SUMMER, COND_ISLAND],
        }],
        ..BlossomRefreshRow::default()
    };

    ExplorationTables {
        group_link_bundles: Table::from_rows("bundles", bundles).unwrap(),
        blossom_refreshes: Table::from_rows("blossoms", vec![island]).unwrap(),
        ..ExplorationTables::default()
    }
}

fn slab_tables() -> SlabTables {
    let loop_dungeon = |id, open_day| SlabLoopDungeonRow {
        id,
        open_day,
        conditions: vec![SLAB_LIMIT, SLAB_CONFIG_A, SLAB_CONFIG_B],
        first_pass_reward_id: LOOP_FIRST_PASS_REWARD,
    };
    let condition = |id, condition_type, condition_param1, exclusive_id, score| SlabConditionRow {
        id,
        condition_type,
        condition_param1,
        exclusive_id,
        score,
    };
    let difficulty = |id, stage_id, difficulty, score_ratio| SlabLoopDifficultyRow {
        id,
        stage_id,
        difficulty,
        dungeon_id: LOOP_DUNGEON,
        base_score: 300,
        score_ratio,
        finish_challenge_id: FINISH_INDEX,
    };
    let conditions = vec![
        condition(SLAB_LIMIT, SlabConditionType::Limit, 600, 0, 150),
        condition(SLAB_CONFIG_A, SlabConditionType::Config, 1401, 2, 45),
        condition(SLAB_CONFIG_B, SlabConditionType::Config, 1402, 2, 60),
        condition(SLAB_EASED, SlabConditionType::Config, 1403, 0, -100),
    ];
    let camp = |id, stage_id, group_id, reward_id| SlabCampRow {
        id,
        group_id,
        reward_id,
        stage_id,
        wave_id: 1,
    };
    let camps = vec![
        camp(28, 1, FIRST_CAMP_GROUP, RewardId(3_031_003)),
        camp(29, 1, SECOND_CAMP_GROUP, RewardId(3_031_004)),
        camp(33, 2, CAMP_GROUP, CAMP_REWARD),
    ];
    let chapter = |chapter_id, open_day| SlabChapterRow {
        chapter_id,
        open_day,
    };
    let chapters = vec![chapter(1, 1), chapter(2, 3)];
    let oneoff = SlabOneoffDungeonRow {
        dungeon_id: ONEOFF_DUNGEON,
        reward_id: ONEOFF_REWARD,
    };
    let preview = SlabPreviewRow {
        activity_id: SLAB,
        level_reward_gadget_id: CAMP_REWARD_GADGET,
        activity_stay_time: SLAB_STAY_DAYS,
    };
    let loop_preview = SlabLoopPreviewRow {
        activity_id: SLAB,
        open_day: LOOP_STAGE_OPEN_DAY,
    };

    SlabTables {
        loop_dungeons: Table::from_rows(
            "loop dungeons",
            vec![
                loop_dungeon(LOOP_INDEX, 1),
                loop_dungeon(LATE_LOOP_INDEX, 3),
            ],
        )
        .unwrap(),
        loop_difficulties: Table::from_rows(
            "loop difficulties",
            vec![
                difficulty(17, LOOP_INDEX, ChallengeDifficulty::Primer, 1.0),
                difficulty(18, LOOP_INDEX, ChallengeDifficulty::Normal, 2.5),
                difficulty(21, LATE_LOOP_INDEX, ChallengeDifficulty::Primer, 1.0),
            ],
        )
        .unwrap(),
        loop_conditions: Table::from_rows("loop conditions", conditions).unwrap(),
        camps: Table::from_rows("camps", camps).unwrap(),
        oneoff_dungeons: Table::from_rows("one-off dungeons", vec![oneoff]).unwrap(),
        chapters: Table::from_rows("chapters", chapters).unwrap(),
        previews: Table::from_rows("previews", vec![preview]).unwrap(),
        loop_previews: Table::from_rows("loop previews", vec![loop_preview]).unwrap(),
        buffs: Table::from_rows("buffs", slab_buffs()).unwrap(),
        buff_energies: Table::from_rows("buff energies", slab_buff_energies()).unwrap(),
        buff_costs: Table::from_rows("buff costs", slab_buff_costs()).unwrap(),
        loop_rewards: Table::from_rows("loop rewards", slab_loop_rewards()).unwrap(),
    }
}

fn slab_buffs() -> Vec<SlabBuffRow> {
    let buff = |id, quality, ability_name: &str| SlabBuffRow {
        id,
        quality,
        ability_name: ability_name.to_owned(),
    };

    vec![
        buff(SLAB_BUFF, QualityType::Purple, SLAB_BUFF_ABILITY),
        buff(SLAB_PURPLE_BUFF, QualityType::Purple, "SlabPurple"),
        buff(SLAB_BLUE_BUFF, QualityType::Blue, "SlabBlue"),
        buff(SLAB_GREEN_BUFF, QualityType::Green, SLAB_GREEN_BUFF_ABILITY),
        buff(SLAB_GREEN_BUFF_TWO, QualityType::Green, "SlabGreenTwo"),
    ]
}

/// Single and co-op energy per avatar level band: 20 gives 30/40, 40 50/60, 90 100/110.
fn slab_buff_energies() -> Vec<SlabBuffEnergyRow> {
    let band = |id, avatar_level, single_energy, mp_energy| SlabBuffEnergyRow {
        id,
        avatar_level,
        single_energy,
        mp_energy,
    };

    vec![
        band(1, 20, 30, 40),
        band(2, 40, 50, 60),
        band(3, 90, 100, 110),
    ]
}

/// Purple 100, blue 150, green 50.
fn slab_buff_costs() -> Vec<SlabBuffCostRow> {
    let cost = |id, quality, buff_cost| SlabBuffCostRow {
        id,
        quality,
        buff_cost,
    };

    vec![
        cost(1, QualityType::Green, 50),
        cost(2, QualityType::Blue, 150),
        cost(3, QualityType::Purple, 100),
    ]
}

fn slab_loop_rewards() -> Vec<SlabLoopRewardRow> {
    let reward = |id, score_grade| SlabLoopRewardRow {
        id,
        reward_id: FIVE_GEMS,
        score_grade,
    };

    vec![
        reward(SLAB_SCORE_REWARD, 400),
        reward(SLAB_HIGH_SCORE_REWARD, 1000),
    ]
}

/// The rogue diary cards' groups, one on the team and one on every avatar.
fn rogue_diary_ability_groups() -> AbilityGroupTable {
    let group = |target: &str| AbilityGroup {
        target_type: target.to_owned(),
        target_abilities: Vec::new(),
    };
    let groups = [
        (ROGUE_DIARY_TEAM_GROUP, group("ABILITY_GROUP_TARGET_TEAM")),
        (
            ROGUE_DIARY_AVATAR_GROUP,
            group("ABILITY_GROUP_TARGET_AVATAR"),
        ),
    ];
    let groups = groups.map(|(name, group)| (name.to_owned(), group));

    AbilityGroupTable::from_files(vec![groups.into_iter().collect()])
}

/// `MIST_TRIAL_TRIALS` lending `MIST_TRIAL_AVATARS`, and the schedule 2 row's 1003.
fn trial_avatars() -> Vec<TrialAvatarRow> {
    let trial = |trial_avatar_id, avatar: AvatarId| TrialAvatarRow {
        trial_avatar_id,
        trial_avatar_param_list: vec![avatar.0, 80],
        ..TrialAvatarRow::default()
    };
    let [first, second] = MIST_TRIAL_AVATARS;
    let [first_trial, second_trial] = MIST_TRIAL_TRIALS;

    vec![
        trial(first_trial, first),
        trial(second_trial, second),
        trial(1003, AvatarId(10_000_007)),
    ]
}

pub(crate) fn item_tables() -> ItemTables {
    let gem = MaterialRow {
        id: GEM,
        item_type: ItemType::Material,
        stack_limit: 9999,
        ..MaterialRow::default()
    };
    let quest_item = MaterialRow {
        id: MARKET_QUEST_ITEM,
        item_type: ItemType::Material,
        stack_limit: 99_999,
        ..MaterialRow::default()
    };
    let slab_buff = MaterialRow {
        id: SLAB_BUFF_MATERIAL,
        item_type: ItemType::Material,
        stack_limit: 1,
        use_on_gain: true,
        item_use: vec![ItemUse {
            use_op: ItemUseOp::AddChannellerSlabBuff,
            use_param: vec![SLAB_BUFF.to_string()],
        }],
        ..MaterialRow::default()
    };
    let rowless_buff = MaterialRow {
        id: ROWLESS_BUFF_MATERIAL,
        item_type: ItemType::Material,
        stack_limit: 1,
        use_on_gain: true,
        item_use: vec![ItemUse {
            use_op: ItemUseOp::AddChannellerSlabBuff,
            use_param: vec!["1".to_owned()],
        }],
        ..MaterialRow::default()
    };
    let duration = ConstValueRow {
        name: "CONST_VALUE_ACTIVITY_EXPEDITION_CONTENT_DURATION".into(),
        value: vec![EXPEDITION_DAYS.to_string()],
    };
    let expedition_const = |name: &str, value: &[&str]| ConstValueRow {
        name: name.into(),
        value: value.iter().map(|part| part.to_string()).collect(),
    };
    let daily_starts = EXPEDITION_DAILY_STARTS.to_string();
    let consts = vec![
        duration,
        expedition_const(
            "CONST_VALUE_ACTIVITY_EXPEDITION_DAILY_COUNT_LIMIT",
            &[&daily_starts],
        ),
        expedition_const("CONST_VALUE_ACTIVITY_EXPEDITION_SUPER_ELEM_COEF", &["2"]),
        expedition_const("CONST_VALUE_ACTIVITY_EXPEDITION_2_PARAMS", &["3", "60,80"]),
        expedition_const(
            "CONST_VALUE_CHANNELLER_SLAB_SINGLE_BUFF_ENERGY_LIMIT",
            &["1000"],
        ),
        expedition_const(
            "CONST_VALUE_CHANNELLER_SLAB_MP_BUFF_ENERGY_LIMIT",
            &[&SLAB_MP_ENERGY_LIMIT.to_string()],
        ),
    ];

    let robot_furniture = [GACHA_NORMAL_ROBOT, GACHA_OTHER_ROBOT]
        .into_iter()
        .chain(GACHA_HIDDEN_ROBOTS)
        .map(|robot| FurnitureRow {
            id: ItemId(GACHA_FURNITURE + robot),
            stack_limit: 9999,
            special_furniture_type: SpecialFurnitureType::Other,
        });
    let snowman_parts = WINTER_SNOWMAN_ITEMS.map(|id| FurnitureRow {
        id,
        stack_limit: 9999,
        special_furniture_type: SpecialFurnitureType::Other,
    });

    ItemTables {
        materials: Table::from_rows("materials", vec![gem, quest_item, slab_buff, rowless_buff])
            .unwrap(),
        furniture: Table::from_rows("furniture", robot_furniture.chain(snowman_parts).collect())
            .unwrap(),
        const_values: ConstValues::from_rows("const", consts).unwrap(),
        ..ItemTables::default()
    }
}

pub(crate) fn test_pack() -> ResourcePack {
    let reward = |reward_id, count| RewardRow {
        reward_id,
        reward_item_list: vec![ItemCount { item: GEM, count }],
    };
    let mixed = RewardRow {
        reward_id: MIXED_REWARD,
        reward_item_list: vec![
            ItemCount {
                item: NOT_MATERIAL,
                count: 1,
            },
            ItemCount {
                item: GEM,
                count: 3,
            },
        ],
    };
    let quest_item_and_gems = RewardRow {
        reward_id: QUEST_ITEM_AND_GEMS,
        reward_item_list: vec![
            ItemCount {
                item: MARKET_QUEST_ITEM,
                count: 1,
            },
            ItemCount {
                item: GEM,
                count: 3,
            },
        ],
    };
    let rewards = vec![
        reward(WATCHER_REWARD, 10),
        reward(FIVE_GEMS, 5),
        reward(LOOP_FIRST_PASS_REWARD, 10),
        mixed,
        quest_item_and_gems,
        RewardRow {
            reward_id: FLEUR_FAIR_TOKENS,
            reward_item_list: vec![ItemCount {
                item: item::AppliedVirtual::FleurFairToken.item_id(),
                count: 200,
            }],
        },
    ];

    let mut pack = ResourcePack::for_tests("7.2.0");
    let (avatars, skill_depots, skills) = expedition_avatar_rows();
    pack.set_avatar(AvatarTables {
        avatars: Table::from_rows("avatars", avatars).unwrap(),
        skill_depots: Table::from_rows("skill depots", skill_depots).unwrap(),
        skills: Table::from_rows("skills", skills).unwrap(),
        trials: Table::from_rows("trial avatars", trial_avatars()).unwrap(),
        ability_groups: rogue_diary_ability_groups(),
        ..AvatarTables::default()
    });
    let weapon = WeaponRow {
        id: AVATAR_WEAPON,
        ..WeaponRow::default()
    };
    pack.set_weapon(WeaponTables {
        weapons: Table::from_rows("weapons", vec![weapon]).unwrap(),
        ..WeaponTables::default()
    });
    pack.set_quest(QuestTables::default());
    pack.set_item(item_tables());
    pack.set_drops(DropTables {
        rewards: Table::from_rows("rewards", rewards).unwrap(),
        ..DropTables::default()
    });
    pack.set_activity(activity_tables());
    pack.set_dungeon(dungeon_tables());
    pack.set_watcher(WatcherTables::default());
    pack.set_exploration(exploration_tables());
    pack
}

/// What the crate emitted, in order.
#[derive(Resource, Default)]
pub(crate) struct Caught {
    pub started: Vec<ActivityStarted>,
    pub settled: Vec<ActivitySettled>,
    pub conds: Vec<ActivityCondChanged>,
    pub plays: Vec<ActivityPlaySettled>,
    pub trigger_updates: Vec<ActivityTriggerUpdated>,
    pub trigger_failures: Vec<ActivityTriggerFailed>,
    pub flower_themes: Vec<IrodoriFlowerThemeFinished>,
    pub poetry_minimums: Vec<IrodoriPoetryMinReached>,
    pub poetry_fills: Vec<IrodoriPoetryFilled>,
    pub accumulated: Vec<ExhibitionAccumulated>,
    pub registered: Vec<RegisterDynamicGroup>,
    pub unregistered: Vec<UnregisterDynamicGroup>,
    pub scene_tags: Vec<SetSceneTag>,
    pub bundles: Vec<RegisterGroupBundle>,
    pub unregistered_bundles: Vec<UnregisterGroupBundle>,
    pub suite_refreshes: Vec<RefreshGroupSuite>,
    pub activity_bundle_drops: Vec<UnregisterActivityBundles>,
    pub bundle_marks: Vec<ShowGroupBundleMark>,
    pub bundle_activations: Vec<ActivateGroupBundle>,
    pub photo_refreshes: Vec<RefreshPhotoGroups>,
    pub room_locks: Vec<LockRoomScene>,
    pub mails: Vec<SendMail>,
    pub friend_briefs: Vec<FetchFriendBriefs>,
    pub expedition_assists: Vec<SendExpeditionAssist>,
    pub vintage_dividends: Vec<SendVintageDividend>,
    pub region_opens: Vec<OpenRegionSearch>,
    pub region_closes: Vec<CloseRegionSearch>,
    pub mp_plays: Vec<ToggleMpPlay>,
    pub scene_plays: Vec<ToggleScenePlay>,
    pub ability_groups: Vec<ChangeActivityAbilityGroups>,
    pub rogue_diary_events: Vec<RaiseRogueDiaryEvent>,
    pub rogue_diary_buffs: Vec<ChangeRogueDiaryBuffs>,
    /// What `GroupBundleReads` answers, standing in for 069's records.
    pub held: BTreeSet<u32>,
    /// Each bundle `GroupBundleReads::unregister_now` dropped, in order.
    pub unregistered_now: Vec<u32>,
    pub finished: BTreeSet<(u32, u32)>,
    pub relogin: bool,
    pub hint_places: BTreeMap<u32, Vec3>,
    pub player_pos: Option<Vec3>,
    /// Each bundle's hint group variable; a bundle missing here has its group unloaded.
    pub hint_vars: BTreeMap<u32, i64>,
    /// What `RegionSearchFinishReads` answers, standing in for 069's plays.
    pub finished_plays: BTreeSet<u32>,
    pub finished_searches: BTreeSet<(u32, u32)>,
    /// What `ScenePlayReads` answers, standing in for 071's records.
    pub activated_scene_plays: BTreeSet<u32>,
}

fn group_bundle_reads() -> GroupBundleReads {
    GroupBundleReads {
        is_registered: |world, _, bundle_id| world.resource::<Caught>().held.contains(&bundle_id),
        is_finished: |world, _, activity_id, bundle_id| {
            let finished = &world.resource::<Caught>().finished;
            finished.contains(&(activity_id, bundle_id))
        },
        is_relogin: |world, _| world.resource::<Caught>().relogin,
        hint_pos: |world, bundle_id| {
            let places = &world.resource::<Caught>().hint_places;
            places.get(&bundle_id).copied()
        },
        player_pos: |world, _| world.resource::<Caught>().player_pos,
        hint_group_var: |world, _, bundle_id, _| {
            let vars = &world.resource::<Caught>().hint_vars;
            vars.get(&bundle_id).copied()
        },
        unregister_now: |world, _, bundle_id| {
            let mut caught = world.resource_mut::<Caught>();
            caught.unregistered_now.push(bundle_id);
            caught.held.remove(&bundle_id);
        },
    }
}

fn region_search_finish_reads() -> RegionSearchFinishReads {
    RegionSearchFinishReads {
        play: |world, _, play_id| world.resource::<Caught>().finished_plays.contains(&play_id),
        search: |world, _, play_id, search_id| {
            let finished = &world.resource::<Caught>().finished_searches;
            finished.contains(&(play_id, search_id))
        },
    }
}

fn scene_play_reads() -> ScenePlayReads {
    ScenePlayReads {
        activated: |world, _, play_id| {
            let activated = &world.resource::<Caught>().activated_scene_plays;
            activated.contains(&play_id)
        },
    }
}

const CATCHER: Plugin = Plugin {
    name: "test-activity-catcher",
    api: 1,
    build: |r| {
        r.init_world(|world, _| {
            world.insert_resource(Caught::default());
            world.insert_resource(group_bundle_reads());
            world.insert_resource(region_search_finish_reads());
            world.insert_resource(scene_play_reads());
            world.insert_resource(WinterCampReads {
                group_gadgets: |_, group| {
                    (group == WINTER_DRIFT_GROUP).then_some(WINTER_DRIFT_GADGETS)
                },
            });
        });
        r.on_event::<ActivityStarted>(|world, event| {
            world.resource_mut::<Caught>().started.push(*event)
        });
        r.on_event::<ActivitySettled>(|world, event| {
            world.resource_mut::<Caught>().settled.push(*event)
        });
        r.on_event::<ActivityCondChanged>(|world, event| {
            world.resource_mut::<Caught>().conds.push(*event)
        });
        r.on_event::<ActivityPlaySettled>(|world, event| {
            world.resource_mut::<Caught>().plays.push(*event)
        });
        r.on_event::<ActivityTriggerUpdated>(|world, event| {
            world.resource_mut::<Caught>().trigger_updates.push(*event)
        });
        r.on_event::<ActivityTriggerFailed>(|world, event| {
            world.resource_mut::<Caught>().trigger_failures.push(*event)
        });
        r.on_event::<IrodoriFlowerThemeFinished>(|world, event| {
            world.resource_mut::<Caught>().flower_themes.push(*event)
        });
        r.on_event::<IrodoriPoetryMinReached>(|world, event| {
            world.resource_mut::<Caught>().poetry_minimums.push(*event)
        });
        r.on_event::<IrodoriPoetryFilled>(|world, event| {
            world.resource_mut::<Caught>().poetry_fills.push(*event)
        });
        r.on_event::<ExhibitionAccumulated>(|world, event| {
            world.resource_mut::<Caught>().accumulated.push(*event)
        });
        r.on_intent(|world, intent: RegisterDynamicGroup| {
            world.resource_mut::<Caught>().registered.push(intent)
        });
        r.on_intent(|world, intent: UnregisterDynamicGroup| {
            world.resource_mut::<Caught>().unregistered.push(intent)
        });
        r.on_intent(|world, intent: SetSceneTag| {
            world.resource_mut::<Caught>().scene_tags.push(intent)
        });
        r.on_intent(|world, intent: SendMail| world.resource_mut::<Caught>().mails.push(intent));
        r.on_intent(|world, intent: FetchFriendBriefs| {
            world.resource_mut::<Caught>().friend_briefs.push(intent)
        });
        r.on_intent(|world, intent: SendExpeditionAssist| {
            world
                .resource_mut::<Caught>()
                .expedition_assists
                .push(intent)
        });
        r.on_intent(|world, intent: SendVintageDividend| {
            world
                .resource_mut::<Caught>()
                .vintage_dividends
                .push(intent)
        });
        r.on_intent(|world, intent: OpenRegionSearch| {
            world.resource_mut::<Caught>().region_opens.push(intent)
        });
        r.on_intent(|world, intent: ToggleMpPlay| {
            world.resource_mut::<Caught>().mp_plays.push(intent)
        });
        r.on_intent(|world, intent: ToggleScenePlay| {
            world.resource_mut::<Caught>().scene_plays.push(intent)
        });
        r.on_intent(|world, intent: CloseRegionSearch| {
            world.resource_mut::<Caught>().region_closes.push(intent)
        });
        r.on_intent(|world, intent: ChangeActivityAbilityGroups| {
            world.resource_mut::<Caught>().ability_groups.push(intent)
        });
        r.on_intent(|world, intent: RaiseRogueDiaryEvent| {
            world
                .resource_mut::<Caught>()
                .rogue_diary_events
                .push(intent)
        });
        r.on_intent(|world, intent: ChangeRogueDiaryBuffs| {
            world
                .resource_mut::<Caught>()
                .rogue_diary_buffs
                .push(intent)
        });
        r.on_intent(|world, intent: RegisterGroupBundle| {
            let mut caught = world.resource_mut::<Caught>();
            caught.held.insert(intent.bundle_id);
            caught.bundles.push(intent);
        });
        r.on_intent(|world, intent: UnregisterGroupBundle| {
            let mut caught = world.resource_mut::<Caught>();
            caught.held.remove(&intent.bundle_id);
            caught.unregistered_bundles.push(intent);
        });
        r.on_intent(|world, intent: ShowGroupBundleMark| {
            world.resource_mut::<Caught>().bundle_marks.push(intent)
        });
        r.on_intent(|world, intent: ActivateGroupBundle| {
            world
                .resource_mut::<Caught>()
                .bundle_activations
                .push(intent)
        });
        r.on_intent(|world, intent: RefreshPhotoGroups| {
            world.resource_mut::<Caught>().photo_refreshes.push(intent)
        });
        r.on_intent(|world, intent: LockRoomScene| {
            world.resource_mut::<Caught>().room_locks.push(intent)
        });
        r.on_intent(|world, intent: RefreshGroupSuite| {
            world.resource_mut::<Caught>().suite_refreshes.push(intent)
        });
        r.on_intent(|world, intent: UnregisterActivityBundles| {
            world
                .resource_mut::<Caught>()
                .activity_bundle_drops
                .push(intent)
        });
    },
};

pub(crate) fn entry(
    id: u32,
    activity: u32,
    begin: UnixMillis,
    end: UnixMillis,
) -> RawActivityEntry {
    RawActivityEntry {
        id,
        ref_id: activity,
        begin,
        end,
        conditions: Vec::new(),
        payload: Vec::new(),
    }
}

/// Thirty days from `BEGIN`.
pub(crate) fn month(id: u32, activity: u32) -> RawActivityEntry {
    entry(id, activity, BEGIN, UnixMillis(BEGIN.0 + 30 * DAY_MS))
}

pub(crate) struct Harness {
    registry: Arc<Registry>,
    pub world: World,
    react: Schedule,
    pub player: Entity,
    revision: u64,
}

impl Harness {
    /// A spawned level 30 player, its login notifies dropped.
    pub(crate) fn new() -> Self {
        Self::restored(&SaveEnvelope::default())
    }

    /// `new`, with `op` for the pack's sign-in and op activity tables.
    pub(crate) fn with_op(op: OpActivityTables) -> Self {
        let mut pack = test_pack();
        pack.set_activity(ActivityTables {
            op,
            ..activity_tables()
        });
        Self::restored_in(&SaveEnvelope::default(), pack)
    }

    /// `new`, with `h5` for the pack's web event tables.
    pub(crate) fn with_h5(h5: H5ActivityTables) -> Self {
        let mut pack = test_pack();
        pack.set_activity(ActivityTables {
            h5,
            ..activity_tables()
        });
        Self::restored_in(&SaveEnvelope::default(), pack)
    }

    /// `new`, with `ranked_match` for the pack's ranked match level tables.
    pub(crate) fn with_ranked_match(ranked_match: RankedMatchTables) -> Self {
        let mut pack = test_pack();
        pack.set_activity(ActivityTables {
            ranked_match,
            ..activity_tables()
        });
        Self::restored_in(&SaveEnvelope::default(), pack)
    }

    /// `new`, with `ley_line` for the pack's Stygian Onslaught tables.
    pub(crate) fn with_ley_line(ley_line: LeyLineTables) -> Self {
        let mut pack = test_pack();
        pack.set_activity(ActivityTables {
            ley_line,
            ..activity_tables()
        });
        Self::restored_in(&SaveEnvelope::default(), pack)
    }

    /// A fresh world with no calendar; the player restored from `envelope`, level 30, logged in.
    pub(crate) fn restored(envelope: &SaveEnvelope) -> Self {
        Self::restored_in(envelope, test_pack())
    }

    /// `restored`, on `pack`.
    pub(crate) fn restored_in(envelope: &SaveEnvelope, pack: ResourcePack) -> Self {
        let mut registrar = Registrar::new();
        registrar.add(crate::PLUGIN);
        registrar.add(CATCHER);
        let registry = Arc::new(registrar.finish().unwrap());
        let init = WorldInit {
            owner: UID,
            kind: WorldKind::Big,
            seed: 1,
            data: Arc::new(pack),
            now: NOW,
        };
        let parts = registry.new_world(&init, &|_| {});
        let mut harness = Self {
            registry,
            world: parts.world,
            react: parts.react,
            player: Entity::PLACEHOLDER,
            revision: 0,
        };
        harness.player = harness
            .registry
            .restore_player(&mut harness.world, UID, envelope, WorldRole::Owner)
            .unwrap();
        set_prop(
            &mut harness.world,
            harness.player,
            PlayerProp::PlayerLevel,
            30,
        );
        harness.login();
        harness.burst();
        harness.sent();
        harness
    }

    /// `activity` open for a month from `BEGIN` as schedule 1, everything sent so far dropped.
    pub(crate) fn open(activity: u32) -> Self {
        Self::open_in(activity, test_pack())
    }

    /// `open`, on `pack`.
    pub(crate) fn open_in(activity: u32, pack: ResourcePack) -> Self {
        let mut harness = Self::restored_in(&SaveEnvelope::default(), pack);
        harness.apply_next(vec![month(1, activity)]);
        harness.sent();
        harness
    }

    pub(crate) fn apply(&mut self, revision: u64, entries: Vec<RawActivityEntry>) {
        apply_calendar(&mut self.world, revision, entries);
        self.settle();
    }

    pub(crate) fn apply_next(&mut self, entries: Vec<RawActivityEntry>) {
        self.revision += 1;
        self.apply(self.revision, entries);
    }

    pub(crate) fn login(&mut self) {
        let player = self.player;
        self.registry
            .run_player_hooks(&mut self.world, PlayerPhase::Login, player);
        self.settle();
    }

    /// Keep in sync with `build`'s rank 2300 hooks; the whole burst adds other crates' packets.
    pub(crate) fn burst(&mut self) -> Vec<Packet> {
        self.sent();
        crate::handlers::notify_schedule(&mut self.world, self.player);
        crate::ley_line::notify_page_lists(&mut self.world, self.player);
        crate::lifecycle::notify_login_banners(&mut self.world, self.player);
        self.settle();

        self.sent()
    }

    pub(crate) fn extract(&mut self) -> SaveEnvelope {
        self.registry.extract_player(&mut self.world, UID).unwrap()
    }

    /// Extracts the player's save and restores it, so every watcher comes back dormant.
    pub(crate) fn relog(&mut self) {
        self.relog_with(|_, _| {});
    }

    /// `relog`, with `restore` putting back before the login what no plugin here saves.
    pub(crate) fn relog_with(&mut self, restore: impl FnOnce(&mut World, Entity)) {
        let envelope = self.extract();
        self.player = self
            .registry
            .restore_player(&mut self.world, UID, &envelope, WorldRole::Owner)
            .unwrap();
        restore(&mut self.world, self.player);
        self.login();
        self.sent();
    }

    /// Restores `envelope` into this world and logs it in, keeping what the login sent.
    pub(crate) fn rejoin(&mut self, envelope: &SaveEnvelope) {
        self.player = self
            .registry
            .restore_player(&mut self.world, UID, envelope, WorldRole::Owner)
            .unwrap();
        self.login();
    }

    /// A guest with an empty save in the owner's world, logged in.
    pub(crate) fn add_guest(&mut self, uid: Uid) -> Entity {
        let guest = self
            .registry
            .restore_player(
                &mut self.world,
                uid,
                &SaveEnvelope::default(),
                WorldRole::Guest,
            )
            .unwrap();
        self.registry
            .run_player_hooks(&mut self.world, PlayerPhase::Login, guest);
        self.settle();

        guest
    }

    pub(crate) fn ctx(&self) -> HandlerCtx {
        HandlerCtx {
            uid: UID,
            player: self.player,
            client_seq: ClientSeq(7),
            sent_ms: None,
        }
    }

    /// Runs the registered handler of `packet`'s kind, fallbacks included.
    pub(crate) fn request<M: TryFrom<Packet>>(&mut self, packet: Packet) -> M {
        let ctx = self.ctx();
        let rsp = match self.registry.handler(packet.kind()) {
            Some(Handler::Request(handler)) => {
                let rsp = handler(&mut self.world, &ctx, packet);
                self.settle();
                rsp
            }
            Some(Handler::Notify(handler)) => {
                handler(&mut self.world, &ctx, packet);
                self.settle();
                self.take_response(&ctx)
            }
            None => panic!("no request handler for {:?}", packet.kind()),
        };

        M::try_from(rsp).ok().expect("the response of the request")
    }

    /// Runs the registered `on_notify` handler of a request whose reply has no command id.
    pub(crate) fn deliver(&mut self, packet: Packet) {
        let ctx = self.ctx();
        let Some(Handler::Notify(handler)) = self.registry.handler(packet.kind()) else {
            panic!("no notify handler for {:?}", packet.kind());
        };

        handler(&mut self.world, &ctx, packet);
        self.settle();
    }

    /// The reply an `on_notify` handler placed for `ctx`; the rest stays in the outbox, in order.
    fn take_response(&mut self, ctx: &HandlerCtx) -> Packet {
        let mut outbox = self.world.resource_mut::<Outbox>();
        let mut response = None;
        for Outbound {
            to,
            packet,
            client_seq,
        } in outbox.take()
        {
            match (client_seq, to) {
                (Some(seq), _) if response.is_none() && seq == ctx.client_seq => {
                    response = Some(packet);
                }
                // `respond_packet` addresses every response to its one player.
                (Some(client_seq), Recipient::Player(uid)) => {
                    let placed = HandlerCtx {
                        uid,
                        client_seq,
                        ..*ctx
                    };
                    outbox.respond_packet(&placed, packet);
                }
                (_, to) => outbox.send_packet(to, packet),
            }
        }

        response.expect("the handler placed its response")
    }

    pub(crate) fn claim_watcher(&mut self, activity: u32, watcher: u32) -> Result<(), Retcode> {
        let (player, activity) = (self.player, ActivityId(activity));
        let reason = ActionReasonType::ACTIVITY_WATCHER;
        let claimed = take_watcher_reward(&mut self.world, player, activity, watcher, reason);
        self.settle();
        claimed.map(drop)
    }

    /// A battle pass watcher of `kind` on `params`, its target 5, for a settle's leaf reports.
    pub(crate) fn add_mission(&mut self, id: u32, kind: WatcherTriggerType, params: [&str; 2]) {
        let [first, second] = params;
        let config = WatcherConfig {
            trigger: TypeName::Known(kind),
            params: [first, second, "", "", ""].map(Box::from),
            progress: 5,
        };
        let id = WatcherId::new(WatcherKind::BattlePass, id);
        player_watcher::add(&mut self.world, self.player, id, &config);
        self.settle();
    }

    pub(crate) fn mission_cur(&self, id: u32) -> u32 {
        let id = WatcherId::new(WatcherKind::BattlePass, id);
        let progress = player_watcher::progress(&self.world, self.player, id);
        progress.map_or(0, |progress| progress.cur)
    }

    /// As the client sees it: a finished watcher, no longer live, at its total.
    pub(crate) fn watcher_cur(&self, watcher_id: u32) -> u32 {
        let activity = self.world.resource::<ActivityIndex>().watcher(watcher_id);
        let activity = activity.expect("an indexed activity watcher");
        let info = watcher_info(&self.world, self.player, activity, watcher_id);
        info.map_or(0, |info| info.cur_progress)
    }

    /// Moves every watcher whose first param is empty or `param` by one.
    pub(crate) fn progress(&mut self, param: u32) {
        report(
            &mut self.world,
            self.player,
            WatcherTriggerType::GachaNum,
            param,
            1,
        );
        self.settle();
    }

    pub(crate) fn set_level(&mut self, level: u32) {
        let player = self.player;
        set_prop(
            &mut self.world,
            player,
            PlayerProp::PlayerLevel,
            i64::from(level),
        );
        emit_player(
            &mut self.world,
            player,
            PlayerEventKind::LevelUp {
                old: 30,
                new: level,
            },
        );
        self.settle();
    }

    /// Obtains `avatar_id` at `level`.
    pub(crate) fn obtain_avatar(&mut self, avatar_id: AvatarId, level: u32) {
        let reason = ActionReasonType::GM;
        avatar::obtain(
            &mut self.world,
            self.player,
            avatar_id,
            reason,
            AddNotify::Skip,
        );
        let obtained = avatar::by_id(&self.world, self.player, avatar_id).unwrap();
        self.world.get_mut::<AvatarCore>(obtained).unwrap().level = level;
        self.settle();
        self.sent();
    }

    pub(crate) fn count(&self, item_id: ItemId) -> u32 {
        item::count(&self.world, self.player, item_id)
    }

    pub(crate) fn record(&self, activity: u32) -> ActivityRecord {
        self.records()
            .get(ActivityId(activity))
            .cloned()
            .expect("a record of the activity")
    }

    /// The record as a save from before its kind kept a detail holds it.
    pub(crate) fn clear_detail(&mut self, activity: u32) {
        let mut activities = self.world.get_mut::<Activities>(self.player).unwrap();
        let record = activities.records.get_mut(&ActivityId(activity)).unwrap();
        record.detail.clear();
    }

    pub(crate) fn records(&self) -> Activities {
        self.world
            .get::<Activities>(self.player)
            .cloned()
            .unwrap_or_default()
    }

    /// Moves the wall clock to `now` and fires every timer due by then.
    pub(crate) fn advance_to(&mut self, now: UnixMillis) {
        self.world.resource_mut::<WallClock>().set(now);
        fire_due(&mut self.world, &mut |_| {});
        self.settle();
    }

    pub(crate) fn caught(&self) -> &Caught {
        self.world.resource::<Caught>()
    }

    /// Every `RegisterGroupBundle`'s bundle id, in order.
    pub(crate) fn registered_bundles(&self) -> Vec<u32> {
        let bundles = self.caught().bundles.iter();
        bundles.map(|intent| intent.bundle_id).collect()
    }

    /// Every `UnregisterGroupBundle`'s bundle id, in order.
    pub(crate) fn unregistered_bundles(&self) -> Vec<u32> {
        let bundles = self.caught().unregistered_bundles.iter();
        bundles.map(|intent| intent.bundle_id).collect()
    }

    /// What 069's `finish` leaves: the bundle no longer held, finished under `activity`, announced.
    pub(crate) fn finish_bundle(&mut self, activity: u32, bundle_id: u32) {
        let mut caught = self.world.resource_mut::<Caught>();
        caught.held.remove(&bundle_id);
        caught.finished.insert((activity, bundle_id));

        on_group_bundle_finished(&mut self.world, UID, bundle_id);
        self.settle();
    }

    /// What 069's progress leaves: the search finished, the play too when `play_done`, announced.
    pub(crate) fn finish_region_search(&mut self, play_id: u32, search_id: u32, play_done: bool) {
        let mut caught = self.world.resource_mut::<Caught>();
        caught.finished_searches.insert((play_id, search_id));
        if play_done {
            caught.finished_plays.insert(play_id);
        }

        on_region_search_finished(&mut self.world, UID);
        self.settle();
    }

    pub(crate) fn plays(&self) -> Vec<ActivityPlaySettled> {
        self.caught().plays.clone()
    }

    pub(crate) fn settle(&mut self) {
        let report = settle(
            &mut self.world,
            self.registry.routes(),
            &mut self.react,
            SettleLimits::default(),
        );
        assert!(report.tripped.is_none());
    }

    pub(crate) fn sent(&mut self) -> Vec<Packet> {
        self.world
            .resource_mut::<Outbox>()
            .take()
            .into_iter()
            .map(|outbound| outbound.packet)
            .collect()
    }

    pub(crate) fn sent_of<M: TryFrom<Packet>>(&mut self) -> Vec<M> {
        self.sent()
            .into_iter()
            .filter_map(|packet| M::try_from(packet).ok())
            .collect()
    }
}
