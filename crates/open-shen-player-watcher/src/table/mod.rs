//! The handler table: what moves a watcher of each trigger type.

mod avatar;
mod item;
mod player;
mod quest;
mod stats;
mod world;

pub(crate) use avatar::equip::worn_relics;
pub(crate) use avatar::{AVATAR_FILTER_TYPES, avatar_filter_param, cur_element, non_main_element};

use open_shen_ecs::prelude::*;
use open_shen_resources::WatcherTriggerType;

use crate::api::Step;
use crate::input::{EventKind, WatcherEvent};
use crate::state::{Vars, WatcherConfig};
use world::{challenge, dungeon, scene};

/// What a handler reads: the player and the watcher's progress before the step.
pub struct Cx<'w> {
    pub world: &'w World,
    pub player: Entity,
    pub cur: u32,
    pub vars: &'w Vars,
}

pub type StepFn = fn(&Cx, &WatcherConfig, &WatcherEvent) -> Option<Step>;
/// Also a leaf's refresh, which its owner installs with `set_leaf_refresh`.
pub type RefreshFn = fn(&Cx, &WatcherConfig) -> Option<Step>;

/// Transcribed from the 3.4 class, or recovered: a post-3.4 type read off the 7.2 client.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Provenance {
    Official,
    Recovered,
}

pub enum TriggerMode {
    /// A `RefreshableServerWatcher` also recomputes on add.
    Server {
        on: EventKind,
        step: StepFn,
        refresh: Option<RefreshFn>,
    },
    /// Only `WatcherEventNotify` moves it.
    Client,
    /// A leaf crate moves it through `report` or `report_with`, and may install a refresh.
    Leaf,
    /// Only `WatcherEventStageNotify` moves it.
    Stage,
}

pub struct TriggerHandler {
    pub kind: WatcherTriggerType,
    pub provenance: Provenance,
    pub mode: TriggerMode,
}

const fn server(
    kind: WatcherTriggerType,
    on: EventKind,
    step: StepFn,
    refresh: Option<RefreshFn>,
) -> TriggerHandler {
    TriggerHandler {
        kind,
        provenance: Provenance::Official,
        mode: TriggerMode::Server { on, step, refresh },
    }
}

const fn client(kind: WatcherTriggerType) -> TriggerHandler {
    TriggerHandler {
        kind,
        provenance: Provenance::Official,
        mode: TriggerMode::Client,
    }
}

/// A post-3.4 type the 7.2 client runs itself, reporting it by its 7.2 code.
const fn recovered_client(kind: WatcherTriggerType) -> TriggerHandler {
    TriggerHandler {
        kind,
        provenance: Provenance::Recovered,
        mode: TriggerMode::Client,
    }
}

const fn leaf(kind: WatcherTriggerType) -> TriggerHandler {
    TriggerHandler {
        kind,
        provenance: Provenance::Official,
        mode: TriggerMode::Leaf,
    }
}

const fn recovered_server(
    kind: WatcherTriggerType,
    on: EventKind,
    step: StepFn,
    refresh: Option<RefreshFn>,
) -> TriggerHandler {
    TriggerHandler {
        kind,
        provenance: Provenance::Recovered,
        mode: TriggerMode::Server { on, step, refresh },
    }
}

const fn recovered_leaf(kind: WatcherTriggerType) -> TriggerHandler {
    TriggerHandler {
        kind,
        provenance: Provenance::Recovered,
        mode: TriggerMode::Leaf,
    }
}

use EventKind as On;
use WatcherTriggerType as T;

