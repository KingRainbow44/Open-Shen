//! Accept cond handlers, keyed by `QuestCondType`.

mod activity;
mod exploration;
mod gcg;
mod items;
pub(crate) mod meet;
mod player;
mod state;
mod vars;

use std::collections::BTreeSet;
use std::sync::{Mutex, PoisonError};

use open_shen_ecs::prelude::*;
use open_shen_resources::{LogicType, QuestCond, QuestCondType, TypeName};
use open_shen_types::{MainQuestId, QuestId};
use tracing::debug;

use crate::config::QuestConfig;
use crate::gate::handler::{ACTIVITY, EXPLORATION, GCG, Handlers, Needs, Provenance};
use crate::{daily, giving, story::coop, story::personal_line, talk};

pub struct CondCx<'w> {
    pub world: &'w World,
    pub player: Entity,
    /// The quest whose accept conds run, which `QUEST_COND_CITY_REPUTATION_REQUEST` reads.
    pub quest: QuestId,
    /// The parent whose quest vars `QUEST_COND_QUEST_VAR_*` read.
    pub main: MainQuestId,
}

/// Runtime only, held while a group script's `AddQuestProgress` key runs its accept checks.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct LuaNotifyParam(pub(crate) u32);

pub struct CondHandler {
    pub kind: QuestCondType,
    pub needs: Needs,
    pub provenance: Provenance,
    pub eval: fn(&CondCx, &QuestCond) -> bool,
}

const fn official(kind: QuestCondType, eval: fn(&CondCx, &QuestCond) -> bool) -> CondHandler {
    CondHandler {
        kind,
        needs: Needs::Core,
        provenance: Provenance::Official,
        eval,
    }
}

/// A cond over feature-activity's records.
///
/// Without that plugin its quests are blocked.
const fn activity(kind: QuestCondType, eval: fn(&CondCx, &QuestCond) -> bool) -> CondHandler {
    CondHandler {
        kind,
        needs: Needs::Plugin(ACTIVITY),
        provenance: Provenance::Official,
        eval,
    }
}

/// A cond over feature-exploration's records.
///
/// Without that plugin its quests are blocked.
const fn exploration(kind: QuestCondType, eval: fn(&CondCx, &QuestCond) -> bool) -> CondHandler {
    CondHandler {
        kind,
        needs: Needs::Plugin(EXPLORATION),
        provenance: Provenance::Official,
        eval,
    }
}

/// A cond over feature-gcg's records.
///
/// Without that plugin its quests are blocked.
const fn gcg(kind: QuestCondType, eval: fn(&CondCx, &QuestCond) -> bool) -> CondHandler {
    CondHandler {
        kind,
        needs: Needs::Plugin(GCG),
        provenance: Provenance::Official,
        eval,
    }
}

const fn recovered(kind: QuestCondType, eval: fn(&CondCx, &QuestCond) -> bool) -> CondHandler {
    CondHandler {
        kind,
        needs: Needs::Core,
        provenance: Provenance::Recovered,
        eval,
    }
}

const fn recovered_exploration(
    kind: QuestCondType,
    eval: fn(&CondCx, &QuestCond) -> bool,
) -> CondHandler {
    CondHandler {
        kind,
        needs: Needs::Plugin(EXPLORATION),
        provenance: Provenance::Recovered,
        eval,
    }
}