/// Sorted by kind, which is the 3.4 code order, and a test keeps it so.
pub(crate) static HANDLERS: &[TriggerHandler] = &[
    client(T::CombatConfigCommon),
    client(T::ElementView),
    client(T::EnterAirflow),
    client(T::NewMonster),
    client(T::NewAffix),
    client(T::ChangeInputDeviceType),
    client(T::PaimonAngryVoiceEasterEgg),
    client(T::WindCrystal),
    client(T::TakePhoto),
    TriggerHandler {
        kind: T::CombatMulticondConfigCommon,
        provenance: Provenance::Official,
        mode: TriggerMode::Stage,
    },
    client(T::GeneralGadget),
    client(T::GeneralGadgetOr),
    server(
        T::ElementBall,
        On::ElementEnergyItemUsed,
        world::element_ball,
        None,
    ),
    server(
        T::WorldLevelUp,
        On::WorldLevelLimitChanged,
        player::world_level_up,
        Some(player::world_level_up_refresh),
    ),
    server(
        T::DungeonEntryToBeExplored,
        On::DungeonEntryToBeExplored,
        dungeon::dungeon_entry_to_be_explored,
        None,
    ),
    server(
        T::UnlockGateTemple,
        On::GadgetInteractConsumed,
        world::unlock_gate_temple,
        Some(world::unlock_gate_temple_refresh),
    ),
    server(
        T::UnlockArea,
        On::AreaUnlocked,
        scene::unlock_area,
        Some(scene::unlock_area_refresh),
    ),
    server(
        T::UnlockTransPoint,
        On::PointUnlocked,
        scene::unlock_trans_point,
        Some(scene::unlock_trans_point_refresh),
    ),
    server(
        T::OpenChestWithGadgetId,
        On::ChestOpened,
        world::open_chest_with_gadget_id,
        None,
    ),
    leaf(T::CityLevelUp),
    server(T::MonsterDie, On::MonsterDied, world::monster_die, None),
    server(
        T::PlatformStartMove,
        On::PlatformStarted,
        world::platform_start_move,
        None,
    ),
    server(
        T::GroupNotify,
        On::GroupActionMarked,
        world::group_notify,
        None,
    ),
    server(
        T::ElementTypeChange,
        On::ElementTypeChanged,
        avatar::element_type_change,
        None,
    ),
    server(
        T::GadgetInteractable,
        On::GadgetInteractable,
        world::gadget_interactable,
        None,
    ),
    server(
        T::CollectSetOfReadings,
        On::ItemsObtained,
        item::collect_set_of_readings,
        Some(item::collect_set_of_readings_refresh),
    ),
    server(
        T::TeleportWithCertainPortal,
        On::PointJumped,
        scene::teleport_with_certain_portal,
        None,
    ),
    server(T::WorldGather, On::WorldGathered, world::world_gather, None),
    server(
        T::TakeGeneralReward,
        On::GeneralRewardTaken,
        world::take_general_reward,
        None,
    ),
    server(
        T::BattleForMonsterDieOr,
        On::BossKilledByHate,
        scene::battle_for_monster_die_or,
        None,
    ),
    server(
        T::BattleForMonsterDieAnd,
        On::BossKilledByHate,
        scene::battle_for_monster_die_and,
        None,
    ),
    server(
        T::OpenWorldChest,
        On::ChestOpened,
        scene::open_world_chest,
        None,
    ),
    server(
        T::EnterClimateArea,
        On::ClimateAreaEntered,
        world::enter_climate_area,
        None,
    ),
    server(
        T::UnlockScenePoint,
        On::PointUnlocked,
        scene::unlock_scene_point,
        Some(scene::unlock_scene_point_refresh),
    ),
    server(
        T::InteractGadgetWithInteractId,
        On::GadgetInteractConsumed,
        world::interact_gadget_with_interact_id,
        None,
    ),
    server(
        T::TakeDungeonFirstPassReward,
        On::DungeonFinished,
        dungeon::take_dungeon_first_pass_reward,
        Some(dungeon::take_dungeon_first_pass_reward_refresh),
    ),
    server(
        T::MonsterCategoryDie,
        On::MonsterDied,
        world::monster_category_die,
        None,
    ),
    server(
        T::UnlockSpecificTransPoint,
        On::PointUnlocked,
        scene::unlock_specific_trans_point,
        Some(scene::unlock_specific_trans_point_refresh),
    ),
    server(
        T::ObtainAvatar,
        On::AvatarObtained,
        avatar::obtain_avatar,
        None,
    ),
    server(
        T::PlayerLevel,
        On::LevelUp,
        avatar::player_level,
        Some(avatar::player_level_refresh),
    ),
    server(
        T::AvatarUpgrade,
        On::AvatarLevelUp,
        avatar::avatar_upgrade,
        Some(avatar::avatar_upgrade_refresh),
    ),
    server(
        T::AvatarPromote,
        On::AvatarPromoted,
        avatar::avatar_promote,
        Some(avatar::avatar_promote_refresh),
    ),
    server(
        T::WeaponUpgrade,
        On::WeaponUpgraded,
        avatar::equip::weapon_upgrade,
        Some(avatar::equip::weapon_upgrade_refresh),
    ),
    server(
        T::WeaponPromote,
        On::WeaponPromoted,
        avatar::equip::weapon_promote,
        Some(avatar::equip::weapon_promote_refresh),
    ),
    server(
        T::ReliquaryUpgrade,
        On::RelicUpgraded,
        avatar::equip::relic_upgrade,
        Some(avatar::equip::relic_upgrade_refresh),
    ),
    server(
        T::WearReliquary,
        On::RelicChanged,
        avatar::equip::wear_reliquary,
        Some(avatar::equip::wear_reliquary_refresh),
    ),
    server(
        T::UpgradeTalent,
        On::SkillUpgraded,
        avatar::upgrade_talent,
        Some(avatar::upgrade_talent_refresh),
    ),
    leaf(T::UnlockRecipe),
    server(
        T::ReliquarySetNum,
        On::RelicChanged,
        avatar::equip::reliquary_set_num,
        Some(avatar::equip::reliquary_set_num_refresh),
    ),
    server(
        T::ObtainMaterialNum,
        On::ItemsObtained,
        item::obtain_listed,
        None,
    ),
    server(
        T::ObtainReliquaryNum,
        On::ItemsObtained,
        item::obtain_reliquary,
        None,
    ),
    leaf(T::GachaNum),
    server(
        T::AnyReliquaryUpgrade,
        On::RelicUpgraded,
        avatar::equip::any_relic_upgrade,
        None,
    ),
    server(
        T::FetterLevelAvatarNum,
        On::FetterLevelUpdated,
        avatar::fetter_level_avatar_num,
        Some(avatar::fetter_level_avatar_num_refresh),
    ),
    leaf(T::SkilledAtRecipe),
    server(
        T::ReliquaryUpgradeEqualRankLevel,
        On::RelicUpgraded,
        avatar::equip::relic_upgrade_equal_rank,
        Some(avatar::equip::relic_upgrade_equal_rank_refresh),
    ),
    server(
        T::SpecifiedWeaponUpgrade,
        On::WeaponUpgraded,
        avatar::equip::specified_weapon_upgrade,
        Some(avatar::equip::specified_weapon_upgrade_refresh),
    ),
    server(
        T::SpecifiedWeaponAwaken,
        On::WeaponRefined,
        avatar::equip::specified_weapon_awaken,
        Some(avatar::equip::specified_weapon_awaken_refresh),
    ),
    leaf(T::UnlockSpecificRecipeOr),
    server(
        T::PossessMaterialNum,
        On::ItemsObtained,
        item::possess_material,
        Some(item::possess_material_refresh),
    ),
    leaf(T::ExhibitionAccumulableValue),
    leaf(T::ExhibitionReplaceableValueSettleNum),
    server(
        T::AnyWeaponUpgradeNum,
        On::WeaponUpgraded,
        avatar::equip::any_weapon_upgrade,
        None,
    ),
    server(
        T::AnyReliquaryUpgradeNum,
        On::RelicUpgraded,
        avatar::equip::any_relic_upgrade,
        None,
    ),
    leaf(T::ActivityScoreExceedValue),
    leaf(T::UnlockSpecificForgeOr),
    leaf(T::UnlockSpecificAnimalCodex),
    server(
        T::ObtainItemNum,
        On::ItemsObtained,
        item::obtain_listed,
        None,
    ),
    server(
        T::CaptureAnimal,
        On::AnimalCaptured,
        world::capture_animal,
        None,
    ),
    server(
        T::AvatarPromoteExcludingPlayer,
        On::AvatarPromoted,
        avatar::avatar_promote_excluding_player,
        Some(avatar::avatar_promote_excluding_player_refresh),
    ),
    server(T::DailyTask, On::DailyTaskFinished, quest::daily_task, None),
    server(T::RandTask, On::RandTaskFinished, quest::rand_task, None),
    server(
        T::AvatarExpedition,
        On::ExpeditionFinished,
        avatar::avatar_expedition,
        None,
    ),
    leaf(T::FinishTowerLevel),
    server(
        T::WorldBossReward,
        On::BossChestTaken,
        dungeon::world_boss_reward,
        Some(dungeon::world_boss_reward_refresh),
    ),
    server(
        T::FinishDungeon,
        On::DungeonFinished,
        dungeon::finish_dungeon,
        None,
    ),
    server(
        T::StartAvatarExpedition,
        On::ExpeditionStarted,
        avatar::start_avatar_expedition,
        None,
    ),
    leaf(T::OpenBlossomChest),
    leaf(T::FinishBlossomProgress),
    leaf(T::DoneTowerGadgetUnhurt),
    leaf(T::DoneTowerStars),
    leaf(T::DoneTowerUnhurt),
    server(
        T::StealFoodTimes,
        On::MpAreaGathered,
        world::steal_food_times,
        None,
    ),
    server(
        T::DoneDungeonWithSameElementAvatars,
        On::DungeonTeamDone,
        dungeon::done_dungeon_with_same_element_avatars,
        None,
    ),
    leaf(T::FinishDailyDeliveryNum),
    leaf(T::TowerStarsNum),
    leaf(T::FinishSpecifedTypeBlossomNum),
    leaf(T::FinishSpecifedTypeBlossomClimateMeter),
    leaf(T::FinishBlossomGroupVariableGt),
    leaf(T::EffigyChallengeScore),
    leaf(T::FinishRoutine),
    leaf(T::ActivityExpeditionFinish),
    leaf(T::ActivityChannellerSlabFinishAllCamp),
    leaf(T::ActivityChannellerSlabLoopDungeonTotalScore),
    leaf(T::GroupSummerTimeSprintBoatReachPoints),
    server(
        T::WeeklyBossKill,
        On::WeeklyBossKilled,
        dungeon::weekly_boss_kill,
        None,
    ),
    server(
        T::BounceConjuringFinishCount,
        On::GalleryTimeUp,
        scene::gallery_time_up,
        None,
    ),
    leaf(T::BounceConjuringScore),
    server(
        T::GroupVariableSetValueTo,
        On::GroupVariableSet,
        world::group_variable_set_value_to,
        None,
    ),
    server(
        T::KillGadgetsBySpecificSkill,
        On::GadgetKilledByAbility,
        world::kill_gadgets_by_specific_skill,
        None,
    ),
    server(
        T::KillMonstersWithoutVehicle,
        On::KilledWithoutVehicle,
        world::kill_monsters_without_vehicle,
        None,
    ),
    server(
        T::KillMonsterInArea,
        On::MonsterDied,
        world::kill_monster_in_area,
        None,
    ),
    server(
        T::EnterVehicle,
        On::VehicleEntered,
        scene::enter_vehicle,
        None,
    ),
    server(
        T::VehicleDuration,
        On::VehicleExited,
        scene::vehicle_duration,
        None,
    ),
    server(
        T::VehicleFriends,
        On::VehicleFriends,
        scene::vehicle_friends,
        None,
    ),
    server(
        T::VehicleKilledByMonster,
        On::VehicleKilled,
        scene::vehicle_killed_by_monster,
        None,
    ),
    server(T::VehicleDash, On::VehicleDashed, scene::vehicle_dash, None),
    leaf(T::DoCook),
    leaf(T::DoForge),
    leaf(T::DoCompound),
    leaf(T::DoCombine),
    leaf(T::BuyShopGoods),
    leaf(T::ForgeWeapon),
    leaf(T::BuyShopGoodsAnd),
    server(
        T::MpPlayBattleWin,
        On::ScenePlayBattleSettled,
        scene::mp_play_battle_win,
        None,
    ),
    server(
        T::KillGroupMonster,
        On::MonsterKilled,
        scene::kill_group,
        None,
    ),
    server(
        T::CrucibleElementScore,
        On::MpPlayBattleSettled,
        scene::crucible_element_score,
        None,
    ),
    server(
        T::MpDungeonTimes,
        On::DungeonFinished,
        dungeon::mp_dungeon_times,
        None,
    ),
    server(
        T::MpKillMonsterNum,
        On::MpMonsterKilled,
        world::mp_kill_monster_num,
        None,
    ),
    server(
        T::CrucibleMaxBall,
        On::CrucibleMaxBall,
        scene::crucible_max_ball,
        None,
    ),
    server(
        T::CrucibleMaxScore,
        On::CrucibleMaxScore,
        scene::crucible_max_score,
        None,
    ),
    server(
        T::CrucibleSubmitBall,
        On::CrucibleBallSubmitted,
        scene::crucible_submit_ball,
        None,
    ),
    server(
        T::CrucibleWorldLevelScore,
        On::MpPlayBattleSettled,
        scene::crucible_world_level_score,
        None,
    ),
    server(
        T::MpPlayGroupStatistic,
        On::ScenePlayBattleSettled,
        scene::mp_play_group_statistic,
        None,
    ),
    server(
        T::KillGroupSpecificMonster,
        On::MonsterKilled,
        scene::kill_group_specific,
        None,
    ),
    server(
        T::ReachMpPlayScore,
        On::ScenePlayBattleSettleResult,
        scene::reach_mp_play_score,
        None,
    ),
    server(
        T::ReachMpPlayRecord,
        On::ScenePlayBattleSettleResult,
        scene::reach_mp_play_record,
        None,
    ),
    leaf(T::TreasureMapDoneRegion),
    leaf(T::FinishFindHilichurlLevel),
    leaf(T::CombineItem),
    server(
        T::FinishChallengeInDuration,
        On::ChallengeSucceeded,
        challenge::finish_challenge_in_duration,
        None,
    ),
    server(
        T::FinishChallengeLeftTime,
        On::ChallengeSucceeded,
        challenge::finish_challenge_left_time,
        None,
    ),
    server(
        T::MpKillMonsterIdNum,
        On::MpMonsterKilled,
        world::mp_kill_monster_id_num,
        None,
    ),
    server(
        T::Login,
        On::LoggedIn,
        player::login,
        Some(player::login_refresh),
    ),
    server(T::CostMaterial, On::ItemsLost, item::cost_listed, None),
    leaf(T::DeliverItemToSalesman),
    server(T::UseItem, On::ItemUsed, item::use_listed, None),
    server(
        T::AccumulateDailyLogin,
        On::LoggedIn,
        player::login,
        Some(player::login_refresh),
    ),
    server(
        T::FinishChallenge,
        On::ChallengeSucceeded,
        challenge::finish_challenge,
        None,
    ),
    leaf(T::MechanicusKillMonster),
    leaf(T::MechanicusDifficultEq),
    leaf(T::FleurFairDungeonFinishInLimitTime),
    leaf(T::FleurFairDungeonFinishKeepEnergy),
    leaf(T::FleurFairDungeonFinishWithGroupVariable),
    leaf(T::FleurFairDungeonFinishWithBuffNum),
    leaf(T::FleurFairDungeonMissionFinish),
    leaf(T::FinishDungeonAndChallengeRemainTimeGreaterThan),
    leaf(T::FinishDungeonWithMistTrialStat),
    leaf(T::DungeonMistTrialStat),
    server(
        T::LevelAvatarFinishDungeonCount,
        On::DungeonFinished,
        dungeon::level_avatar_finish_dungeon_count,
        None,
    ),
    leaf(T::ChessReachLevel),
    leaf(T::ChessDungeonSuccWithTowerCountLessOrEqual),
    leaf(T::RogueKillMonsterNum),
    leaf(T::RogueFinishWithoutUsingSpringCell),
    leaf(T::RogueFinishAllChallengeCell),
    leaf(T::RogueFinishWithAvatarElementTypeNumLessThan),
    leaf(T::RogueFinishWithAvatarNumLessThan),
    leaf(T::RogueFinishNoAvatarDead),
    leaf(T::RogueShikigamiUpgrade),
    leaf(T::RogueCurseNum),
    leaf(T::RogueSelectCardNum),
    server(
        T::FinishQuestAnd,
        On::QuestFinished,
        quest::finish_quest_and,
        Some(quest::finish_quest_and_refresh),
    ),
    server(
        T::FinishQuestOr,
        On::QuestFinished,
        quest::finish_quest_or,
        Some(quest::finish_quest_or_refresh),
    ),
    leaf(T::DailyTaskVarEqual),
    leaf(T::QuestGlobalVarEqual),
    server(T::TalkNum, On::TalkCompleted, world::talk_num, None),
    server(
        T::FinishParentQuestAnd,
        On::ParentQuestFinished,
        quest::finish_parent_and,
        Some(quest::finish_parent_and_refresh),
    ),
    server(
        T::FinishParentQuestOr,
        On::ParentQuestFinished,
        quest::finish_parent_or,
        Some(quest::finish_parent_or_refresh),
    ),
    leaf(T::ElementReactionTimelimitNum),
    leaf(T::ElementReactionTimelimitKillNum),
    leaf(T::ElementReactionTimelimitDamageNum),
    server(
        T::AbilityStatePassTime,
        On::AbilityStatePassed,
        stats::ability_state_pass_time,
        None,
    ),
    server(
        T::MaxCriticalDamage,
        On::RecordRaised,
        stats::max_critical_damage,
        Some(stats::max_critical_damage_refresh),
    ),
    leaf(T::FullSatiationTeamAvatarNum),
    server(
        T::KilledByCertainMonster,
        On::AvatarKilled,
        scene::killed_by_monster,
        None,
    ),
    server(T::CurAvatarHurt, On::Interval, stats::cur_avatar_hurt, None),
    server(
        T::CurAvatarAbilityState,
        On::IntervalAbilityStates,
        stats::cur_avatar_ability_state,
        None,
    ),
    leaf(T::UseEnergySkillNumTimelimit),
    server(
        T::ShieldSourceNum,
        On::ShieldSourceNumUpdated,
        avatar::shield_source_num,
        None,
    ),
    server(
        T::CurAvatarHurtBySpecificAbility,
        On::IntervalHurtByAbility,
        stats::cur_avatar_hurt_by_specific_ability,
        None,
    ),
    server(
        T::KilledBySpecificAbility,
        On::KilledByAbility,
        stats::killed_by_specific_ability,
        None,
    ),
    server(
        T::MaxDashTime,
        On::RecordRaised,
        stats::max_dash_time,
        Some(stats::max_dash_time_refresh),
    ),
    server(
        T::MaxFlyTime,
        On::RecordRaised,
        stats::max_fly_time,
        Some(stats::max_fly_time_refresh),
    ),
    server(
        T::MaxFlyMapDistance,
        On::RecordRaised,
        stats::max_fly_map_distance,
        Some(stats::max_fly_map_distance_refresh),
    ),
    leaf(T::SitDownInPoint),
    server(T::Dash, On::Interval, stats::dash, None),
    server(T::Climb, On::Interval, stats::climb, None),
    server(T::Fly, On::Interval, stats::fly, None),
    leaf(T::CityReputationLevel),
    leaf(T::CityReputationFinishRequest),
    leaf(T::HuntingFinishNum),
    leaf(T::HuntingFailNum),
    leaf(T::OfferingLevel),
    leaf(T::MiracleRingDeliverItem),
    leaf(T::MiracleRingTakeReward),
    leaf(T::GalleryBalloonReachScore),
    leaf(T::GalleryFallReachScore),
    leaf(T::FleurFairMusicGameReachScore),
    leaf(T::MainCoopSavePointAnd),
    leaf(T::MainCoopSavePointOr),
    leaf(T::MainCoopVarEqual),
    leaf(T::FinishAllArenaChallengeWatcherInSchedule),
    leaf(T::GalleryBuoyantCombatReachScore),
    leaf(T::BuoyantCombatReachNewScoreLevel),
    leaf(T::PlaceMiracleRing),
    leaf(T::WinterCampSnowmanCompleiet),
    leaf(T::ObtainWoodType),
    leaf(T::ObtainWoodCount),
    leaf(T::UnlockFurnitureCount),
    leaf(T::FurnitureMake),
    leaf(T::HomeLevel),
    leaf(T::HomeCoin),
    leaf(T::HomeComfortLevel),
    leaf(T::HomeLimitedShopBuy),
    leaf(T::FurnitureSuiteType),
    leaf(T::ArrangementFurnitureCount),
    leaf(T::EnterSelfHome),
    leaf(T::HomeModuleComfortValue),
    leaf(T::HomeEnterRoom),
    leaf(T::HomeAvatarIn),
    leaf(T::HomeAvatarRewardEventCount),
    leaf(T::HomeAvatarTalkFinishCount),
    leaf(T::HomeAvatarRewardEventAllCount),
    leaf(T::HomeAvatarTalkFinishAllCount),
    leaf(T::HomeAvatarFetterGet),
    leaf(T::HomeAvatarInCount),
    leaf(T::HomeDoPlant),
    leaf(T::ArrangementFurniture),
    leaf(T::HomeGatherCount),
    leaf(T::HomeFieldGatherCount),
    leaf(T::HomeUnlockBgmCount),
    leaf(T::FishingSuccNum),
    client(T::FishingKeepBonus),
    leaf(T::EmptyFishPool),
    leaf(T::FishingFailNum),
    leaf(T::ShockFishNum),
    leaf(T::BartenderFinishStoryModule),
    leaf(T::BartenderChallengeModuleLevelScore),
    leaf(T::BartenderUnlockFormula),
    server(
        T::CaptureEnvAnimalReachNum,
        On::EnvAnimalCaught,
        world::capture_env_animal_reach_num,
        None,
    ),
    leaf(T::SpiceMakeFormulaTimes),
    leaf(T::SpiceMakeFormulaSuccessfulTimes),
    leaf(T::IrodoriFinishFlowerTheme),
    leaf(T::IrodoriFinishMasterStage),
    leaf(T::IrodoriChessStageReachScore),
    leaf(T::IrodoriFinishPoetryTheme),
    leaf(T::CrystalLinkLevelScoreReach),
    leaf(T::CrystalLinkTotalMaxScoreReach),
    leaf(T::LuminanceStoneChallengeScoreReach),
    leaf(T::GachaFinishStageId),
    leaf(T::GachaMakeRobotNum),
    leaf(T::GachaGetRobotNum),
    leaf(T::GachaConvertRobotNum),
    leaf(T::FinishRogueDiaryStage),
    leaf(T::FinishRogueDiaryStageRound),
    leaf(T::GearFinishLevelId),
    leaf(T::GearFinishJigsawPicture),
    leaf(T::GravenInnocencePhotoCompleteNum),
    leaf(T::GravenInnocenceCampFinishLevel),
    leaf(T::InstableSprayReachScore),
    leaf(T::TreasureSeelieDoneRegion),
    leaf(T::VintageHuntingScore),
    leaf(T::VintageHuntingCaptureNum),
    leaf(T::VintageHuntingCaptureNoBattleNum),
    leaf(T::VintageHuntingCaptureType),
    leaf(T::VintageHuntingFinishBoss),
    leaf(T::VintageHuntingFinishBossInTime),
    leaf(T::VintageDecorationComplete),
    leaf(T::VintageCollectDecorationNum),
    leaf(T::VintageFinishCamp),
    leaf(T::VintageMarketCoinA),
    leaf(T::VintageHuntingBossGoWeak),
    leaf(T::VintageMarketContentFinish),
    leaf(T::FungusFighterCaptureFungus),
    leaf(T::FungusFighterCultivateFungus),
    leaf(T::EffigyChallengeV2FinishRoom),
    leaf(T::CharAmusementFinishStageId),
    leaf(T::GcgObtainCard),
    leaf(T::GcgObtainCharacterCard),
    leaf(T::GcgFinishWeekChallenge),
    leaf(T::GcgWorldChallengeTotalStarNum),
    leaf(T::GcgValidDeckNum),
    leaf(T::GcgUnlockGoldFaceNum),
    leaf(T::GcgUnlockCharacterGoldFaceNum),
    leaf(T::GcgFullProficiencyCharacterNum),
    leaf(T::GcgFinishHardCharacterChallenge),
    leaf(T::GcgFinishNormalBossChallenge),
    leaf(T::GcgFinishHardBossChallenge),
    client(T::GcgShareDeck),
    leaf(T::GcgChallengeProgress),
    leaf(T::BuyShopItemId),
    leaf(T::BuyShopGoodsCount),
    leaf(T::FungusFighterTrainingReachScore),
    leaf(T::CoinCollectResultReach),
    server(
        T::EnterSceneNotDungeon,
        On::SceneEntered,
        scene::enter_scene_not_dungeon,
        Some(scene::enter_scene_not_dungeon_refresh),
    ),
    leaf(T::ElectroherculesBattleFinishLevel),
    recovered_client(T::NatlanRelationComplete),
    recovered_client(T::MusicGameBookOpen),
    recovered_client(T::MusicGameBookBeatOpen),
    recovered_client(T::MusicGameBookAlbumOpen),
    recovered_client(T::MusicGameBookFirstPlay),
    recovered_client(T::RelicDustPage),
    recovered_client(T::OpenInstrumentWidgetPage),
    recovered_client(T::MusicGameBookOfficialDetailOpen),
    recovered_client(T::MusicGameBookModPageOpen),
    recovered_client(T::DungeonRewindHint),
    recovered_client(T::AdventureGlossaryUnlock),
    recovered_leaf(T::Level1AreaExplorePercent),
    recovered_server(
        T::UnlockAnySpecificArea,
        On::AreaUnlocked,
        scene::unlock_any_specific_area,
        Some(scene::unlock_any_specific_area_refresh),
    ),
    recovered_leaf(T::MultiSceneLevel1AreaExplorePercent),
    recovered_server(
        T::MultiSceneUnlockAnySpecificArea,
        On::AreaUnlocked,
        scene::multi_scene_unlock_any_specific_area,
        Some(scene::multi_scene_unlock_any_specific_area_refresh),
    ),
    recovered_leaf(T::MultiAreaExplorePercent),
    recovered_server(
        T::AnyWeaponUpgradeLevel,
        On::WeaponUpgraded,
        avatar::equip::any_weapon_upgrade_level,
        None,
    ),
    recovered_server(
        T::AnyAvatarUpgradeLevel,
        On::AvatarLevelUp,
        avatar::any_avatar_upgrade_level,
        None,
    ),
    recovered_server(
        T::AnyRankLevelReliquaryUpgradeLevel,
        On::RelicUpgraded,
        avatar::equip::any_rank_level_relic_upgrade,
        None,
    ),
    recovered_leaf(T::TowerStarsNumCrossBpSchedule),
    recovered_leaf(T::FinishChapter),
    recovered_leaf(T::GcgPlayFestivalMode),
    recovered_leaf(T::GcgPveModeScroeReach),
    recovered_leaf(T::GcgPveInfiniteScroeReach),
    recovered_leaf(T::GcgPvePuzzleWin),
    recovered_client(T::RoleCombatOpenShop),
    recovered_leaf(T::RoleCombatFinishRound),
    recovered_client(T::RoleCombatOpenBuildEventDetail),
    recovered_client(T::CharMasterOpenDetailPage),
    recovered_client(T::OpenTeamSideSelectDialog),
    recovered_leaf(T::ReunionFinishWatcher),
    recovered_leaf(T::GcgAutoBattleCardRoundWinNumReach),
    recovered_leaf(T::GcgAutoBattleCardFinishRoundNumReach),
    recovered_leaf(T::FinishActivityPlayLevel),
    recovered_leaf(T::ActivityPlayLevelSucc),
    recovered_leaf(T::ActivityPlayLevelSuccInTime),
    recovered_leaf(T::ActivityPlayLevelSuccScoreReach),
    recovered_leaf(T::ActivityPlayLevelSuccWithCollectNum),
    recovered_leaf(T::ActivityPlayLevelSuccWithHitPoint),
    recovered_leaf(T::LeyLineChallengeFinishDifficulty),
    recovered_leaf(T::LeyLineChallengeConsumeResin),
    recovered_server(T::ConsumeResin, On::ItemsLost, item::consume_resin, None),
    recovered_leaf(T::BeyondFinishPlayCntReach),
    recovered_client(T::ClientSubscribeBeyondLevel),
    recovered_client(T::ClientOpenEditBeyondPersonal),
    recovered_server(
        T::AnyTpsWeaponAccessoryNumReach,
        On::GunAccessoryUnlocked,
        avatar::equip::any_gun_accessories,
        Some(avatar::equip::any_gun_accessories_refresh),
    ),
    recovered_server(
        T::TpsWeaponAccessoryNumReach,
        On::GunAccessoryUnlocked,
        avatar::equip::listed_gun_accessories,
        Some(avatar::equip::listed_gun_accessories_refresh),
    ),
];

/// Binary search, `None` meaning watchers of `kind` never progress.
pub fn handler(kind: WatcherTriggerType) -> Option<&'static TriggerHandler> {
    let index = HANDLERS
        .binary_search_by(|entry| entry.kind.cmp(&kind))
        .ok()?;
    Some(&HANDLERS[index])
}

/// The ids a `;` or `,` separated param holds, the 3.4 data uses both.
pub fn id_set(config: &WatcherConfig, slot: usize) -> Vec<u32> {
    let Some(param) = config.params.get(slot) else {
        return Vec::new();
    };
    param
        .split([';', ','])
        .filter_map(|id| id.trim().parse().ok())
        .collect()
}

/// Crossing checks: the event moved the value from below `target` to at least it.
pub(crate) fn crossed(old: u32, new: u32, target: u32) -> bool {
    old < target && target <= new
}

#[cfg(test)]
mod tests {
    use open_shen_resources::TypeName;

    use super::*;
    use crate::state::{WatcherId, WatcherKind};
    use crate::testing::{Harness, config};

    const ID: WatcherId = WatcherId::new(WatcherKind::Investigation, 1);

    #[test]
    fn handler_table_is_sorted_and_unique() {
        assert!(HANDLERS.windows(2).all(|pair| pair[0].kind < pair[1].kind));
    }