/// Sorted by kind, the enum's declaration order, which a test keeps.
pub(crate) static CONDS: &[CondHandler] = &[
    official(QuestCondType::StateEqual, state::state_equal),
    official(QuestCondType::StateNotEqual, state::state_not_equal),
    official(QuestCondType::PackHaveItem, items::pack_have_item),
    official(
        QuestCondType::AvatarElementEqual,
        player::avatar_element_equal,
    ),
    official(
        QuestCondType::AvatarElementNotEqual,
        player::avatar_element_not_equal,
    ),
    official(
        QuestCondType::AvatarCanChangeElement,
        player::avatar_can_change_element,
    ),
    exploration(
        QuestCondType::CityLevelEqualGreater,
        exploration::city_level_equal_greater,
    ),
    official(QuestCondType::ItemNumLessThan, items::item_num_less_than),
    official(QuestCondType::DailyTaskStart, daily::daily_task_start),
    official(QuestCondType::OpenStateEqual, player::open_state_equal),
    official(
        QuestCondType::PlayerLevelEqualGreater,
        player::player_level_equal_greater,
    ),
    official(
        QuestCondType::ItemGivingActived,
        giving::item_giving_actived,
    ),
    official(
        QuestCondType::ItemGivingFinished,
        giving::item_giving_finished,
    ),
    official(QuestCondType::IsDaytime, player::is_daytime),
    official(QuestCondType::QuestVarEqual, vars::quest_var_equal),
    official(QuestCondType::QuestVarGreater, vars::quest_var_greater),
    official(QuestCondType::QuestVarLess, vars::quest_var_less),
    activity(QuestCondType::ActivityCond, activity::activity_cond),
    official(QuestCondType::DailyTaskVarGt, daily::daily_task_var_gt),
    official(QuestCondType::DailyTaskVarEq, daily::daily_task_var_eq),
    official(QuestCondType::DailyTaskVarLt, daily::daily_task_var_lt),
    official(QuestCondType::CompleteTalk, talk::complete_talk_cond),
    official(QuestCondType::QuestGlobalVarEqual, vars::global_var_equal),
    official(
        QuestCondType::QuestGlobalVarGreater,
        vars::global_var_greater,
    ),
    official(QuestCondType::QuestGlobalVarLess, vars::global_var_less),
    official(
        QuestCondType::PersonalLineUnlock,
        personal_line::personal_line_unlock,
    ),
    exploration(
        QuestCondType::CityReputationRequest,
        exploration::city_reputation_request,
    ),
    official(QuestCondType::MainCoopStart, coop::main_coop_start),
    official(
        QuestCondType::MainCoopEnterSavePoint,
        coop::main_coop_enter_save_point,
    ),
    official(QuestCondType::LuaNotify, lua_notify),
    official(QuestCondType::CurClimate, player::cur_climate),
    activity(QuestCondType::ActivityEnd, activity::activity_end),
    official(
        QuestCondType::TimeVarGtEq,
        crate::vars::time::time_var_gt_eq_cond,
    ),
    official(
        QuestCondType::TimeVarPassDay,
        crate::vars::time::time_var_pass_day_cond,
    ),
    official(QuestCondType::PlayerChooseMale, player::player_choose_male),
    official(
        QuestCondType::HistoryGotAnyItem,
        items::history_got_any_item,
    ),
    official(QuestCondType::SceneLevelTagEq, player::scene_level_tag_eq),
    official(
        QuestCondType::PlayerEnterRegion,
        player::player_enter_region,
    ),
    activity(
        QuestCondType::ActivityScheduleOpenAndCond,
        activity::activity_schedule_open_and_cond,
    ),
    exploration(
        QuestCondType::AranaraCollectionStateEq,
        exploration::aranara_collection_state_eq,
    ),
    gcg(QuestCondType::GcgExpOverflow, gcg::gcg_exp_overflow),
    recovered(QuestCondType::PackHaveAnyItem, items::pack_have_any_item),
    recovered(QuestCondType::StateInterval, state::state_interval),
    recovered(QuestCondType::ItemNumEqual, items::item_num_equal),
    recovered(QuestCondType::ItemNumGreater, items::item_num_greater),
    recovered(QuestCondType::ItemNumLess, items::item_num_less),
    recovered(QuestCondType::QuestVarNotEqual, vars::quest_var_not_equal),
    recovered(
        QuestCondType::QuestGlobalVarNotEqual,
        vars::global_var_not_equal,
    ),
    recovered(QuestCondType::QuestStateNotEqual, state::state_not_equal),
    recovered(
        QuestCondType::PresentAtSpecificScene,
        player::present_at_specific_scene,
    ),
    recovered(QuestCondType::InVehicle, player::in_vehicle),
    recovered(
        QuestCondType::InVehicleByFeaturetag,
        player::in_vehicle_by_featuretag,
    ),
    recovered(
        QuestCondType::PackHaveItemWithId,
        items::pack_have_item_with_id,
    ),
    recovered(
        QuestCondType::AbyssWarLevelStateEqual,
        state::abyss_war_level_state_equal,
    ),
    recovered(
        QuestCondType::GroupGadgetStateEquals,
        player::group_gadget_state_equals,
    ),
    recovered(QuestCondType::WorldLevelReach, player::world_level_reach),
    recovered(QuestCondType::PlayerHaveAvatar, player::player_have_avatar),
    recovered(
        QuestCondType::PlayerCurrentAvatar,
        player::player_current_avatar,
    ),
    recovered(
        QuestCondType::PlayerCurrentNotAvatar,
        player::player_current_not_avatar,
    ),
    recovered(
        QuestCondType::PlayerTeamContainsAvatar,
        player::player_team_contains_avatar,
    ),
    recovered(
        QuestCondType::PlayerTeamNotContainsAvatar,
        player::player_team_not_contains_avatar,
    ),
    recovered_exploration(
        QuestCondType::IntelligenceShopItemHasBought,
        exploration::intelligence_shop_item_has_bought,
    ),
    recovered_exploration(
        QuestCondType::CuratoriumIntelligenceFinishScan,
        exploration::curatorium_intelligence_finish_scan,
    ),
    recovered(
        QuestCondType::AvatarFetterEqualGreater,
        player::avatar_fetter_equal_greater,
    ),
    recovered(
        QuestCondType::ReputationSnezTaskActive,
        crate::pages::assignments::is_given,
    ),
];

pub fn cond_handler(kind: QuestCondType) -> Option<&'static CondHandler> {
    Handlers::BUILT.cond(kind)
}

/// 0 while no notify runs, so a `[0]` cond holds outside one too.
fn lua_notify(cx: &CondCx, cond: &QuestCond) -> bool {
    let raised = cx
        .world
        .get::<LuaNotifyParam>(cx.player)
        .map_or(0, |param| param.0);
    cond.params.first() == Some(&i64::from(raised))
}

/// `LogicType` over the conds, each read by `holds`.
pub fn eval_conds(cx: &CondCx, comb: LogicType, conds: &[QuestCond]) -> bool {
    let holds: Vec<bool> = conds.iter().map(|cond| holds(cx, cond)).collect();

    comb.eval(&holds)
}