    #[test]
    fn official_entries_are_3_4_types_and_recovered_ones_later_types() {
        for entry in HANDLERS {
            let official = entry.provenance == Provenance::Official;
            assert_eq!(entry.kind.is_official(), official, "{:?}", entry.kind);
        }
    }

    #[test]
    fn every_recovered_client_type_has_a_7_2_code() {
        let codes = open_shen_proto::client_codes("v72");
        let coded: Vec<&str> = codes
            .iter()
            .filter(|code| code.family == crate::client::TRIGGER_FAMILY)
            .map(|code| code.name)
            .collect();
        let recovered: Vec<&str> = HANDLERS
            .iter()
            .filter(|entry| entry.provenance == Provenance::Recovered)
            .filter(|entry| matches!(entry.mode, TriggerMode::Client))
            .map(|entry| entry.kind.excel_name())
            .collect();

        assert_eq!(recovered.len(), 17);
        for name in &recovered {
            assert!(coded.contains(name), "{name}");
        }

        assert_eq!(coded.len(), recovered.len());
    }

    #[test]
    fn an_unsupported_kind_has_no_handler() {
        assert!(handler(T::ActivityChannellerSlabFinishAllOneoffDungeon).is_none());
        assert!(handler(T::FinishQuestAnd).is_some());
    }

    #[test]
    fn the_assumed_post_3_4_kinds_are_recovered_and_two_are_leaves() {
        let provenance = |kind| handler(kind).map(|entry| entry.provenance);
        let mode = |kind| handler(kind).map(|entry| &entry.mode);

        let relic = T::AnyRankLevelReliquaryUpgradeLevel;
        assert_eq!(provenance(relic), Some(Provenance::Recovered));
        assert!(matches!(mode(relic), Some(TriggerMode::Server { .. })));
        for kind in [T::TowerStarsNumCrossBpSchedule, T::FinishChapter] {
            assert_eq!(provenance(kind), Some(Provenance::Recovered), "{kind:?}");
            assert!(matches!(mode(kind), Some(TriggerMode::Leaf)), "{kind:?}");
        }
    }

    #[test]
    fn a_wonderland_play_report_adds_one_to_its_paramless_watchers() {
        let mut harness = Harness::new();
        let watcher = config(T::BeyondFinishPlayCntReach, ["", "", "", "", ""], 3);
        harness.add(ID, &watcher);

        for _ in 0..2 {
            harness.run(|world, player| {
                crate::report(world, player, T::BeyondFinishPlayCntReach, 0, 1)
            });
        }

        assert_eq!(harness.progress(ID).unwrap().cur, 2);
    }