/// An unknown or unsupported kind holds, unless strict.
pub(crate) fn holds(cx: &CondCx, cond: &QuestCond) -> bool {
    let handlers = Handlers::of(cx.world);
    if let Some(handler) = cond.kind.known().and_then(|kind| handlers.cond(kind)) {
        return (handler.eval)(cx, cond);
    }

    let strict = cx
        .world
        .get_resource::<QuestConfig>()
        .is_some_and(|config| config.strict_unsupported_cond);
    unsupported_once(&cond.kind, strict);

    !strict
}

/// One `debug!` per cond type per process.
fn unsupported_once(kind: &TypeName<QuestCondType>, strict: bool) {
    static SEEN: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());
    let name = match kind {
        TypeName::Known(kind) => kind.excel_name().to_owned(),
        TypeName::Unknown(name) => name.to_string(),
    };

    let mut seen = SEEN.lock().unwrap_or_else(PoisonError::into_inner);
    if !seen.insert(name.clone()) {
        return;
    }

    let reading = if strict {
        "false (strict)"
    } else {
        "true, as official"
    };

    debug!("quest cond {name} has no handler; it reads {reading}");
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{QuestContentType, QuestExecType, TypeName};

    use super::*;
    use crate::content::CONTENTS;
    use crate::exec::EXECS;
    use crate::gate::handler::is_sorted_without_repeats;

    /// Cond rows whose driver is built.
    const M5_CONDS: [QuestCondType; 25] = [
        QuestCondType::CompleteTalk,
        QuestCondType::LuaNotify,
        QuestCondType::StateEqual,
        QuestCondType::StateNotEqual,
        QuestCondType::PackHaveItem,
        QuestCondType::ItemNumLessThan,
        QuestCondType::OpenStateEqual,
        QuestCondType::PlayerLevelEqualGreater,
        QuestCondType::QuestVarEqual,
        QuestCondType::QuestVarGreater,
        QuestCondType::QuestVarLess,
        QuestCondType::QuestGlobalVarEqual,
        QuestCondType::QuestGlobalVarGreater,
        QuestCondType::QuestGlobalVarLess,
        QuestCondType::PlayerChooseMale,
        QuestCondType::HistoryGotAnyItem,
        QuestCondType::SceneLevelTagEq,
        QuestCondType::TimeVarGtEq,
        QuestCondType::TimeVarPassDay,
        QuestCondType::CurClimate,
        QuestCondType::PlayerEnterRegion,
        QuestCondType::AvatarCanChangeElement,
        QuestCondType::AvatarElementEqual,
        QuestCondType::AvatarElementNotEqual,
        QuestCondType::IsDaytime,
    ];

    /// Content rows whose driver is built.
    const M5_CONTENTS: [QuestContentType; 47] = [
        QuestContentType::CompleteTalk,
        QuestContentType::LuaNotify,
        QuestContentType::CompleteAnyTalk,
        QuestContentType::KillMonster,
        QuestContentType::MonsterDie,
        QuestContentType::FinishPlot,
        QuestContentType::ObtainItem,
        QuestContentType::TriggerFire,
        QuestContentType::ClearGroupMonster,
        QuestContentType::NotFinishPlot,
        QuestContentType::EnterMyWorld,
        QuestContentType::NickName,
        QuestContentType::EnterRoom,
        QuestContentType::GameTimeTick,
        QuestContentType::TeamDead,
        QuestContentType::UnlockTransPoint,
        QuestContentType::ItemLessThan,
        QuestContentType::PlayerLevelUp,
        QuestContentType::UnlockArea,
        QuestContentType::QuestVarEqual,
        QuestContentType::QuestVarGreater,
        QuestContentType::QuestVarLess,
        QuestContentType::ObtainVariousItem,
        QuestContentType::AnyManualTransport,
        QuestContentType::UseItem,
        QuestContentType::EnterMyWorldScene,
        QuestContentType::QuestStateEqual,
        QuestContentType::QuestStateNotEqual,
        QuestContentType::SceneLevelTagEq,
        QuestContentType::LeaveScene,
        QuestContentType::LeaveSceneRange,
        QuestContentType::GadgetStateChange,
        QuestContentType::QuestGlobalVarEqual,
        QuestContentType::QuestGlobalVarGreater,
        QuestContentType::QuestGlobalVarLess,
        QuestContentType::AddQuestProgress,
        QuestContentType::DestroyGadget,
        QuestContentType::Skill,
        QuestContentType::WorktopSelect,
        QuestContentType::InteractGadget,
        QuestContentType::TimeVarGtEq,
        QuestContentType::TimeVarPassDay,
        QuestContentType::LeaveSceneRangeAndRoom,
        QuestContentType::ObtainMaterialWithSubtype,
        QuestContentType::OpenChestWithGadgetId,
        QuestContentType::PatternGroupClearMonster,
        QuestContentType::UnlockTransPointWithType,
    ];

    /// Further rows beyond the first lists.
    const TALK_CONDS: [QuestCondType; 2] = [
        QuestCondType::ItemGivingActived,
        QuestCondType::ItemGivingFinished,
    ];

    /// Dungeon content rows.
    const DUNGEON_CONTENTS: [QuestContentType; 6] = [
        QuestContentType::EnterDungeon,
        QuestContentType::FinishDungeon,
        QuestContentType::FailDungeon,
        QuestContentType::DungeonOpenStatue,
        QuestContentType::FinishDailyDungeon,
        QuestContentType::FinishWeeklyDungeon,
    ];

    const TALK_CONTENTS: [QuestContentType; 4] = [
        QuestContentType::FinishItemGiving,
        QuestContentType::BargainSucc,
        QuestContentType::BargainFail,
        QuestContentType::ItemLessThanBargain,
    ];

    /// Post-3.4 rows recovered from the 7.2 data and their 3.4 siblings.
    const RECOVERED_CONTENTS: [QuestContentType; 30] = [
        QuestContentType::GcgGuideProgress,
        QuestContentType::AchievementIsachieved,
        QuestContentType::EventsItemStatus,
        QuestContentType::AchievementStateEqual,
        QuestContentType::ExhibitionAccumulateGtEq,
        QuestContentType::UnlockAnyTransPoint,
        QuestContentType::ItemNumEqual,
        QuestContentType::ItemNumGreater,
        QuestContentType::ItemNumLess,
        QuestContentType::QuestVarNotEqual,
        QuestContentType::QuestGlobalVarNotEqual,
        QuestContentType::ShopSellOut,
        QuestContentType::QuestCheckEqual,
        QuestContentType::PresentAtSpecificScene,
        QuestContentType::MiscRenameComplete,
        QuestContentType::EnterFeatureTagVehicle,
        QuestContentType::LeaveFeatureTagVehicle,
        QuestContentType::LeaveVehicle,
        QuestContentType::AbyssWarLevelStateEqual,
        QuestContentType::AbyssWarLimitReigonStateEqual,
        QuestContentType::ParentQuestStateEqual,
        QuestContentType::FinishAnyFoodCook,
        QuestContentType::TimeVarPassRefreshPolicy,
        QuestContentType::SceneryStateEqual,
        QuestContentType::ActivityEnd,
        QuestContentType::AvatarCaptureAnimal,
        QuestContentType::SpecificWidgetAttached,
        QuestContentType::CallPlayerTrainInRange,
        QuestContentType::PlaceOccupied,
        QuestContentType::PlaceNotOccupied,
    ];

    /// Post-3.4 rows recovered from the client's talk cond evaluator, or from their content sibling.
    const RECOVERED_CONDS: [QuestCondType; 22] = [
        QuestCondType::PackHaveAnyItem,
        QuestCondType::StateInterval,
        QuestCondType::ItemNumEqual,
        QuestCondType::ItemNumGreater,
        QuestCondType::ItemNumLess,
        QuestCondType::QuestVarNotEqual,
        QuestCondType::QuestGlobalVarNotEqual,
        QuestCondType::QuestStateNotEqual,
        QuestCondType::PresentAtSpecificScene,
        QuestCondType::InVehicle,
        QuestCondType::InVehicleByFeaturetag,
        QuestCondType::PackHaveItemWithId,
        QuestCondType::AbyssWarLevelStateEqual,
        QuestCondType::GroupGadgetStateEquals,
        QuestCondType::WorldLevelReach,
        QuestCondType::PlayerHaveAvatar,
        QuestCondType::PlayerCurrentAvatar,
        QuestCondType::PlayerCurrentNotAvatar,
        QuestCondType::PlayerTeamContainsAvatar,
        QuestCondType::PlayerTeamNotContainsAvatar,
        QuestCondType::AvatarFetterEqualGreater,
        QuestCondType::ReputationSnezTaskActive,
    ];

    /// Rows over feature-exploration's records.
    const EXPLORATION_CONDS: [QuestCondType; 3] = [
        QuestCondType::CityLevelEqualGreater,
        QuestCondType::CityReputationRequest,
        QuestCondType::AranaraCollectionStateEq,
    ];

    /// Rows over feature-exploration's intelligence shop.
    const INTELLIGENCE_CONDS: [QuestCondType; 2] = [
        QuestCondType::IntelligenceShopItemHasBought,
        QuestCondType::CuratoriumIntelligenceFinishScan,
    ];

    const EXPLORATION_CONTENTS: [QuestContentType; 1] = [QuestContentType::CityLevelUp];

    /// Rows over feature-gcg's level and settles.
    const GCG_CONDS: [QuestCondType; 1] = [QuestCondType::GcgExpOverflow];

    const GCG_CONTENTS: [QuestContentType; 1] = [QuestContentType::GcgLevelWin];

    const CRAFT_CONTENTS: [QuestContentType; 2] = [
        QuestContentType::UnlockedRecipe,
        QuestContentType::NotUnlockedRecipe,
    ];

    const TOWER_CONTENTS: [QuestContentType; 1] = [QuestContentType::FinishTowerLevel];

    /// Leaf content rows whose driver is built.
    const LEAF_CONTENTS: [QuestContentType; 9] = [
        QuestContentType::SealBattleResult,
        QuestContentType::EnterMyHomeWorld,
        QuestContentType::UseWidget,
        QuestContentType::EnterVehicle,
        QuestContentType::CaptureSucc,
        QuestContentType::CaptureUseCapturetagList,
        QuestContentType::CaptureUseMaterialList,
        QuestContentType::AvatarRenameComplete,
        QuestContentType::FishingSucc,
    ];

    const EXPLORATION_EXECS: [QuestExecType; 1] = [QuestExecType::ModifyAranaraCollectionState];

    /// Rows over feature-activity's records.
    const ACTIVITY_CONDS: [QuestCondType; 3] = [
        QuestCondType::ActivityCond,
        QuestCondType::ActivityEnd,
        QuestCondType::ActivityScheduleOpenAndCond,
    ];

    const ACTIVITY_CONTENTS: [QuestContentType; 6] = [
        QuestContentType::ActivityTriggerFailed,
        QuestContentType::ActivityTriggerUpdate,
        QuestContentType::EnterRogueDungeon,
        QuestContentType::IrodoriFinishFlowerCombination,
        QuestContentType::IrodoriPoetryReachMinProgress,
        QuestContentType::IrodoriPoetryFinishFillPoetry,
    ];

    const ACTIVITY_EXECS: [QuestExecType; 2] = [
        QuestExecType::ActiveActivityCondState,
        QuestExecType::InactiveActivityCondState,
    ];

    const RECOVERED_EXECS: [QuestExecType; 54] = [
        QuestExecType::ShowMapLayerGroup,
        QuestExecType::ClearVehicle,
        QuestExecType::ClearFeatureTagVehicle,
        QuestExecType::EnterVehicle,
        QuestExecType::ExitVehicle,
        QuestExecType::CreateVehicle,
        QuestExecType::LockMirrorAvatarTeam,
        QuestExecType::UnlockMirrorAvatarTeam,
        QuestExecType::UnlockDungeonMirrorAvatarTeam,
        QuestExecType::LockAvatarTeamV2,
        QuestExecType::UnlockAvatarTeamV2,
        QuestExecType::GrantTrialAvatarBatchAndLockTeamV2,
        QuestExecType::GrantTrialAvatarAndLockTeamV2,
        QuestExecType::SetIsGameTimeLockedV2,
        QuestExecType::SetMapLayerUnlockState,
        QuestExecType::SetIsDiveable,
        QuestExecType::BatchSetQuestVar,
        QuestExecType::SetOpenStateV2,
        QuestExecType::BatchSetOpenState,
        QuestExecType::UnlockEventsItem,
        QuestExecType::SetWorkerNotebookDataValue,
        QuestExecType::SetTpsGlassesChatProgress,
        QuestExecType::UnlockTpsAvatar,
        QuestExecType::ActiveDamseletteFreeMoonPhase,
        QuestExecType::ChangeAvatarCostume,
        QuestExecType::ChangePlayerTrainFigureSgv,
        QuestExecType::ClearQuestCheckData,
        QuestExecType::InheritFinishedParentQuestSceneTempResource,
        QuestExecType::DelSceneTempRes,
        QuestExecType::SetAbyssWarLevelState,
        QuestExecType::SetAbyssWarLimitRegionState,
        QuestExecType::ClearAbyssWarData,
        QuestExecType::FinishAbyssWarAccountPerformance,
        QuestExecType::ActivatePersistentDungeonScene,
        QuestExecType::ClearPersistentDungeonScene,
        QuestExecType::AddAbyssWarAccountData,
        QuestExecType::ChangeCurrentAvatar,
        QuestExecType::ActivateScenery,
        QuestExecType::ModifyDungeonExitPoint,
        QuestExecType::SetSceneVar,
        QuestExecType::BeginHolySoil,
        QuestExecType::FinishHolySoil,
        QuestExecType::DeferredDungeonRefreshGroupSuite,
        QuestExecType::DeferredDungeonModifyWeatherArea,
        QuestExecType::EnableHolySoilMapRegion,
        QuestExecType::DisableHolySoilMapRegion,
        QuestExecType::DeferredDungeonNotifyGroupLua,
        QuestExecType::DeferredDungeonAddSceneTag,
        QuestExecType::DeferredDungeonDelSceneTag,
        QuestExecType::LockDungeonMirrorAvatarTeam,
        QuestExecType::ChangeSceneTag,
        QuestExecType::BatchChangeMapArea,
        QuestExecType::UniqueRandomQuestVar,
        QuestExecType::UnlockSceneMp,
    ];

    const TALK_EXECS: [QuestExecType; 4] = [
        QuestExecType::ActiveItemGiving,
        QuestExecType::StartBargain,
        QuestExecType::StopBargain,
        QuestExecType::DeactiveItemGiving,
    ];

    /// The daily task conds.
    const TASK_CONDS: [QuestCondType; 7] = [
        QuestCondType::DailyTaskStart,
        QuestCondType::DailyTaskVarGt,
        QuestCondType::DailyTaskVarEq,
        QuestCondType::DailyTaskVarLt,
        QuestCondType::PersonalLineUnlock,
        QuestCondType::MainCoopStart,
        QuestCondType::MainCoopEnterSavePoint,
    ];

    /// Coop graph step rows.
    const COOP_CONTENTS: [QuestContentType; 2] = [
        QuestContentType::MainCoopEnterSavePoint,
        QuestContentType::MainCoopEnterAnySavePoint,
    ];

    const TASK_EXECS: [QuestExecType; 5] = [
        QuestExecType::NotifyDailyTask,
        QuestExecType::SetDailyTaskVar,
        QuestExecType::IncDailyTaskVar,
        QuestExecType::DecDailyTaskVar,
        QuestExecType::FailMaincoop,
    ];

    /// Exec rows whose effect is built on main.
    const M5_EXECS: [QuestExecType; 62] = [
        QuestExecType::DelPackItem,
        QuestExecType::UnlockPoint,
        QuestExecType::UnlockArea,
        QuestExecType::SetIsFlyable,
        QuestExecType::SetIsWeatherLocked,
        QuestExecType::SetIsGameTimeLocked,
        QuestExecType::SetIsTransferable,
        QuestExecType::RollbackQuest,
        QuestExecType::NotifyGroupLua,
        QuestExecType::SetOpenState,
        QuestExecType::DelPackItemBatch,
        QuestExecType::RefreshGroupSuite,
        QuestExecType::SetGameTime,
        QuestExecType::SetWeatherGadget,
        QuestExecType::AddQuestProgress,
        QuestExecType::RefreshGroupSuiteRandom,
        QuestExecType::DelAllSpecificPackItem,
        QuestExecType::RollbackParentQuest,
        QuestExecType::UpdateParentQuestRewardIndex,
        QuestExecType::SetQuestGlobalVar,
        QuestExecType::IncQuestGlobalVar,
        QuestExecType::DecQuestGlobalVar,
        QuestExecType::SetQuestVar,
        QuestExecType::IncQuestVar,
        QuestExecType::DecQuestVar,
        QuestExecType::RandomQuestVar,
        QuestExecType::AddSceneTag,
        QuestExecType::DelSceneTag,
        QuestExecType::ChangeSceneLevelTag,
        QuestExecType::ModifyWeatherArea,
        QuestExecType::RandomClosedQuestVar,
        QuestExecType::LockPoint,
        QuestExecType::AddCurAvatarEnergy,
        QuestExecType::ChangeAvatarElemet,
        QuestExecType::GrantTrialAvatar,
        QuestExecType::RemoveTrialAvatar,
        QuestExecType::RefreshGroupMonster,
        QuestExecType::InitTimeVar,
        QuestExecType::ClearTimeVar,
        QuestExecType::ModifyClimateArea,
        QuestExecType::RegisterDynamicGroup,
        QuestExecType::UnregisterDynamicGroup,
        QuestExecType::RegisterDynamicGroupOnly,
        QuestExecType::ChangeMapAreaState,
        QuestExecType::RefreshWorldQuestFlowGroupSuite,
        QuestExecType::HideScenePoint,
        QuestExecType::UnhideScenePoint,
        QuestExecType::UnlockAvatarTeam,
        QuestExecType::OptionalRevivalTeam,
        QuestExecType::UnlockForce,
        QuestExecType::LockForce,
        QuestExecType::LockAvatarTeam,
        QuestExecType::ChangeSkillDepot,
        QuestExecType::GrantTrialAvatarAndLockTeam,
        QuestExecType::UnlockPlayerWorldScene,
        QuestExecType::LockPlayerWorldScene,
        QuestExecType::GrantTrialAvatarBatchAndLockTeam,
        QuestExecType::CreatePatternGroup,
        QuestExecType::RemovePatternGroup,
        QuestExecType::ReloadSceneTag,
        QuestExecType::RefreshWorldQuestFlowGroupSuiteBuiltin,
        QuestExecType::OpenBored,
    ];

    fn level_at_least_two(_: &CondCx, cond: &QuestCond) -> bool {
        cond.params.first() == Some(&2)
    }

    static TEST_CONDS: &[CondHandler] = &[CondHandler {
        kind: QuestCondType::PlayerLevelEqualGreater,
        needs: Needs::Core,
        provenance: Provenance::Official,
        eval: level_at_least_two,
    }];

    fn cond(kind: TypeName<QuestCondType>, level: i64) -> QuestCond {
        QuestCond { kind, params: vec![level], ..QuestCond::default() }
    }

    fn eval_with(strict: bool, comb: LogicType, conds: &[QuestCond]) -> bool {
        let mut world = World::new();
        world.insert_resource(Handlers { conds: TEST_CONDS, ..Handlers::BUILT });
        world.insert_resource(QuestConfig { strict_unsupported_cond: strict });
        let cx = CondCx {
            world: &world,
            player: Entity::PLACEHOLDER,
            quest: QuestId(1),
            main: MainQuestId(1),
        };

        eval_conds(&cx, comb, conds)
    }

    #[test]
    fn the_cond_table_is_sorted_by_kind_without_repeats() {
        assert!(is_sorted_without_repeats(CONDS, |handler| handler.kind));
    }

    #[test]
    fn every_3_4_type_used_by_the_data_has_a_table_entry_by_its_stage() {
        let handlers = Handlers::BUILT;

        for kind in M5_CONDS {
            assert!(handlers.cond(kind).is_some(), "{kind:?} has no handler");
        }

        for kind in TALK_CONDS {
            assert!(handlers.cond(kind).is_some(), "{kind:?} has no handler");
        }

        for kind in TASK_CONDS {
            assert!(handlers.cond(kind).is_some(), "{kind:?} has no handler");
        }

        assert_eq!(
            CONDS.len(),
            M5_CONDS.len()
                + TALK_CONDS.len()
                + TASK_CONDS.len()
                + RECOVERED_CONDS.len()
                + EXPLORATION_CONDS.len()
                + INTELLIGENCE_CONDS.len()
                + ACTIVITY_CONDS.len()
                + GCG_CONDS.len()
        );
        for kind in M5_CONTENTS {
            assert!(handlers.content(kind).is_some(), "{kind:?} has no handler");
        }

        for kind in TALK_CONTENTS.into_iter().chain(DUNGEON_CONTENTS) {
            assert!(handlers.content(kind).is_some(), "{kind:?} has no handler");
        }

        for kind in LEAF_CONTENTS {
            assert!(handlers.content(kind).is_some(), "{kind:?} has no handler");
        }

        for kind in COOP_CONTENTS {
            assert!(handlers.content(kind).is_some(), "{kind:?} has no handler");
        }

        assert_eq!(
            CONTENTS.len(),
            M5_CONTENTS.len()
                + TALK_CONTENTS.len()
                + DUNGEON_CONTENTS.len()
                + RECOVERED_CONTENTS.len()
                + EXPLORATION_CONTENTS.len()
                + CRAFT_CONTENTS.len()
                + TOWER_CONTENTS.len()
                + LEAF_CONTENTS.len()
                + GCG_CONTENTS.len()
                + ACTIVITY_CONTENTS.len()
                + COOP_CONTENTS.len()
        );
        for kind in M5_EXECS {
            assert!(handlers.exec(kind).is_some(), "{kind:?} has no handler");
        }

        for kind in TALK_EXECS {
            assert!(handlers.exec(kind).is_some(), "{kind:?} has no handler");
        }

        for kind in TASK_EXECS {
            assert!(handlers.exec(kind).is_some(), "{kind:?} has no handler");
        }

        assert_eq!(
            EXECS.len(),
            M5_EXECS.len()
                + TALK_EXECS.len()
                + TASK_EXECS.len()
                + RECOVERED_EXECS.len()
                + EXPLORATION_EXECS.len()
                + ACTIVITY_EXECS.len()
        );
    }

    #[test]
    fn no_3_4_entry_is_marked_recovered() {
        let handlers = Handlers::BUILT;
        let official = Some(Provenance::Official);

        for kind in M5_CONDS {
            let provenance = handlers.cond(kind).map(|handler| handler.provenance);
            assert_eq!(provenance, official, "{kind:?}");
        }

        let contents = M5_CONTENTS.into_iter().chain(DUNGEON_CONTENTS);
        for kind in contents.chain(LEAF_CONTENTS) {
            let provenance = handlers.content(kind).map(|handler| handler.provenance);
            assert_eq!(provenance, official, "{kind:?}");
        }

        for kind in M5_EXECS {
            let provenance = handlers.exec(kind).map(|handler| handler.provenance);
            assert_eq!(provenance, official, "{kind:?}");
        }
    }

    #[test]
    fn craft_entries_are_official_and_need_its_plugin() {
        let handlers = Handlers::BUILT;
        let wanted = Some((Needs::Plugin("feature-craft"), Provenance::Official));

        for kind in CRAFT_CONTENTS {
            let entry = handlers
                .content(kind)
                .map(|handler| (handler.needs, handler.provenance));
            assert_eq!(entry, wanted, "{kind:?}");
        }
    }

    #[test]
    fn the_tower_content_is_official_and_needs_its_plugin() {
        let wanted = Some((Needs::Plugin("feature-tower"), Provenance::Official));

        for kind in TOWER_CONTENTS {
            let entry = Handlers::BUILT
                .content(kind)
                .map(|handler| (handler.needs, handler.provenance));
            assert_eq!(entry, wanted, "{kind:?}");
        }
    }

    #[test]
    fn the_intelligence_conds_are_recovered_and_need_feature_exploration() {
        let wanted = Some((Needs::Plugin("feature-exploration"), Provenance::Recovered));

        for kind in INTELLIGENCE_CONDS {
            let entry = Handlers::BUILT
                .cond(kind)
                .map(|handler| (handler.needs, handler.provenance));
            assert_eq!(entry, wanted, "{kind:?}");
        }
    }

    #[test]
    fn exploration_entries_are_official_and_need_its_plugin() {
        let handlers = Handlers::BUILT;
        let wanted = Some((Needs::Plugin("feature-exploration"), Provenance::Official));

        for kind in EXPLORATION_CONDS {
            let entry = handlers
                .cond(kind)
                .map(|handler| (handler.needs, handler.provenance));
            assert_eq!(entry, wanted, "{kind:?}");
        }

        for kind in EXPLORATION_CONTENTS {
            let entry = handlers
                .content(kind)
                .map(|handler| (handler.needs, handler.provenance));
            assert_eq!(entry, wanted, "{kind:?}");
        }

        for kind in EXPLORATION_EXECS {
            let entry = handlers
                .exec(kind)
                .map(|handler| (handler.needs, handler.provenance));
            assert_eq!(entry, wanted, "{kind:?}");
        }
    }

    #[test]
    fn gcg_entries_are_official_and_need_its_plugin() {
        let handlers = Handlers::BUILT;
        let wanted = Some((Needs::Plugin("feature-gcg"), Provenance::Official));

        for kind in GCG_CONDS {
            let entry = handlers
                .cond(kind)
                .map(|handler| (handler.needs, handler.provenance));
            assert_eq!(entry, wanted, "{kind:?}");
        }

        for kind in GCG_CONTENTS {
            let entry = handlers
                .content(kind)
                .map(|handler| (handler.needs, handler.provenance));
            assert_eq!(entry, wanted, "{kind:?}");
        }
    }

    #[test]
    fn activity_entries_are_official_and_need_its_plugin() {
        let handlers = Handlers::BUILT;
        let wanted = Some((Needs::Plugin("feature-activity"), Provenance::Official));

        for kind in ACTIVITY_CONDS {
            let entry = handlers
                .cond(kind)
                .map(|handler| (handler.needs, handler.provenance));
            assert_eq!(entry, wanted, "{kind:?}");
        }

        for kind in ACTIVITY_CONTENTS {
            let entry = handlers
                .content(kind)
                .map(|handler| (handler.needs, handler.provenance));
            assert_eq!(entry, wanted, "{kind:?}");
        }

        for kind in ACTIVITY_EXECS {
            let entry = handlers
                .exec(kind)
                .map(|handler| (handler.needs, handler.provenance));
            assert_eq!(entry, wanted, "{kind:?}");
        }
    }

    #[test]
    fn every_recovered_entry_is_marked_recovered() {
        let handlers = Handlers::BUILT;
        let recovered = Some(Provenance::Recovered);

        for kind in RECOVERED_CONDS {
            let provenance = handlers.cond(kind).map(|handler| handler.provenance);
            assert_eq!(provenance, recovered, "{kind:?}");
        }

        for kind in RECOVERED_CONTENTS {
            let provenance = handlers.content(kind).map(|handler| handler.provenance);
            assert_eq!(provenance, recovered, "{kind:?}");
        }

        for kind in RECOVERED_EXECS {
            let provenance = handlers.exec(kind).map(|handler| handler.provenance);
            assert_eq!(provenance, recovered, "{kind:?}");
        }
    }

    #[test]
    fn lua_notify_cond_matches_the_raised_key() {
        let mut world = World::new();
        let player = world.spawn_empty().id();
        let waiting = |params: &[i64]| QuestCond {
            kind: TypeName::Known(QuestCondType::LuaNotify),
            params: params.to_vec(),
            ..QuestCond::default()
        };

        let holds = |world: &World, params: &[i64]| {
            let cx = CondCx {
                world,
                player,
                quest: QuestId(1),
                main: MainQuestId(1),
            };
            lua_notify(&cx, &waiting(params))
        };

        assert!(!holds(&world, &[42]));
        assert!(holds(&world, &[0]));

        world.entity_mut(player).insert(LuaNotifyParam(42));
        assert!(holds(&world, &[42]));
        assert!(!holds(&world, &[41]));
        assert!(!holds(&world, &[0]));
        assert!(!holds(&world, &[]));
    }

    #[test]
    fn an_unknown_or_unsupported_cond_holds_by_default() {
        let level = TypeName::Known(QuestCondType::PlayerLevelEqualGreater);
        let unsupported = TypeName::Known(QuestCondType::StateEqual);
        let unknown = TypeName::Unknown("QUEST_COND_FROM_A_LATER_CLIENT".into());
        let either = [cond(unsupported.clone(), 2), cond(level.clone(), 1)];

        assert!(eval_with(false, LogicType::And, &[cond(level.clone(), 2)]));
        assert!(!eval_with(false, LogicType::And, &[cond(level.clone(), 1)]));
        assert!(eval_with(false, LogicType::Or, &either));
        assert!(!eval_with(false, LogicType::And, &either));
        let both = [cond(unsupported, 2), cond(level, 2)];
        assert!(eval_with(false, LogicType::And, &both));
        assert!(eval_with(false, LogicType::And, &[cond(unknown, 2)]));
        assert!(eval_with(false, LogicType::And, &[]));
    }

    #[test]
    fn strict_unsupported_cond_reads_an_unknown_or_unsupported_cond_false() {
        let level = TypeName::Known(QuestCondType::PlayerLevelEqualGreater);
        let unsupported = TypeName::Known(QuestCondType::StateEqual);
        let unknown = TypeName::Unknown("QUEST_COND_FROM_A_LATER_CLIENT".into());
        let either = [cond(unsupported, 2), cond(level.clone(), 2)];

        assert!(eval_with(true, LogicType::And, &[cond(level, 2)]));
        assert!(eval_with(true, LogicType::Or, &either));
        assert!(!eval_with(true, LogicType::And, &either));
        assert!(!eval_with(true, LogicType::Or, &[cond(unknown, 2)]));
        assert!(eval_with(true, LogicType::And, &[]));
    }
}