    #[test]
    fn the_3_4_client_watchers_are_the_thirteen_client_entries() {
        let clients = HANDLERS
            .iter()
            .filter(|entry| entry.provenance == Provenance::Official)
            .filter(|entry| matches!(entry.mode, TriggerMode::Client))
            .count();

        assert_eq!(clients, 13);
    }

    #[test]
    fn coin_collect_result_reach_is_a_leaf_the_gallery_settle_reports() {
        let mode = handler(T::CoinCollectResultReach).map(|entry| &entry.mode);

        assert!(matches!(mode, Some(TriggerMode::Leaf)));
    }

    #[test]
    fn the_slab_finish_all_camp_kind_is_a_leaf_and_the_unraised_oneoff_kind_has_no_entry() {
        let mode = handler(T::ActivityChannellerSlabFinishAllCamp).map(|entry| &entry.mode);

        assert!(matches!(mode, Some(TriggerMode::Leaf)));
        assert!(handler(T::ActivityChannellerSlabFinishAllOneoffDungeon).is_none());
    }

    #[test]
    fn the_effigy_and_slab_loop_score_kinds_are_leaves_their_settles_report() {
        for kind in [
            T::EffigyChallengeScore,
            T::ActivityChannellerSlabLoopDungeonTotalScore,
        ] {
            let mode = handler(kind).map(|entry| &entry.mode);
            assert!(matches!(mode, Some(TriggerMode::Leaf)), "{kind:?}");
        }
    }

    #[test]
    fn the_crystal_link_score_kinds_are_leaves_its_settle_reports() {
        for kind in [
            T::CrystalLinkLevelScoreReach,
            T::CrystalLinkTotalMaxScoreReach,
        ] {
            let mode = handler(kind).map(|entry| &entry.mode);
            assert!(matches!(mode, Some(TriggerMode::Leaf)), "{kind:?}");
        }
    }

    #[test]
    fn instable_spray_reach_score_is_a_leaf_the_settle_reports() {
        let mode = handler(T::InstableSprayReachScore).map(|entry| &entry.mode);

        assert!(matches!(mode, Some(TriggerMode::Leaf)));
    }

    #[test]
    fn fungus_cultivate_is_a_leaf_the_gm_cultivation_reports() {
        let mode = handler(T::FungusFighterCultivateFungus).map(|entry| &entry.mode);

        assert!(matches!(mode, Some(TriggerMode::Leaf)));
    }

    #[test]
    fn fungus_training_reach_score_is_a_leaf_the_training_settle_reports() {
        let mode = handler(T::FungusFighterTrainingReachScore).map(|entry| &entry.mode);

        assert!(matches!(mode, Some(TriggerMode::Leaf)));
    }

    #[test]
    fn sit_down_in_point_is_a_leaf_the_seam_reports() {
        let mode = handler(T::SitDownInPoint).map(|entry| &entry.mode);
        assert!(matches!(mode, Some(TriggerMode::Leaf)));
    }

    #[test]
    fn the_miracle_ring_kinds_are_leaves_the_ring_reports() {
        for kind in [
            T::PlaceMiracleRing,
            T::MiracleRingDeliverItem,
            T::MiracleRingTakeReward,
        ] {
            let mode = handler(kind).map(|entry| &entry.mode);
            assert!(matches!(mode, Some(TriggerMode::Leaf)), "{kind:?}");
        }
    }

    #[test]
    fn the_rogue_avatar_num_and_shikigami_kinds_are_leaves_the_roguelike_reports() {
        for kind in [
            T::RogueFinishWithAvatarNumLessThan,
            T::RogueShikigamiUpgrade,
        ] {
            let mode = handler(kind).map(|entry| &entry.mode);
            assert!(matches!(mode, Some(TriggerMode::Leaf)), "{kind:?}");
        }
    }

    #[test]
    fn the_rogue_settle_and_kill_kinds_are_leaves_the_roguelike_reports() {
        for kind in [
            T::RogueKillMonsterNum,
            T::RogueFinishWithoutUsingSpringCell,
            T::RogueFinishAllChallengeCell,
            T::RogueFinishWithAvatarElementTypeNumLessThan,
            T::RogueFinishNoAvatarDead,
        ] {
            let mode = handler(kind).map(|entry| &entry.mode);

            assert!(matches!(mode, Some(TriggerMode::Leaf)), "{kind:?}");
        }
    }

    #[test]
    fn the_treasure_map_region_and_irodori_theme_kinds_are_leaves_their_activities_report() {
        for kind in [
            T::TreasureMapDoneRegion,
            T::IrodoriFinishFlowerTheme,
            T::IrodoriFinishPoetryTheme,
        ] {
            let mode = handler(kind).map(|entry| &entry.mode);
            assert!(matches!(mode, Some(TriggerMode::Leaf)), "{kind:?}");
        }
    }

    #[test]
    fn irodori_finish_master_stage_is_a_leaf_the_master_settle_reports() {
        let mode = handler(T::IrodoriFinishMasterStage).map(|entry| &entry.mode);

        assert!(matches!(mode, Some(TriggerMode::Leaf)));
    }

    #[test]
    fn irodori_chess_stage_reach_score_is_a_leaf_the_chess_settle_reports() {
        let mode = handler(T::IrodoriChessStageReachScore).map(|entry| &entry.mode);

        assert!(matches!(mode, Some(TriggerMode::Leaf)));
    }

    #[test]
    fn winter_camp_snowman_compleiet_is_a_leaf_the_snowman_edit_reports() {
        let mode = handler(T::WinterCampSnowmanCompleiet).map(|entry| &entry.mode);

        assert!(matches!(mode, Some(TriggerMode::Leaf)));
    }

    #[test]
    fn gacha_num_is_a_leaf_the_wish_reports() {
        let mode = handler(T::GachaNum).map(|entry| &entry.mode);

        assert!(matches!(mode, Some(TriggerMode::Leaf)));
    }

    #[test]
    fn the_shop_buys_are_leaves_the_shop_reports() {
        for kind in [
            T::BuyShopGoods,
            T::BuyShopGoodsAnd,
            T::BuyShopItemId,
            T::BuyShopGoodsCount,
        ] {
            let mode = handler(kind).map(|entry| &entry.mode);
            assert!(matches!(mode, Some(TriggerMode::Leaf)), "{kind:?}");
        }
    }

    #[test]
    fn the_fishing_counts_are_leaves_and_keep_bonus_stays_client() {
        for kind in [
            T::FishingSuccNum,
            T::EmptyFishPool,
            T::FishingFailNum,
            T::ShockFishNum,
        ] {
            let mode = handler(kind).map(|entry| &entry.mode);
            assert!(matches!(mode, Some(TriggerMode::Leaf)), "{kind:?}");
        }

        let keep = handler(T::FishingKeepBonus).map(|entry| &entry.mode);
        assert!(matches!(keep, Some(TriggerMode::Client)));
    }

    #[test]
    fn the_card_game_kinds_are_leaves_and_the_unraised_ones_have_no_entry() {
        for kind in [
            T::GcgObtainCard,
            T::GcgObtainCharacterCard,
            T::GcgWorldChallengeTotalStarNum,
            T::GcgValidDeckNum,
            T::GcgUnlockGoldFaceNum,
            T::GcgUnlockCharacterGoldFaceNum,
            T::GcgFullProficiencyCharacterNum,
            T::GcgFinishHardCharacterChallenge,
            T::GcgFinishNormalBossChallenge,
            T::GcgFinishHardBossChallenge,
            T::GcgFinishWeekChallenge,
            T::GcgChallengeProgress,
        ] {
            let mode = handler(kind).map(|entry| &entry.mode);
            assert!(matches!(mode, Some(TriggerMode::Leaf)), "{kind:?}");
        }
        assert!(handler(T::GcgObtainCoin).is_none());
    }

    #[test]
    fn the_card_game_pve_score_kind_is_a_recovered_leaf_its_settle_reports() {
        let entry = handler(T::GcgPveModeScroeReach);

        assert!(matches!(
            entry.map(|entry| &entry.mode),
            Some(TriggerMode::Leaf)
        ));
        assert_eq!(
            entry.map(|entry| entry.provenance),
            Some(Provenance::Recovered)
        );
    }

    #[test]
    fn the_endless_swarm_score_and_puzzle_win_kinds_are_recovered_leaves_their_settles_report() {
        for kind in [T::GcgPveInfiniteScroeReach, T::GcgPvePuzzleWin] {
            let entry = handler(kind);

            let mode = entry.map(|entry| &entry.mode);
            assert!(matches!(mode, Some(TriggerMode::Leaf)), "{kind:?}");
            let provenance = entry.map(|entry| entry.provenance);
            assert_eq!(provenance, Some(Provenance::Recovered), "{kind:?}");
        }
    }

    #[test]
    fn the_festival_and_automatic_artistry_kinds_are_recovered_leaves_their_settles_report() {
        for kind in [
            T::GcgPlayFestivalMode,
            T::GcgAutoBattleCardRoundWinNumReach,
            T::GcgAutoBattleCardFinishRoundNumReach,
        ] {
            let entry = handler(kind);

            let mode = entry.map(|entry| &entry.mode);
            assert!(matches!(mode, Some(TriggerMode::Leaf)), "{kind:?}");
            let provenance = entry.map(|entry| entry.provenance);
            assert_eq!(provenance, Some(Provenance::Recovered), "{kind:?}");
        }
    }

    #[test]
    fn home_do_plant_is_a_leaf_the_home_sowing_reports() {
        let mode = handler(T::HomeDoPlant).map(|entry| &entry.mode);

        assert!(matches!(mode, Some(TriggerMode::Leaf)));
    }

    #[test]
    fn the_animal_codex_and_reputation_level_reports_are_leaves() {
        for kind in [T::UnlockSpecificAnimalCodex, T::CityReputationLevel] {
            let mode = handler(kind).map(|entry| &entry.mode);
            assert!(matches!(mode, Some(TriggerMode::Leaf)), "{kind:?}");
        }
    }

    #[test]
    fn activity_score_exceed_value_is_a_leaf_the_score_add_reports() {
        let mode = handler(T::ActivityScoreExceedValue).map(|entry| &entry.mode);

        assert!(matches!(mode, Some(TriggerMode::Leaf)));
    }

    #[test]
    fn chess_reach_level_and_treasure_seelie_done_region_are_leaves_their_activities_report() {
        for kind in [T::ChessReachLevel, T::TreasureSeelieDoneRegion] {
            let mode = handler(kind).map(|entry| &entry.mode);
            assert!(matches!(mode, Some(TriggerMode::Leaf)), "{kind:?}");
        }
    }

    #[test]
    fn the_mechanicus_settle_and_chess_tower_count_kinds_are_leaves_their_settles_report() {
        for kind in [
            T::MechanicusKillMonster,
            T::MechanicusDifficultEq,
            T::ChessDungeonSuccWithTowerCountLessOrEqual,
        ] {
            let mode = handler(kind).map(|entry| &entry.mode);
            assert!(matches!(mode, Some(TriggerMode::Leaf)), "{kind:?}");
        }
    }

    #[test]
    fn the_fleur_fair_dungeon_finish_kinds_are_leaves_the_play_end_reports() {
        for kind in [
            T::FleurFairDungeonFinishInLimitTime,
            T::FleurFairDungeonFinishKeepEnergy,
            T::FleurFairDungeonFinishWithGroupVariable,
            T::FleurFairDungeonFinishWithBuffNum,
        ] {
            let mode = handler(kind).map(|entry| &entry.mode);
            assert!(matches!(mode, Some(TriggerMode::Leaf)), "{kind:?}");
        }
    }

    #[test]
    fn the_gear_kinds_are_leaves_the_gear_reports() {
        for kind in [T::GearFinishLevelId, T::GearFinishJigsawPicture] {
            let mode = handler(kind).map(|entry| &entry.mode);
            assert!(matches!(mode, Some(TriggerMode::Leaf)), "{kind:?}");
        }
    }

    #[test]
    fn the_gacha_kinds_are_leaves_the_gacha_activity_reports() {
        let kinds = [
            T::GachaFinishStageId,
            T::GachaMakeRobotNum,
            T::GachaGetRobotNum,
            T::GachaConvertRobotNum,
        ];
        for kind in kinds {
            let mode = handler(kind).map(|entry| &entry.mode);
            assert!(matches!(mode, Some(TriggerMode::Leaf)), "{kind:?}");
        }
    }

    #[test]
    fn the_rogue_curse_and_card_pick_kinds_are_leaves_the_roguelike_reports() {
        for kind in [T::RogueCurseNum, T::RogueSelectCardNum] {
            let mode = handler(kind).map(|entry| &entry.mode);

            assert!(matches!(mode, Some(TriggerMode::Leaf)), "{kind:?}");
        }
    }

    #[test]
    fn the_gallery_settle_kinds_are_leaves_their_settles_report() {
        for kind in [
            T::GalleryBuoyantCombatReachScore,
            T::BuoyantCombatReachNewScoreLevel,
            T::ElectroherculesBattleFinishLevel,
        ] {
            let mode = handler(kind).map(|entry| &entry.mode);
            assert!(matches!(mode, Some(TriggerMode::Leaf)), "{kind:?}");
        }
    }

    #[test]
    fn the_bartender_story_formula_and_level_kinds_are_leaves_the_bartender_reports() {
        let kinds = [
            T::BartenderFinishStoryModule,
            T::BartenderUnlockFormula,
            T::BartenderChallengeModuleLevelScore,
        ];
        for kind in kinds {
            let mode = handler(kind).map(|entry| &entry.mode);
            assert!(matches!(mode, Some(TriggerMode::Leaf)), "{kind:?}");
        }
    }

    #[test]
    fn deliver_item_to_salesman_is_a_leaf_the_salesman_delivery_reports() {
        let mode = handler(T::DeliverItemToSalesman).map(|entry| &entry.mode);

        assert!(matches!(mode, Some(TriggerMode::Leaf)));
    }

    #[test]
    fn the_spice_make_kinds_are_leaves_the_spice_reports() {
        for kind in [T::SpiceMakeFormulaTimes, T::SpiceMakeFormulaSuccessfulTimes] {
            let mode = handler(kind).map(|entry| &entry.mode);
            assert!(matches!(mode, Some(TriggerMode::Leaf)), "{kind:?}");
        }
    }

    #[test]
    fn bounce_conjuring_score_is_a_leaf_the_gallery_settle_reports() {
        let mode = handler(T::BounceConjuringScore).map(|entry| &entry.mode);

        assert!(matches!(mode, Some(TriggerMode::Leaf)));
    }

    #[test]
    fn vintage_decoration_complete_is_a_leaf_the_booth_reports() {
        let mode = handler(T::VintageDecorationComplete).map(|entry| &entry.mode);

        assert!(matches!(mode, Some(TriggerMode::Leaf)));
    }

    #[test]
    fn the_vintage_hunting_triggers_are_leaves_the_activity_reports() {
        let kinds = [
            T::VintageHuntingScore,
            T::VintageHuntingCaptureNum,
            T::VintageHuntingCaptureNoBattleNum,
            T::VintageHuntingCaptureType,
            T::VintageHuntingFinishBoss,
            T::VintageHuntingFinishBossInTime,
            T::VintageHuntingBossGoWeak,
        ];

        for kind in kinds {
            let mode = handler(kind).map(|entry| &entry.mode);
            assert!(matches!(mode, Some(TriggerMode::Leaf)), "{kind:?}");
        }
    }

    #[test]
    fn vintage_market_content_finish_is_a_leaf_the_store_reports() {
        let mode = handler(T::VintageMarketContentFinish).map(|entry| &entry.mode);

        assert!(matches!(mode, Some(TriggerMode::Leaf)));
    }

    #[test]
    fn finish_all_arena_challenge_is_a_leaf_the_arena_reports() {
        let mode = handler(T::FinishAllArenaChallengeWatcherInSchedule).map(|entry| &entry.mode);

        assert!(matches!(mode, Some(TriggerMode::Leaf)));
    }

    #[test]
    fn the_main_coop_kinds_are_leaves() {
        for kind in [
            T::MainCoopSavePointAnd,
            T::MainCoopSavePointOr,
            T::MainCoopVarEqual,
        ] {
            let mode = handler(kind).map(|entry| &entry.mode);
            assert!(matches!(mode, Some(TriggerMode::Leaf)), "{kind:?}");
        }
    }

    #[test]
    fn the_var_equal_kinds_and_the_timed_windows_are_leaves() {
        for kind in [
            T::DailyTaskVarEqual,
            T::QuestGlobalVarEqual,
            T::UseEnergySkillNumTimelimit,
            T::ElementReactionTimelimitNum,
            T::ElementReactionTimelimitKillNum,
            T::ElementReactionTimelimitDamageNum,
        ] {
            let mode = handler(kind).map(|entry| &entry.mode);
            assert!(matches!(mode, Some(TriggerMode::Leaf)), "{kind:?}");
        }
    }

    #[test]
    fn the_stygian_onslaught_kinds_are_recovered_leaves() {
        for kind in [
            T::LeyLineChallengeFinishDifficulty,
            T::LeyLineChallengeConsumeResin,
        ] {
            let entry = handler(kind);
            let provenance = entry.map(|entry| entry.provenance);
            let mode = entry.map(|entry| &entry.mode);
            assert_eq!(provenance, Some(Provenance::Recovered), "{kind:?}");
            assert!(matches!(mode, Some(TriggerMode::Leaf)), "{kind:?}");
        }
    }

    fn assert_recovered_leaves(kinds: &[WatcherTriggerType]) {
        for &kind in kinds {
            let entry = handler(kind);
            let provenance = entry.map(|entry| entry.provenance);
            let mode = entry.map(|entry| &entry.mode);
            assert_eq!(provenance, Some(Provenance::Recovered), "{kind:?}");
            assert!(matches!(mode, Some(TriggerMode::Leaf)), "{kind:?}");
        }
    }

    #[test]
    fn the_reunion_gift_kinds_are_recovered_a_leaf_and_a_resin_spend() {
        assert_recovered_leaves(&[T::ReunionFinishWatcher]);
        let resin = handler(T::ConsumeResin);
        assert_eq!(
            resin.map(|entry| entry.provenance),
            Some(Provenance::Recovered)
        );
        assert!(matches!(
            resin.map(|entry| &entry.mode),
            Some(TriggerMode::Server { on: EventKind::ItemsLost, .. })
        ));
    }

    #[test]
    fn the_explore_percent_kinds_are_recovered_leaves() {
        assert_recovered_leaves(&[
            T::Level1AreaExplorePercent,
            T::MultiSceneLevel1AreaExplorePercent,
            T::MultiAreaExplorePercent,
        ]);
    }

    #[test]
    fn the_activity_play_level_kinds_are_recovered_leaves() {
        assert_recovered_leaves(&[
            T::FinishActivityPlayLevel,
            T::ActivityPlayLevelSucc,
            T::ActivityPlayLevelSuccInTime,
            T::ActivityPlayLevelSuccScoreReach,
            T::ActivityPlayLevelSuccWithCollectNum,
            T::ActivityPlayLevelSuccWithHitPoint,
        ]);
    }

    #[test]
    fn id_sets_read_both_separators() {
        let config = WatcherConfig {
            trigger: TypeName::Known(T::ObtainMaterialNum),
            params: ["101;102", "7,8", "", "", ""].map(Box::from),
            progress: 1,
        };

        assert_eq!(id_set(&config, 0), [101, 102]);
        assert_eq!(id_set(&config, 1), [7, 8]);
        assert!(id_set(&config, 2).is_empty());
    }

    #[test]
    fn the_sprint_boat_reach_points_kind_is_a_leaf_the_races_report() {
        let mode = handler(T::GroupSummerTimeSprintBoatReachPoints).map(|entry| &entry.mode);

        assert!(matches!(mode, Some(TriggerMode::Leaf)));
    }

    #[test]
    fn the_graven_camp_finish_level_kind_is_a_leaf_the_camps_report() {
        let mode = handler(T::GravenInnocenceCampFinishLevel).map(|entry| &entry.mode);

        assert!(matches!(mode, Some(TriggerMode::Leaf)));
    }

    #[test]
    fn the_graven_photo_complete_num_kind_is_a_leaf_the_photos_report() {
        let mode = handler(T::GravenInnocencePhotoCompleteNum).map(|entry| &entry.mode);

        assert!(matches!(mode, Some(TriggerMode::Leaf)));
    }

    #[test]
    fn the_fleur_fair_dungeon_mission_finish_kind_is_a_leaf_the_fleur_fair_reports() {
        let mode = handler(T::FleurFairDungeonMissionFinish).map(|entry| &entry.mode);

        assert!(matches!(mode, Some(TriggerMode::Leaf)));
    }

    #[test]
    fn the_fleur_fair_music_game_reach_score_kind_is_a_leaf_the_settles_report() {
        let mode = handler(T::FleurFairMusicGameReachScore).map(|entry| &entry.mode);

        assert!(matches!(mode, Some(TriggerMode::Leaf)));
    }

    #[test]
    fn a_crossing_needs_the_target_inside_the_step() {
        assert!(crossed(19, 20, 20));
        assert!(crossed(10, 30, 20));
        assert!(!crossed(20, 21, 20));
        assert!(!crossed(10, 19, 20));
    }
}
