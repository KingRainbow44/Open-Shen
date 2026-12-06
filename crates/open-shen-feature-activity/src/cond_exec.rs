//! Cond meet and expire execs: official `BaseActivity::execAction` and `refreshAction`.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::DailyRules;
use open_shen_player_core::intent::{MailContent, MailImportance, OutgoingMail, SendMail};
use open_shen_player_core::item;
use open_shen_player_core::scene_progress::{
    PointVisibility, lock_point, lock_scene, set_points_hidden, unlock_point, unlock_scene,
};
use open_shen_player_quest::intent::{
    AreaState, GroupUnload, RefreshGroupSuite, SetSceneTag, SetWeatherArea, TagOp,
};
use open_shen_player_quest::{AcceptSource, api, giving};
use open_shen_proto::game::{ActionReasonType, ActivityBannerNotify};
use open_shen_resources::{
    ActivityCondDefaultState, ActivityCondExec, ActivityCondRow, LogicType, NewActivityActionType,
    TypeName,
};
use open_shen_types::{GroupId, ItemLimitType, MainQuestId, PointId, QuestId, SceneId, Uid};
use tracing::{debug, warn};

use crate::MAIN_WORLD_SCENE;
use crate::aster::{self, AsterExec};
use crate::bartender::{self, BartenderExec};
use crate::coin_collect;
use crate::cond::{Notify, update_record_conds};
use crate::electrohercules;
use crate::fleur_fair::{self, FleurFairExec};
use crate::fungus_fighter;
use crate::gacha_activity;
use crate::gear;
use crate::graven_innocence::{self, GravenExec};
use crate::group_bundle::{self, UnregisterActivityBundles, UnregisterGroupBundle};
use crate::ids::{ActivityCondId, ActivityId};
use crate::index::ActivityIndex;
use crate::info::send_info;
use crate::instable_spray;
use crate::irodori;
use crate::kind::kind_of;
use crate::lifecycle::BannersAtBurst;
use crate::mist_trial;
use crate::mp_play::{self, MpPlayChange, ScenePlayChange, ToggleMpPlay};
use crate::music_game;
use crate::photo::{self, PhotoChange};
use crate::record::{Activities, BannerState, CondActive, CondState};
use crate::region_search;
use crate::rogue_diary;
use crate::roguelike;
use crate::sale::{self, SaleChange};
use crate::score;
use crate::send_to;
use crate::spice;
use crate::sumo;
use crate::transfer_point::{self, Interaction};
use crate::vintage;
use crate::vintage_booth;
use crate::vintage_hunting;
use crate::vintage_store::{self, VintageExec};

/// One parsed `NewActivityExec` the base runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum CondAction {
    AcceptQuests(Vec<QuestId>),
    CancelQuests(Vec<MainQuestId>),
    LoadGroups(Vec<GroupId>),
    UnloadGroups(Vec<GroupId>, GroupUnload),
    Point {
        scene: SceneId,
        point: PointId,
        lock: PointLock,
    },
    SceneTag {
        scene: SceneId,
        tag: u32,
        op: TagOp,
    },
    WeatherArea {
        area: u32,
        state: AreaState,
    },
    RegisterBundles(Vec<u32>),
    Sale(u32, SaleChange),
    /// A `MailExcelConfigData` id.
    SendMail(u32),
    /// A `NewActivityScoreLimitExcelConfigData` id.
    SetScoreLimit(u32),
    /// Run by the activity's kind, official's per-kind `execAction` override.
    Kind(NewActivityActionType),
    OpenVintageBooth,
    /// A `FungusCultivateExcelConfigData` id.
    OpenFungusCultivate(u32),
    /// `ActivityGearLevelExcelConfigData` ids.
    OpenGearStages(Vec<u32>),
    /// `ActivityVintageHuntingExcelConfigData` ids.
    OpenVintageHuntingStages(Vec<u32>),
    /// `ActivityGachaStageExcelConfigData` ids.
    OpenGachaStages(Vec<u32>),
    /// `IrodoriMasterLevelExcelConfigData` ids.
    OpenIrodoriMasterStages(Vec<u32>),
    /// `ActivitySpiceStageDataExcelConfigData` ids.
    OpenSpiceStages(Vec<u32>),
    /// A `CoinCollectExcelConfigData` id.
    OpenCoinCollectLevel(u32),
    /// An `ElectroherculesBattleStageExcelConfigData` id.
    OpenElectroherculesStage(u32),
    /// A `RogueStageExcelConfigData` id.
    OpenRoguelikeStage(u32),
    /// A `RogueDiaryStageExcelConfigData` id.
    OpenRogueDiaryStage(u32),
    /// `ActivityMistTrialLevelDataExcelConfigData` ids.
    OpenMistTrialLevels(Vec<u32>),
    /// An `ActivitySumoStageExcelConfigData` id.
    OpenSumoStage(u32),
    /// An `InstableSprayStageExcelConfigData` id.
    OpenInstableSprayStage(u32),
    /// `ActivityPhotographPosExcelConfigData` ids.
    PhotoPositions(Vec<u32>, PhotoChange),
    /// A `MusicInfoConfigData` id.
    UnlockMusic(u32),
    /// Official `commonCloseContent`, and `closeFleurFairContent` without its terrain reload.
    CloseContent,
    Aster(AsterExec),
    Bartender(BartenderExec),
    FleurFair(FleurFairExec),
    Graven(GravenExec),
    Vintage(VintageExec),
    /// A `RegionSearchExcelConfigData` id.
    OpenRegionSearch(u32),
    CloseRegionSearch(u32),
    /// An `MpPlayMatchExcelConfigData` id.
    MpPlay(u32, MpPlayChange),
    /// A scene play id, an `MpPlayMatchExcelConfigData` id as well.
    ScenePlay(u32, ScenePlayChange),
    /// The main world without a scene param.
    RefreshSuite {
        scene: SceneId,
        group: GroupId,
        suite: u32,
    },
    PointsHidden {
        scene: SceneId,
        points: Vec<PointId>,
        visibility: PointVisibility,
    },
    WorldScene {
        scene: SceneId,
        lock: PointLock,
    },
    /// `WhenOutOfRange` is `UNREGISTER_GROUP_BUNDLE`, `Now` is `UNLOAD_GROUP_BUNDLE`.
    UnregisterBundles(Vec<u32>, GroupUnload),
    /// The record's activity and schedule; `Now` for a non-zero param.
    UnregisterActivityBundles(GroupUnload),
    /// `GivingExcelConfigData` ids.
    ActivateGivings(Vec<u32>),
    DeactivateGivings(Vec<u32>),
    /// Official `setCondDefaultState` on a cond of this activity.
    CondDefault {
        cond: ActivityCondId,
        state: CondActive,
    },
    /// `OPERATE_SCENE_TAG_VEC`'s tags in param order; each tag's row names its scene.
    SceneTags(Vec<(TagOp, u32)>),
    NotifyBanner,
    /// The main world without a scene param.
    TransferPoint {
        scene: SceneId,
        point: PointId,
        interaction: Interaction,
    },
    /// `FORBID_GROUP` and `ACTIVE_GROUP`: official only logs them.
    Nothing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PointLock {
    Unlock,
    Lock,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ExecError {
    Unsupported,
    BadParams,
}

/// `Refresh` is official `onRefresh`: only the dynamic group execs run again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Pass {
    Change,
    Refresh,
}

pub(crate) fn parse(exec: &ActivityCondExec) -> Result<CondAction, ExecError> {
    use NewActivityActionType as Action;

    let Some(action) = exec.exec_type.known() else {
        return Err(ExecError::Unsupported);
    };
    let params = &exec.param;
    let parsed = match action {
        Action::AcceptQuest => {
            CondAction::AcceptQuests(ids(params)?.into_iter().map(QuestId).collect())
        }
        Action::CancelQuest => {
            CondAction::CancelQuests(ids(params)?.into_iter().map(MainQuestId).collect())
        }
        Action::LoadDynamicGroup => CondAction::LoadGroups(groups(params)?),
        Action::UnloadDynamicGroup => CondAction::UnloadGroups(groups(params)?, GroupUnload::Now),
        Action::DelayUnloadDynamicGroup => {
            CondAction::UnloadGroups(groups(params)?, GroupUnload::WhenOutOfRange)
        }
        Action::UnlockPoint => point(params, PointLock::Unlock)?,
        Action::LockPoint => point(params, PointLock::Lock)?,
        Action::AddSceneTag => scene_tag(params, TagOp::Add)?,
        Action::DelSceneTag => scene_tag(params, TagOp::Del)?,
        Action::OpenWeatherArea => weather_area(params, AreaState::Open)?,
        Action::CloseWeatherArea => weather_area(params, AreaState::Closed)?,
        Action::RegisterGroupBundle => CondAction::RegisterBundles(listed(params)?),
        Action::ActivateSale => CondAction::Sale(nth(params, 0)?, SaleChange::Activate),
        Action::DeactivateSale => CondAction::Sale(nth(params, 0)?, SaleChange::Deactivate),
        Action::SendMail => CondAction::SendMail(nth(params, 0)?),
        Action::SetScoreLimit => CondAction::SetScoreLimit(nth(params, 0)?),
        Action::ForbidGroup | Action::ActiveGroup => CondAction::Nothing,
        Action::UnlockFleurFairDungeon => CondAction::FleurFair(FleurFairExec::UnlockDungeon),
        Action::FleurFairOpenDungeonSection => {
            CondAction::FleurFair(FleurFairExec::OpenSection(nth(params, 0)?))
        }
        Action::FleurFairOpenMinigame => {
            CondAction::FleurFair(FleurFairExec::OpenMinigame(nth(params, 0)?))
        }
        Action::OpenGravenInnocenceCampStage => {
            CondAction::Graven(GravenExec::CampStage(nth(params, 0)?))
        }
        Action::OpenGravenInnocencePhotoStage => {
            CondAction::Graven(GravenExec::PhotoStage(nth(params, 0)?))
        }
        Action::OpenGravenInnocenceRaceLevel => {
            CondAction::Graven(GravenExec::RaceLevel(nth(params, 0)?))
        }
        Action::OpenGravenInnocenceCarveStage => {
            CondAction::Graven(GravenExec::CarveStage(nth(params, 0)?))
        }
        Action::OpenCrystalLinkLevel => {
            return Err(ExecError::Unsupported);
        }
        Action::OpenWinterCampExplore
        | Action::OpenWinterCampBattle
        | Action::OpenWinterCampRace
        | Action::CloseWinterCampContent
        | Action::CloseFindHilichurlStage
        | Action::CloseChessContent
        | Action::CloseBartenderContent
        | Action::OpenIrodoriChessStage
        | Action::CloseRoguelikeDungeonContent
        | Action::CloseRogueDiaryContent
        | Action::CloseLanternRiteContent => CondAction::Kind(action),
        Action::OpenVintageOpenBooth => CondAction::OpenVintageBooth,
        Action::OpenFungusFighterFungusCaltivate => {
            CondAction::OpenFungusCultivate(nth(params, 0)?)
        }
        Action::OpenGearStage => CondAction::OpenGearStages(readable(params)?),
        Action::OpenVintageHuntingStage => CondAction::OpenVintageHuntingStages(readable(params)?),
        Action::OpenGachaStage => CondAction::OpenGachaStages(listed(params)?),
        Action::OpenIrodoriMasterStage => CondAction::OpenIrodoriMasterStages(listed(params)?),
        Action::OpenSpiceStage => CondAction::OpenSpiceStages(readable(params)?),
        Action::CloseVintageContent => CondAction::Vintage(VintageExec::CloseContent),
        Action::VintageOpenMarketContent => CondAction::Vintage(VintageExec::OpenMarketContent),
        Action::VintageCloseMarketContent => CondAction::Vintage(VintageExec::CloseMarketContent),
        Action::VintageFinishMarketContent => CondAction::Vintage(VintageExec::FinishMarketContent),
        Action::VintageOpenMarketShop => {
            CondAction::Vintage(VintageExec::OpenStore(nth(params, 0)?))
        }
        Action::VintageOpenMarketShopContent => CondAction::Vintage(VintageExec::OpenStoreContent),
        Action::VintageInterruptMarketShopContent => {
            CondAction::Vintage(VintageExec::InterruptStoreContent(nth(params, 0)?))
        }
        Action::VintageFinishMarketShopContent => {
            CondAction::Vintage(VintageExec::FinishStoreContent)
        }
        Action::VintageShopUnlockStrategyModule => {
            CondAction::Vintage(VintageExec::UnlockStrategyModule)
        }
        Action::VintageShopUnlockHelpModule => CondAction::Vintage(VintageExec::UnlockHelpModule),
        Action::VintageShopRefreshHelpCd => CondAction::Vintage(VintageExec::RefreshHelpCd),
        Action::OpenCoinCollectLevel => CondAction::OpenCoinCollectLevel(nth(params, 0)?),
        Action::ElectroherculesBattleOpenLevel => {
            CondAction::OpenElectroherculesStage(nth(params, 0)?)
        }
        Action::OpenRoguelikeDungeonStage => CondAction::OpenRoguelikeStage(nth(params, 0)?),
        Action::OpenRogueDiaryStage => CondAction::OpenRogueDiaryStage(nth(params, 0)?),
        Action::OpenMistTrialDungeonChallenge => CondAction::OpenMistTrialLevels(readable(params)?),
        Action::OpenSumoStage => CondAction::OpenSumoStage(nth(params, 0)?),
        Action::OpenInstableSprayStage => CondAction::OpenInstableSprayStage(nth(params, 0)?),
        Action::OpenPhotoPosId => CondAction::PhotoPositions(listed(params)?, PhotoChange::Open),
        Action::ClosePhotoPosId => CondAction::PhotoPositions(listed(params)?, PhotoChange::Close),
        Action::UnlockMusicByMusicGameActivity => CondAction::UnlockMusic(nth(params, 0)?),
        Action::CommonCloseContent
        | Action::CloseFleurFairContent
        | Action::CloseGravenInnocenceContent => CondAction::CloseContent,
        Action::OpenAsterPhase => CondAction::Aster(AsterExec::OpenPhase(nth(params, 0)?)),
        Action::CloseAsterContent => CondAction::Aster(AsterExec::CloseContent),
        Action::UnlockBartenderMaterial => {
            CondAction::Bartender(BartenderExec::Materials(listed(params)?))
        }
        Action::UnlockBartenderStoryModule => {
            CondAction::Bartender(BartenderExec::Tasks(listed(params)?))
        }
        Action::UnlockBartenderLevel => {
            CondAction::Bartender(BartenderExec::Levels(listed(params)?))
        }
        Action::UnlockBartenderDevelopModule => CondAction::Bartender(BartenderExec::DevelopModule),
        Action::OpenRegionSearch => CondAction::OpenRegionSearch(nth(params, 0)?),
        Action::CloseRegionSearch => CondAction::CloseRegionSearch(nth(params, 0)?),
        Action::OpenMpPlay => CondAction::MpPlay(nth(params, 0)?, MpPlayChange::Open),
        Action::CloseMpPlay => CondAction::MpPlay(nth(params, 0)?, MpPlayChange::Close),
        Action::ActivateSceneMpPlay => {
            CondAction::ScenePlay(nth(params, 0)?, ScenePlayChange::Activate)
        }
        Action::OpenSceneMpPlay => CondAction::ScenePlay(nth(params, 0)?, ScenePlayChange::Open),
        Action::CloseSceneMpPlay => CondAction::ScenePlay(nth(params, 0)?, ScenePlayChange::Close),
        Action::RefreshGroupSuite => refresh_suite(params)?,
        Action::HideScenePoint => points_hidden(params, PointVisibility::Hidden)?,
        Action::ShowScenePoint => points_hidden(params, PointVisibility::Shown)?,
        Action::LockPlayerWorldScene => world_scene(params, PointLock::Lock)?,
        Action::UnlockPlayerWorldScene => world_scene(params, PointLock::Unlock)?,
        Action::UnregisterGroupBundle => {
            CondAction::UnregisterBundles(listed(params)?, GroupUnload::WhenOutOfRange)
        }
        Action::UnloadGroupBundle => {
            CondAction::UnregisterBundles(listed(params)?, GroupUnload::Now)
        }
        Action::ActiveItemGiving => CondAction::ActivateGivings(listed(params)?),
        Action::DeactiveItemGiving => CondAction::DeactivateGivings(listed(params)?),
        Action::ModifyActivityCondDefault => cond_default(params)?,
        Action::OperateSceneTagVec => CondAction::SceneTags(tag_ops(params)?),
        Action::ActivityBannerNotify => CondAction::NotifyBanner,
        Action::DisableTransferPointInteraction => transfer_point(params, Interaction::Disabled)?,
        Action::EnableTransferPointInteraction => transfer_point(params, Interaction::Enabled)?,
        Action::UnregisterAllGroupBundle => {
            let unload = match nth(params, 0)? {
                0 => GroupUnload::WhenOutOfRange,
                _ => GroupUnload::Now,
            };
            CondAction::UnregisterActivityBundles(unload)
        }
    };

    Ok(parsed)
}

/// The readable execs of `activity`'s met conds, for a kind catching up on execs it once skipped.
pub(crate) fn met_actions(world: &World, player: Entity, activity: ActivityId) -> Vec<CondAction> {
    let Some(record) = world
        .get::<Activities>(player)
        .and_then(|all| all.get(activity))
    else {
        return Vec::new();
    };
    let conds = &world.resource::<GameData>().0.activity().conds;
    let rows = record.conds_in(CondState::Met).into_iter();
    let rows = rows.filter_map(|cond| conds.get(cond));

    let execs = rows.flat_map(|row| &row.meet_exec);
    execs.filter_map(|exec| parse(exec).ok()).collect()
}

impl CondAction {
    /// Official `refreshAction`'s types.
    fn replays(&self) -> bool {
        matches!(self, Self::LoadGroups(_) | Self::UnloadGroups(..))
    }
}

fn ids(params: &[String]) -> Result<Vec<u32>, ExecError> {
    let parse = |param: &String| param.trim().parse().map_err(|_| ExecError::BadParams);
    params.iter().map(parse).collect()
}

/// `ids`, refusing an empty list as official does.
fn listed(params: &[String]) -> Result<Vec<u32>, ExecError> {
    let ids = ids(params)?;
    if ids.is_empty() {
        return Err(ExecError::BadParams);
    }

    Ok(ids)
}

/// Official's `strToNum` loops skip a param that does not read; no param at all is refused.
fn readable(params: &[String]) -> Result<Vec<u32>, ExecError> {
    if params.is_empty() {
        return Err(ExecError::BadParams);
    }

    Ok(params
        .iter()
        .filter_map(|param| param.trim().parse().ok())
        .collect())
}

fn groups(params: &[String]) -> Result<Vec<GroupId>, ExecError> {
    Ok(listed(params)?.into_iter().map(GroupId).collect())
}

fn nth(params: &[String], slot: usize) -> Result<u32, ExecError> {
    let param = params.get(slot).ok_or(ExecError::BadParams)?;
    param.trim().parse().map_err(|_| ExecError::BadParams)
}

/// `params[0]` the point, `params[1]` its scene, the main world without one.
fn point(params: &[String], lock: PointLock) -> Result<CondAction, ExecError> {
    let point = PointId(nth(params, 0)?);
    let scene = match params.len() {
        0 | 1 => MAIN_WORLD_SCENE,
        _ => SceneId(nth(params, 1)?),
    };

    Ok(CondAction::Point { scene, point, lock })
}

fn scene_tag(params: &[String], op: TagOp) -> Result<CondAction, ExecError> {
    let scene = SceneId(nth(params, 0)?);
    let tag = nth(params, 1)?;
    Ok(CondAction::SceneTag { scene, tag, op })
}

fn weather_area(params: &[String], state: AreaState) -> Result<CondAction, ExecError> {
    let area = nth(params, 0)?;
    Ok(CondAction::WeatherArea { area, state })
}

/// `[group, suite]` or `[group, suite, scene]`; official refuses fewer than two.
fn refresh_suite(params: &[String]) -> Result<CondAction, ExecError> {
    let group = GroupId(nth(params, 0)?);
    let suite = nth(params, 1)?;
    let scene = match params.len() {
        2 => MAIN_WORLD_SCENE,
        _ => SceneId(nth(params, 2)?),
    };

    Ok(CondAction::RefreshSuite {
        scene,
        group,
        suite,
    })
}

/// `[scene, point, ...]`, at least one point.
fn points_hidden(params: &[String], visibility: PointVisibility) -> Result<CondAction, ExecError> {
    let ids = ids(params)?;
    let [scene, points @ ..] = ids.as_slice() else {
        return Err(ExecError::BadParams);
    };
    if points.is_empty() {
        return Err(ExecError::BadParams);
    }

    Ok(CondAction::PointsHidden {
        scene: SceneId(*scene),
        points: points.iter().copied().map(PointId).collect(),
        visibility,
    })
}

/// `[point]` or `[point, scene]`.
fn transfer_point(params: &[String], interaction: Interaction) -> Result<CondAction, ExecError> {
    let point = PointId(nth(params, 0)?);
    let scene = match params.len() {
        0 | 1 => MAIN_WORLD_SCENE,
        _ => SceneId(nth(params, 1)?),
    };

    Ok(CondAction::TransferPoint {
        scene,
        point,
        interaction,
    })
}

fn world_scene(params: &[String], lock: PointLock) -> Result<CondAction, ExecError> {
    let scene = SceneId(nth(params, 0)?);
    Ok(CondAction::WorldScene { scene, lock })
}

/// `[cond, state]`, the state an `enumStrToVal` alias: `是` true, `否` false.
fn cond_default(params: &[String]) -> Result<CondAction, ExecError> {
    let cond = ActivityCondId(nth(params, 0)?);
    let state = match params.get(1).map(|param| param.trim()) {
        Some("是") => CondActive::Active,
        Some("否") => CondActive::Inactive,
        _ => return Err(ExecError::BadParams),
    };

    Ok(CondAction::CondDefault { cond, state })
}

/// Each param `op:tag[:tag...]`, op 1 adding and 2 deleting; official skips any other op.
fn tag_ops(params: &[String]) -> Result<Vec<(TagOp, u32)>, ExecError> {
    let mut ops = Vec::new();
    for param in params {
        let numbers: Vec<u32> = param
            .split(':')
            .map(|part| part.trim().parse().map_err(|_| ExecError::BadParams))
            .collect::<Result<_, _>>()?;
        let [op, tags @ ..] = numbers.as_slice() else {
            return Err(ExecError::BadParams);
        };
        if tags.is_empty() {
            return Err(ExecError::BadParams);
        }

        let op = match op {
            1 => TagOp::Add,
            2 => TagOp::Del,
            _ => continue,
        };
        ops.extend(tags.iter().map(|&tag| (op, tag)));
    }

    Ok(ops)
}

/// Official `execOperateSceneTagVec`: per scene, adds then deletes; one rowless tag refuses all.
pub(crate) fn scene_tag_changes(
    ops: &[(TagOp, u32)],
    scene_of: impl Fn(u32) -> Option<SceneId>,
) -> Option<Vec<(SceneId, u32, TagOp)>> {
    let mut by_scene: BTreeMap<SceneId, (Vec<u32>, Vec<u32>)> = BTreeMap::new();
    for &(op, tag) in ops {
        let (adds, dels) = by_scene.entry(scene_of(tag)?).or_default();
        match op {
            TagOp::Add => adds.push(tag),
            TagOp::Del => dels.push(tag),
        }
    }

    let mut changes = Vec::new();
    for (scene, (adds, dels)) in by_scene {
        changes.extend(adds.into_iter().map(|tag| (scene, tag, TagOp::Add)));
        changes.extend(dels.into_iter().map(|tag| (scene, tag, TagOp::Del)));
    }

    Some(changes)
}

/// The actions a cond now in `state` runs: met its meet list, expired its expire list.
pub(crate) fn planned(row: &ActivityCondRow, state: CondState, pass: Pass) -> Vec<CondAction> {
    let execs = match state {
        CondState::Met => &row.meet_exec,
        CondState::Expired => &row.expire_exec,
        CondState::Unmet => return Vec::new(),
    };

    let mut actions = Vec::new();
    for exec in execs {
        match parse(exec) {
            Ok(action) if pass == Pass::Change || action.replays() => actions.push(action),
            Ok(_) => {}
            // Logged already when the state changed.
            Err(_) if pass == Pass::Refresh => {}
            Err(ExecError::Unsupported) => unsupported(exec),
            Err(ExecError::BadParams) => {
                warn!(
                    "activity cond {}: unreadable params in {exec:?}",
                    row.cond_id
                );
            }
        }
    }

    actions
}

/// Official `updateCond`'s execs for each change, in row order.
pub(crate) fn run_changed(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    changes: &[(ActivityCondId, CondState)],
) {
    for &(cond, state) in changes {
        run_planned(world, player, activity, cond, state, Pass::Change);
    }
}

/// Official `onRefresh`: the dynamic group execs of every met cond, then every expired one.
pub(crate) fn replay(world: &mut World, player: Entity, activity: ActivityId) {
    let Some(record) = world
        .get::<Activities>(player)
        .and_then(|all| all.get(activity))
    else {
        return;
    };
    let met = record.conds_in(CondState::Met);
    let expired = record.conds_in(CondState::Expired);

    for (conds, state) in [(met, CondState::Met), (expired, CondState::Expired)] {
        for cond in conds {
            let cond = ActivityCondId(cond);
            run_planned(world, player, activity, cond, state, Pass::Refresh);
        }
    }
}

/// Whether a meet exec of any of the activity's conds is one `keep` picks.
pub(crate) fn any_meet(world: &World, activity: ActivityId, keep: fn(&CondAction) -> bool) -> bool {
    let conds = &world.resource::<GameData>().0.activity().conds;
    let index = world.resource::<ActivityIndex>();
    let rows = index
        .activity_conds(activity)
        .iter()
        .filter_map(|cond| conds.get(cond.0));
    let mut actions = rows
        .flat_map(|row| &row.meet_exec)
        .filter_map(|exec| parse(exec).ok());

    actions.any(|action| keep(&action))
}

fn run_planned(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    cond: ActivityCondId,
    state: CondState,
    pass: Pass,
) {
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.activity().conds.get(cond.0) else {
        return;
    };

    for action in planned(row, state, pass) {
        run(world, player, activity, action);
    }
}

fn run(world: &mut World, player: Entity, activity: ActivityId, action: CondAction) {
    let Some(&PlayerUid(uid)) = world.get::<PlayerUid>(player) else {
        return;
    };

    match action {
        CondAction::AcceptQuests(quests) => accept_quests(world, player, activity, quests),
        CondAction::CancelQuests(mains) => cancel_quests(world, player, activity, mains),
        CondAction::LoadGroups(groups) => {
            for group in groups {
                vintage::register(world, player, group);
            }
        }
        CondAction::UnloadGroups(groups, unload) => {
            vintage::unregister(world, player, groups, unload);
        }
        CondAction::Point { scene, point, lock } => set_point(world, player, scene, point, lock),
        CondAction::SceneTag { scene, tag, op } => {
            let tag = SetSceneTag {
                uid,
                scene_id: scene,
                tag,
                op,
            };
            request(world, tag);
        }
        CondAction::WeatherArea { area, state } => {
            let area = SetWeatherArea {
                uid,
                area_id: area,
                state,
            };
            request(world, area);
        }
        CondAction::RegisterBundles(bundles) => {
            for bundle in bundles {
                group_bundle::register(world, player, activity, bundle);
            }
        }
        CondAction::Sale(sale_id, change) => sale::change(world, player, activity, sale_id, change),
        CondAction::SendMail(config_id) => {
            send_notify_mail(world, uid, player, activity, config_id)
        }
        CondAction::SetScoreLimit(row) => score::set_score_limit(world, player, activity, row),
        CondAction::Kind(action) => run_kind(world, player, activity, action),
        CondAction::OpenVintageBooth => vintage_booth::open_booth(world, player, activity),
        CondAction::OpenGearStages(levels) => gear::open_stages(world, player, activity, &levels),
        CondAction::OpenVintageHuntingStages(stages) => {
            vintage_hunting::open_stages(world, player, activity, &stages)
        }
        CondAction::OpenGachaStages(stages) => {
            gacha_activity::open_stages(world, player, activity, &stages)
        }
        CondAction::OpenIrodoriMasterStages(levels) => {
            irodori::open_master_levels(world, player, activity, &levels)
        }
        CondAction::OpenSpiceStages(stages) => spice::open_stages(world, player, activity, &stages),
        CondAction::OpenSumoStage(stage) => sumo::open_stage(world, player, activity, stage),
        CondAction::OpenInstableSprayStage(stage) => {
            instable_spray::open_stage(world, player, activity, stage)
        }
        CondAction::PhotoPositions(positions, change) => {
            photo::change_positions(world, player, activity, &positions, change)
        }
        CondAction::UnlockMusic(music) => music_game::unlock_music(world, player, activity, music),
        CondAction::OpenCoinCollectLevel(level) => {
            coin_collect::open_level(world, player, activity, level)
        }
        CondAction::OpenElectroherculesStage(stage) => {
            electrohercules::open_stage(world, player, activity, stage)
        }
        CondAction::OpenRoguelikeStage(stage) => {
            roguelike::open_stage(world, player, activity, stage)
        }
        CondAction::OpenRogueDiaryStage(stage) => {
            rogue_diary::open_stage(world, player, activity, stage)
        }
        CondAction::OpenMistTrialLevels(levels) => {
            mist_trial::open_levels(world, player, activity, &levels)
        }
        CondAction::CloseContent => close_content(world, player, activity),
        CondAction::Aster(exec) => aster::run_exec(world, player, activity, exec),
        CondAction::Bartender(exec) => bartender::run_exec(world, player, activity, exec),
        CondAction::FleurFair(exec) => fleur_fair::run_exec(world, player, activity, exec),
        CondAction::Graven(exec) => graven_innocence::run_exec(world, player, activity, exec),
        CondAction::Vintage(exec) => vintage_store::run_exec(world, player, activity, exec),
        CondAction::OpenRegionSearch(play) => region_search::open(world, player, activity, play),
        CondAction::CloseRegionSearch(play) => region_search::close(world, player, activity, play),
        CondAction::MpPlay(play_id, change) => {
            request(
                world,
                ToggleMpPlay {
                    uid,
                    play_id,
                    change,
                },
            );
        }
        CondAction::ScenePlay(play_id, change) => {
            mp_play::toggle_scene_play(world, player, activity, play_id, change)
        }
        CondAction::OpenFungusCultivate(cultivate_id) => {
            fungus_fighter::unlock_cultivate(world, player, activity, cultivate_id)
        }
        CondAction::RefreshSuite {
            scene,
            group,
            suite,
        } => {
            let refresh = RefreshGroupSuite {
                uid,
                scene_id: scene,
                group_id: group,
                suite,
            };
            request(world, refresh);
        }
        CondAction::PointsHidden {
            scene,
            points,
            visibility,
        } => set_points_hidden(world, player, scene, &points, visibility),
        CondAction::WorldScene { scene, lock } => set_world_scene(world, player, scene, lock),
        CondAction::UnregisterBundles(bundles, unload) => {
            unregister_bundles(world, uid, player, &bundles, unload)
        }
        CondAction::UnregisterActivityBundles(unload) => {
            unregister_activity_bundles(world, uid, player, activity, unload)
        }
        CondAction::ActivateGivings(givings) => {
            for giving_id in givings {
                if let Err(retcode) = giving::activate(world, player, giving_id) {
                    debug!("activity {activity:?}: giving {giving_id} refused: {retcode:?}");
                }
            }
        }
        CondAction::DeactivateGivings(givings) => {
            for giving_id in givings {
                giving::deactivate(world, player, giving_id);
            }
        }
        CondAction::CondDefault { cond, state } => {
            set_cond_default(world, player, activity, cond, state)
        }
        CondAction::SceneTags(ops) => set_scene_tags(world, uid, activity, &ops),
        CondAction::NotifyBanner => notify_banner(world, player, activity),
        CondAction::TransferPoint {
            scene,
            point,
            interaction,
        } => transfer_point::change(world, player, activity, (scene, point), interaction),
        CondAction::Nothing => debug!("activity {activity:?}: a group exec official only logs"),
    }
}

fn set_world_scene(world: &mut World, player: Entity, scene: SceneId, lock: PointLock) {
    let done = match lock {
        PointLock::Unlock => unlock_scene(world, player, scene),
        PointLock::Lock => lock_scene(world, player, scene),
    };
    if !done {
        debug!("world scene {scene}: {lock:?} refused");
    }
}

/// Official checks `isGroupBundleRegistered` before each unregister.
pub(crate) fn unregister_bundles(
    world: &mut World,
    uid: Uid,
    player: Entity,
    bundles: &[u32],
    unload: GroupUnload,
) {
    let is_registered = group_bundle::reads(world).is_registered;
    for &bundle_id in bundles {
        if !is_registered(world, player, bundle_id) {
            continue;
        }
        let unregister = UnregisterGroupBundle {
            uid,
            bundle_id,
            force: unload == GroupUnload::Now,
        };
        request(world, unregister);
    }
}

pub(crate) fn unregister_activity_bundles(
    world: &mut World,
    uid: Uid,
    player: Entity,
    activity: ActivityId,
    unload: GroupUnload,
) {
    let Some(record) = world
        .get::<Activities>(player)
        .and_then(|activities| activities.get(activity))
    else {
        return;
    };

    let unregister = UnregisterActivityBundles {
        uid,
        activity_id: activity.0,
        schedule_id: record.schedule_id.0,
        force: unload == GroupUnload::Now,
    };
    request(world, unregister);
}

/// Official `setCondDefaultState`: a cond of this activity, re-read only when the state changes.
pub(crate) fn set_cond_default(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    cond: ActivityCondId,
    state: CondActive,
) {
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.activity().conds.get(cond.0) else {
        return;
    };
    let listed = world
        .resource::<ActivityIndex>()
        .cond(cond)
        .contains(&activity);
    let Some(mut activities) = world.get_mut::<Activities>(player) else {
        return;
    };
    let Some(record) = activities.records.get_mut(&activity).filter(|_| listed) else {
        debug!("activity {activity:?}: cond {cond:?} is not its own, default not changed");
        return;
    };

    let current = record
        .cond_overrides
        .get(&cond)
        .copied()
        .unwrap_or(match row.default_state {
            Some(ActivityCondDefaultState::Active) => CondActive::Active,
            Some(ActivityCondDefaultState::Inactive) => CondActive::Inactive,
            // As `eval_group` reads a cond without a server row.
            None if row.cond_comb == LogicType::Or => CondActive::Inactive,
            None => CondActive::Active,
        });
    if current == state {
        return;
    }
    record.cond_overrides.insert(cond, state);
    // Official `updateCond` sends nothing; the pass running this exec notifies once.
    update_record_conds(world, player, activity, Notify::Silent);
}

fn set_scene_tags(world: &mut World, uid: Uid, activity: ActivityId, ops: &[(TagOp, u32)]) {
    let data = world.resource::<GameData>().0.clone();
    let scene_tags = &data.scene().scene_tags;
    let scene_of = |tag: u32| scene_tags.get(tag).map(|row| row.scene_id);
    let Some(changes) = scene_tag_changes(ops, scene_of) else {
        warn!("activity {activity:?}: a scene tag of {ops:?} has no row, none changed");
        return;
    };

    for (scene_id, tag, op) in changes {
        let tag = SetSceneTag {
            uid,
            scene_id,
            tag,
            op,
        };
        request(world, tag);
    }
}

/// Official `tryNotifyBanner`: nothing once the player cleared the banner.
fn notify_banner(world: &mut World, player: Entity, activity: ActivityId) {
    let record = world
        .get::<Activities>(player)
        .and_then(|activities| activities.get(activity));
    let Some(record) = record.filter(|record| record.banner != BannerState::Cleared) else {
        return;
    };
    // The burst resends it, after the player data.
    if world.get::<BannersAtBurst>(player).is_some() {
        return;
    }

    let notify = ActivityBannerNotify {
        activity_id: activity.0,
        schedule_id: record.schedule_id.0,
        ..ActivityBannerNotify::default()
    };
    send_to(world, player, notify);
}

/// Official `checkAndTryNotifyBanner`: resent for a met or expired cond whose list carries it.
pub(crate) fn resend_banner(world: &mut World, player: Entity, activity: ActivityId) {
    let Some(record) = world
        .get::<Activities>(player)
        .and_then(|all| all.get(activity))
    else {
        return;
    };
    let conds = &world.resource::<GameData>().0.activity().conds;
    let banner = TypeName::Known(NewActivityActionType::ActivityBannerNotify);
    let sends_banner =
        |execs: &[ActivityCondExec]| execs.iter().any(|exec| exec.exec_type == banner);
    let due = record.conds.iter().any(|(cond, state)| {
        let row = conds.get(cond.0);
        row.is_some_and(|row| match state {
            CondState::Met => sends_banner(&row.meet_exec),
            CondState::Expired => sends_banner(&row.expire_exec),
            CondState::Unmet => false,
        })
    });

    if due {
        notify_banner(world, player, activity);
    }
}

/// Official `commonCloseContent`: once per schedule, the kind's hook, then the info.
pub(crate) fn close_content(world: &mut World, player: Entity, activity: ActivityId) {
    if !mark_content_closed(world, player, activity) {
        return;
    }

    let data = world.resource::<GameData>().0.clone();
    if let Some(row) = data.activity().activities.get(activity.0) {
        (kind_of(world, &row.activity_type).on_content_closed)(world, player, activity);
    }
    send_info(world, player, activity);
}

/// False when there is no record or its content was closed already.
pub(crate) fn mark_content_closed(world: &mut World, player: Entity, activity: ActivityId) -> bool {
    let Some(mut activities) = world.get_mut::<Activities>(player) else {
        return false;
    };
    let Some(record) = activities.records.get_mut(&activity) else {
        return false;
    };
    if record.content_closed {
        debug!("activity {activity:?}: content already closed this schedule");
        return false;
    }

    record.content_closed = true;
    true
}

fn run_kind(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    action: NewActivityActionType,
) {
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.activity().activities.get(activity.0) else {
        return;
    };
    if !(kind_of(world, &row.activity_type).on_exec)(world, player, activity, action) {
        debug!("activity {activity:?}: its kind does not run {action:?}");
    }
}

/// Official `acceptQuest(id, false, true)`: the accept conds hold or it is refused.
fn accept_quests(world: &mut World, player: Entity, activity: ActivityId, quests: Vec<QuestId>) {
    for quest in quests {
        if let Err(error) = api::accept(world, player, quest, AcceptSource::Exec) {
            debug!("activity {activity:?}: accept of quest {quest} refused: {error}");
        }
    }
}

fn cancel_quests(world: &mut World, player: Entity, activity: ActivityId, mains: Vec<MainQuestId>) {
    for main in mains {
        if let Err(retcode) = api::cancel_parent(world, player, main) {
            debug!("activity {activity:?}: cancel of quest {main} refused: {retcode:?}");
        }
    }
}

fn set_point(world: &mut World, player: Entity, scene: SceneId, point: PointId, lock: PointLock) {
    let done = match lock {
        PointLock::Unlock => unlock_point(world, player, scene, point),
        PointLock::Lock => lock_point(world, player, scene, point),
    };
    if !done {
        debug!("point {point} of scene {scene}: {lock:?} refused");
    }
}

/// Official `SEND_MAIL`: once per record unless its reward is refused; the end per `getStrByTime`.
fn send_notify_mail(
    world: &mut World,
    uid: Uid,
    player: Entity,
    activity: ActivityId,
    config_id: u32,
) {
    let timezone = world.resource::<DailyRules>().timezone;
    let activities = world.get::<Activities>(player);
    let Some(record) = activities.and_then(|activities| activities.records.get(&activity)) else {
        return;
    };
    if record.notify_mail_sent {
        debug!("activity {activity:?}: notify mail {config_id} already sent this schedule");
        return;
    }
    let end = timezone.wall_clock_text(record.end);

    let limit = ItemLimitType::ACTIVITY_CONDITION_MAIL_REWARD;
    if !item::check_and_record_mail_reward(world, player, config_id, limit) {
        debug!("activity {activity:?}: notify mail {config_id} refused by its reward");
        return;
    }

    if let Some(mut activities) = world.get_mut::<Activities>(player)
        && let Some(record) = activities.records.get_mut(&activity)
    {
        record.notify_mail_sent = true;
    }

    let content = MailContent::Template {
        config_id,
        arguments: vec![end],
    };
    let mail = OutgoingMail {
        content,
        items: Vec::new(),
        expire_days: None,
        importance: MailImportance::Normal,
        reason: ActionReasonType::ACTIVITY_COND,
        item_limit: limit,
    };
    request(world, SendMail { to: uid, mail });
}

/// One `debug!` per type per process.
fn unsupported(exec: &ActivityCondExec) {
    static SEEN: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());
    let name = match &exec.exec_type {
        TypeName::Known(action) => format!("{action:?}"),
        TypeName::Unknown(name) => name.to_string(),
    };
    let mut seen = SEEN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if seen.insert(name.clone()) {
        debug!("activity cond exec {name} is not run by the base");
    }
}

#[cfg(test)]
mod tests {
    use open_shen_player_quest::state::QuestBook;
    use open_shen_player_quest::vars::set_global_var;
    use open_shen_proto::game::{ActivityCondStateChangeNotify, ActivityInfoNotify};
    use open_shen_resources::{
        DropTables, MailRow, NewActivityActionType as Action, NewActivityCondType, ResourcePack,
        Table, TypeName,
    };
    use open_shen_types::{RewardId, UnixMillis};

    use super::*;
    use crate::mp_play::ToggleScenePlay;
    use crate::testing::*;

    fn exec(action: Action, params: &[&str]) -> ActivityCondExec {
        ActivityCondExec {
            exec_type: TypeName::Known(action),
            param: params.iter().map(|param| (*param).to_owned()).collect(),
        }
    }

    fn unknown(name: &str, params: &[&str]) -> ActivityCondExec {
        ActivityCondExec {
            exec_type: TypeName::Unknown(name.into()),
            ..exec(Action::ForbidGroup, params)
        }
    }

    /// 2016020's server row: the step, its NPC group and a sale, all undone on expiry.
    fn camp_cond() -> ActivityCondRow {
        ActivityCondRow {
            cond_id: 2_016_020,
            default_state: Some(ActivityCondDefaultState::Active),
            meet_exec: vec![
                exec(Action::AcceptQuest, &["7368201"]),
                exec(Action::LoadDynamicGroup, &["133002165"]),
                exec(Action::ActivateSale, &["8"]),
            ],
            expire_exec: vec![
                exec(Action::CancelQuest, &["73682"]),
                exec(Action::UnloadDynamicGroup, &["133002165"]),
                exec(Action::DeactivateSale, &["8"]),
            ],
            ..ActivityCondRow::default()
        }
    }

    #[test]
    fn each_run_exec_reads_its_params() {
        let checks = [
            (
                exec(Action::AcceptQuest, &["7268501", "7268502"]),
                CondAction::AcceptQuests(vec![QuestId(7_268_501), QuestId(7_268_502)]),
            ),
            (
                exec(Action::CancelQuest, &["72685"]),
                CondAction::CancelQuests(vec![MainQuestId(72_685)]),
            ),
            (
                exec(Action::LoadDynamicGroup, &["133101248", "133102091"]),
                CondAction::LoadGroups(vec![GroupId(133_101_248), GroupId(133_102_091)]),
            ),
            (
                exec(Action::UnloadDynamicGroup, &["133209077"]),
                CondAction::UnloadGroups(vec![GroupId(133_209_077)], GroupUnload::Now),
            ),
            (
                exec(Action::DelayUnloadDynamicGroup, &["133212590"]),
                CondAction::UnloadGroups(vec![GroupId(133_212_590)], GroupUnload::WhenOutOfRange),
            ),
            (
                exec(Action::UnlockPoint, &["150"]),
                CondAction::Point {
                    scene: MAIN_WORLD_SCENE,
                    point: PointId(150),
                    lock: PointLock::Unlock,
                },
            ),
            (
                exec(Action::LockPoint, &["216", "5"]),
                CondAction::Point {
                    scene: SceneId(5),
                    point: PointId(216),
                    lock: PointLock::Lock,
                },
            ),
            (
                exec(Action::AddSceneTag, &["4", "108"]),
                CondAction::SceneTag {
                    scene: SceneId(4),
                    tag: 108,
                    op: TagOp::Add,
                },
            ),
            (
                exec(Action::CloseWeatherArea, &["1008"]),
                CondAction::WeatherArea {
                    area: 1008,
                    state: AreaState::Closed,
                },
            ),
            (
                exec(Action::RegisterGroupBundle, &["20070101"]),
                CondAction::RegisterBundles(vec![20_070_101]),
            ),
            (
                exec(Action::ActivateSale, &["8"]),
                CondAction::Sale(8, SaleChange::Activate),
            ),
            (
                exec(Action::DeactivateSale, &["8"]),
                CondAction::Sale(8, SaleChange::Deactivate),
            ),
            (exec(Action::SendMail, &["84"]), CondAction::SendMail(84)),
            (
                exec(Action::SetScoreLimit, &["5023001"]),
                CondAction::SetScoreLimit(5_023_001),
            ),
            (
                exec(Action::OpenVintageOpenBooth, &["1"]),
                CondAction::OpenVintageBooth,
            ),
            (
                exec(Action::OpenFungusFighterFungusCaltivate, &["3"]),
                CondAction::OpenFungusCultivate(3),
            ),
            (
                exec(Action::OpenGearStage, &["1", "one", "2"]),
                CondAction::OpenGearStages(vec![1, 2]),
            ),
            (
                exec(Action::OpenVintageHuntingStage, &["2", "two", "3"]),
                CondAction::OpenVintageHuntingStages(vec![2, 3]),
            ),
            (
                exec(Action::OpenGachaStage, &["4", "5", "6"]),
                CondAction::OpenGachaStages(vec![4, 5, 6]),
            ),
            (
                exec(Action::OpenIrodoriMasterStage, &["1", "2"]),
                CondAction::OpenIrodoriMasterStages(vec![1, 2]),
            ),
            (
                exec(Action::OpenIrodoriChessStage, &[]),
                CondAction::Kind(Action::OpenIrodoriChessStage),
            ),
            (
                exec(Action::VintageOpenMarketShop, &["2"]),
                CondAction::Vintage(VintageExec::OpenStore(2)),
            ),
            (
                exec(Action::VintageInterruptMarketShopContent, &["0"]),
                CondAction::Vintage(VintageExec::InterruptStoreContent(0)),
            ),
            (
                exec(Action::VintageShopRefreshHelpCd, &[]),
                CondAction::Vintage(VintageExec::RefreshHelpCd),
            ),
            (
                exec(Action::CloseVintageContent, &[]),
                CondAction::Vintage(VintageExec::CloseContent),
            ),
            (
                exec(Action::OpenCoinCollectLevel, &["2"]),
                CondAction::OpenCoinCollectLevel(2),
            ),
            (
                exec(Action::ElectroherculesBattleOpenLevel, &["3"]),
                CondAction::OpenElectroherculesStage(3),
            ),
            (
                exec(Action::OpenRoguelikeDungeonStage, &["2"]),
                CondAction::OpenRoguelikeStage(2),
            ),
            (
                exec(Action::CloseRoguelikeDungeonContent, &[]),
                CondAction::Kind(Action::CloseRoguelikeDungeonContent),
            ),
            (
                exec(Action::OpenRogueDiaryStage, &["3"]),
                CondAction::OpenRogueDiaryStage(3),
            ),
            (
                exec(Action::OpenMistTrialDungeonChallenge, &["1", "x", "2"]),
                CondAction::OpenMistTrialLevels(vec![1, 2]),
            ),
            (
                exec(Action::CloseRogueDiaryContent, &[]),
                CondAction::Kind(Action::CloseRogueDiaryContent),
            ),
            (
                exec(Action::CloseLanternRiteContent, &[]),
                CondAction::Kind(Action::CloseLanternRiteContent),
            ),
            (
                exec(Action::CommonCloseContent, &[]),
                CondAction::CloseContent,
            ),
            (
                exec(Action::CloseBartenderContent, &[]),
                CondAction::Kind(Action::CloseBartenderContent),
            ),
            (
                exec(Action::OpenAsterPhase, &["2"]),
                CondAction::Aster(AsterExec::OpenPhase(2)),
            ),
            (
                exec(Action::CloseAsterContent, &[]),
                CondAction::Aster(AsterExec::CloseContent),
            ),
            (
                exec(Action::UnlockBartenderMaterial, &["410001", "410004"]),
                CondAction::Bartender(BartenderExec::Materials(vec![410_001, 410_004])),
            ),
            (
                exec(Action::UnlockBartenderStoryModule, &["1", "2"]),
                CondAction::Bartender(BartenderExec::Tasks(vec![1, 2])),
            ),
            (
                exec(Action::UnlockBartenderLevel, &["3"]),
                CondAction::Bartender(BartenderExec::Levels(vec![3])),
            ),
            (
                exec(Action::UnlockBartenderDevelopModule, &[]),
                CondAction::Bartender(BartenderExec::DevelopModule),
            ),
            (
                exec(Action::OpenSpiceStage, &["2", "x", "3"]),
                CondAction::OpenSpiceStages(vec![2, 3]),
            ),
            (
                exec(Action::OpenSumoStage, &["4"]),
                CondAction::OpenSumoStage(4),
            ),
            (
                exec(Action::OpenInstableSprayStage, &["2"]),
                CondAction::OpenInstableSprayStage(2),
            ),
            (
                exec(Action::OpenPhotoPosId, &["15", "16"]),
                CondAction::PhotoPositions(vec![15, 16], PhotoChange::Open),
            ),
            (
                exec(Action::ClosePhotoPosId, &["15"]),
                CondAction::PhotoPositions(vec![15], PhotoChange::Close),
            ),
            (
                exec(Action::UnlockMusicByMusicGameActivity, &["3"]),
                CondAction::UnlockMusic(3),
            ),
            (
                exec(Action::OpenRegionSearch, &["1001"]),
                CondAction::OpenRegionSearch(1001),
            ),
            (
                exec(Action::CloseRegionSearch, &["1001"]),
                CondAction::CloseRegionSearch(1001),
            ),
            (
                exec(Action::OpenMpPlay, &["1"]),
                CondAction::MpPlay(1, MpPlayChange::Open),
            ),
            (
                exec(Action::CloseMpPlay, &["1"]),
                CondAction::MpPlay(1, MpPlayChange::Close),
            ),
            (
                exec(Action::ActivateSceneMpPlay, &["4"]),
                CondAction::ScenePlay(4, ScenePlayChange::Activate),
            ),
            (
                exec(Action::OpenSceneMpPlay, &["2"]),
                CondAction::ScenePlay(2, ScenePlayChange::Open),
            ),
            (
                exec(Action::CloseSceneMpPlay, &["3"]),
                CondAction::ScenePlay(3, ScenePlayChange::Close),
            ),
            (exec(Action::ForbidGroup, &[]), CondAction::Nothing),
            (
                exec(Action::UnlockFleurFairDungeon, &[]),
                CondAction::FleurFair(FleurFairExec::UnlockDungeon),
            ),
            (
                exec(Action::FleurFairOpenDungeonSection, &["2"]),
                CondAction::FleurFair(FleurFairExec::OpenSection(2)),
            ),
            (
                exec(Action::FleurFairOpenMinigame, &["1001"]),
                CondAction::FleurFair(FleurFairExec::OpenMinigame(1001)),
            ),
            (
                exec(Action::CloseFleurFairContent, &[]),
                CondAction::CloseContent,
            ),
            (
                exec(Action::OpenGravenInnocenceCampStage, &["2"]),
                CondAction::Graven(GravenExec::CampStage(2)),
            ),
            (
                exec(Action::OpenGravenInnocencePhotoStage, &["3"]),
                CondAction::Graven(GravenExec::PhotoStage(3)),
            ),
            (
                exec(Action::OpenGravenInnocenceRaceLevel, &["4"]),
                CondAction::Graven(GravenExec::RaceLevel(4)),
            ),
            (
                exec(Action::OpenGravenInnocenceCarveStage, &["1"]),
                CondAction::Graven(GravenExec::CarveStage(1)),
            ),
            (
                exec(Action::CloseGravenInnocenceContent, &[]),
                CondAction::CloseContent,
            ),
            (
                exec(Action::CloseWinterCampContent, &[]),
                CondAction::Kind(Action::CloseWinterCampContent),
            ),
            (
                exec(Action::RefreshGroupSuite, &["133209018", "2"]),
                CondAction::RefreshSuite {
                    scene: MAIN_WORLD_SCENE,
                    group: GroupId(133_209_018),
                    suite: 2,
                },
            ),
            (
                exec(Action::RefreshGroupSuite, &["133004927", "1", "5"]),
                CondAction::RefreshSuite {
                    scene: SceneId(5),
                    group: GroupId(133_004_927),
                    suite: 1,
                },
            ),
            (
                exec(Action::HideScenePoint, &["4", "14", "15"]),
                CondAction::PointsHidden {
                    scene: SceneId(4),
                    points: vec![PointId(14), PointId(15)],
                    visibility: PointVisibility::Hidden,
                },
            ),
            (
                exec(Action::ShowScenePoint, &["4", "28"]),
                CondAction::PointsHidden {
                    scene: SceneId(4),
                    points: vec![PointId(28)],
                    visibility: PointVisibility::Shown,
                },
            ),
            (
                exec(Action::LockPlayerWorldScene, &["7"]),
                CondAction::WorldScene {
                    scene: SceneId(7),
                    lock: PointLock::Lock,
                },
            ),
            (
                exec(Action::UnlockPlayerWorldScene, &["9"]),
                CondAction::WorldScene {
                    scene: SceneId(9),
                    lock: PointLock::Unlock,
                },
            ),
            (
                exec(Action::UnregisterGroupBundle, &["20070101", "20070102"]),
                CondAction::UnregisterBundles(
                    vec![20_070_101, 20_070_102],
                    GroupUnload::WhenOutOfRange,
                ),
            ),
            (
                exec(Action::UnloadGroupBundle, &["50800101"]),
                CondAction::UnregisterBundles(vec![50_800_101], GroupUnload::Now),
            ),
            (
                exec(Action::UnregisterAllGroupBundle, &["1"]),
                CondAction::UnregisterActivityBundles(GroupUnload::Now),
            ),
            (
                exec(Action::UnregisterAllGroupBundle, &["0"]),
                CondAction::UnregisterActivityBundles(GroupUnload::WhenOutOfRange),
            ),
            (
                exec(Action::ActiveItemGiving, &["6900812", "6900912"]),
                CondAction::ActivateGivings(vec![6_900_812, 6_900_912]),
            ),
            (
                exec(Action::DeactiveItemGiving, &["6900812"]),
                CondAction::DeactivateGivings(vec![6_900_812]),
            ),
            (
                exec(Action::ModifyActivityCondDefault, &["2005051", "否"]),
                CondAction::CondDefault {
                    cond: ActivityCondId(2_005_051),
                    state: CondActive::Inactive,
                },
            ),
            (
                exec(Action::ModifyActivityCondDefault, &["2005051", "是"]),
                CondAction::CondDefault {
                    cond: ActivityCondId(2_005_051),
                    state: CondActive::Active,
                },
            ),
            (
                exec(Action::OperateSceneTagVec, &["1:156", "2:155"]),
                CondAction::SceneTags(vec![(TagOp::Add, 156), (TagOp::Del, 155)]),
            ),
            (
                exec(Action::OperateSceneTagVec, &["3:7", "1:3:4"]),
                CondAction::SceneTags(vec![(TagOp::Add, 3), (TagOp::Add, 4)]),
            ),
            (
                exec(Action::ActivityBannerNotify, &[]),
                CondAction::NotifyBanner,
            ),
            (
                exec(Action::DisableTransferPointInteraction, &["357"]),
                CondAction::TransferPoint {
                    scene: MAIN_WORLD_SCENE,
                    point: PointId(357),
                    interaction: Interaction::Disabled,
                },
            ),
            (
                exec(Action::EnableTransferPointInteraction, &["417", "5"]),
                CondAction::TransferPoint {
                    scene: SceneId(5),
                    point: PointId(417),
                    interaction: Interaction::Enabled,
                },
            ),
        ];
        for (exec, expected) in checks {
            assert_eq!(parse(&exec), Ok(expected), "{exec:?}");
        }
    }

    #[test]
    fn an_exec_the_base_cannot_run_or_read_is_refused() {
        let refusals = [
            (
                unknown("NEW_ACTIVITY_ACTION_OPEN_DRAGON_SPINE_PHASE", &["1"]),
                ExecError::Unsupported,
            ),
            (exec(Action::ActivateSale, &[]), ExecError::BadParams),
            (exec(Action::SendMail, &["mail"]), ExecError::BadParams),
            (exec(Action::SetScoreLimit, &[]), ExecError::BadParams),
            (
                exec(Action::OpenFungusFighterFungusCaltivate, &[]),
                ExecError::BadParams,
            ),
            (exec(Action::OpenGearStage, &[]), ExecError::BadParams),
            (exec(Action::OpenSumoStage, &["one"]), ExecError::BadParams),
            (
                exec(Action::OpenPhotoPosId, &["15", "x"]),
                ExecError::BadParams,
            ),
            (exec(Action::ClosePhotoPosId, &[]), ExecError::BadParams),
            (
                exec(Action::VintageOpenMarketShop, &[]),
                ExecError::BadParams,
            ),
            (
                exec(Action::OpenVintageHuntingStage, &[]),
                ExecError::BadParams,
            ),
            (exec(Action::OpenGachaStage, &[]), ExecError::BadParams),
            (
                exec(Action::OpenGachaStage, &["4", "five"]),
                ExecError::BadParams,
            ),
            (
                exec(Action::FleurFairOpenDungeonSection, &[]),
                ExecError::BadParams,
            ),
            (
                exec(Action::FleurFairOpenMinigame, &["minigame"]),
                ExecError::BadParams,
            ),
            (
                exec(Action::LoadDynamicGroup, &["group"]),
                ExecError::BadParams,
            ),
            (exec(Action::LoadDynamicGroup, &[]), ExecError::BadParams),
            (exec(Action::UnlockPoint, &[]), ExecError::BadParams),
            (exec(Action::AddSceneTag, &["4"]), ExecError::BadParams),
            (exec(Action::OpenRegionSearch, &[]), ExecError::BadParams),
            (exec(Action::OpenMpPlay, &[]), ExecError::BadParams),
            (exec(Action::CloseMpPlay, &["play"]), ExecError::BadParams),
            (exec(Action::ActivateSceneMpPlay, &[]), ExecError::BadParams),
            (
                exec(Action::OpenSceneMpPlay, &["play"]),
                ExecError::BadParams,
            ),
            (exec(Action::CloseSceneMpPlay, &[]), ExecError::BadParams),
            (
                exec(Action::OpenIrodoriMasterStage, &["1", "two"]),
                ExecError::BadParams,
            ),
            (
                exec(Action::RefreshGroupSuite, &["1"]),
                ExecError::BadParams,
            ),
            (
                exec(Action::RefreshGroupSuite, &["1", "2", "x"]),
                ExecError::BadParams,
            ),
            (exec(Action::HideScenePoint, &["4"]), ExecError::BadParams),
            (
                exec(Action::ShowScenePoint, &["4", "x"]),
                ExecError::BadParams,
            ),
            (
                exec(Action::LockPlayerWorldScene, &[]),
                ExecError::BadParams,
            ),
            (exec(Action::UnloadGroupBundle, &[]), ExecError::BadParams),
            (
                exec(Action::UnregisterAllGroupBundle, &[]),
                ExecError::BadParams,
            ),
            (
                exec(Action::OpenMistTrialDungeonChallenge, &[]),
                ExecError::BadParams,
            ),
            (exec(Action::ActiveItemGiving, &["x"]), ExecError::BadParams),
            (
                exec(Action::ModifyActivityCondDefault, &["2005051"]),
                ExecError::BadParams,
            ),
            (
                exec(Action::ModifyActivityCondDefault, &["2005051", "maybe"]),
                ExecError::BadParams,
            ),
            (
                exec(Action::OperateSceneTagVec, &["1"]),
                ExecError::BadParams,
            ),
            (
                exec(Action::OperateSceneTagVec, &["1:x"]),
                ExecError::BadParams,
            ),
            (
                exec(Action::DisableTransferPointInteraction, &[]),
                ExecError::BadParams,
            ),
            (
                exec(Action::EnableTransferPointInteraction, &["417", "x"]),
                ExecError::BadParams,
            ),
        ];
        for (exec, expected) in refusals {
            assert_eq!(parse(&exec), Err(expected), "{exec:?}");
        }
    }

    #[test]
    fn an_open_section_exec_without_a_section_number_is_refused() {
        let bad: [&[&str]; 4] = [&[], &[""], &["section"], &["-1"]];
        for params in bad {
            let exec = exec(Action::FleurFairOpenDungeonSection, params);
            assert_eq!(parse(&exec), Err(ExecError::BadParams), "{params:?}");
        }
    }

    #[test]
    fn a_met_cond_plans_its_meet_execs_and_an_expired_one_its_expire_execs() {
        let row = camp_cond();
        let group = GroupId(133_002_165);

        let met = planned(&row, CondState::Met, Pass::Change);
        let expired = planned(&row, CondState::Expired, Pass::Change);

        let accept = CondAction::AcceptQuests(vec![QuestId(7_368_201)]);
        let load = CondAction::LoadGroups(vec![group]);
        assert_eq!(
            met,
            [accept, load, CondAction::Sale(8, SaleChange::Activate)]
        );
        let cancel = CondAction::CancelQuests(vec![MainQuestId(73_682)]);
        let unload = CondAction::UnloadGroups(vec![group], GroupUnload::Now);
        let close = CondAction::Sale(8, SaleChange::Deactivate);
        assert_eq!(expired, [cancel, unload, close]);
        assert!(planned(&row, CondState::Unmet, Pass::Change).is_empty());
    }

    #[test]
    fn an_mp_play_exec_asks_the_seam_for_the_play() {
        let mut harness = Harness::open(OTHER);
        let player = harness.player;

        let open = CondAction::MpPlay(1, MpPlayChange::Open);
        run(&mut harness.world, player, ActivityId(OTHER), open);
        let close = CondAction::MpPlay(1, MpPlayChange::Close);
        run(&mut harness.world, player, ActivityId(OTHER), close);
        harness.settle();

        let toggle = |change| ToggleMpPlay {
            uid: UID,
            play_id: 1,
            change,
        };
        assert_eq!(
            harness.caught().mp_plays,
            [toggle(MpPlayChange::Open), toggle(MpPlayChange::Close)]
        );
    }

    #[test]
    fn a_scene_play_exec_asks_the_seam_for_the_play() {
        let mut harness = Harness::open(OTHER);
        let player = harness.player;

        for change in [
            ScenePlayChange::Activate,
            ScenePlayChange::Open,
            ScenePlayChange::Close,
        ] {
            let action = CondAction::ScenePlay(2, change);
            run(&mut harness.world, player, ActivityId(OTHER), action);
        }
        harness.settle();

        let toggle = |change| ToggleScenePlay {
            uid: UID,
            play_id: 2,
            change,
            activity_id: OTHER,
        };
        let expected = [
            toggle(ScenePlayChange::Activate),
            toggle(ScenePlayChange::Open),
            toggle(ScenePlayChange::Close),
        ];
        assert_eq!(harness.caught().scene_plays, expected);
    }

    fn met_var_cond() -> Harness {
        met_var_cond_in(test_pack())
    }

    fn met_var_cond_in(pack: ResourcePack) -> Harness {
        let mut harness = Harness::open_in(OTHER, pack);
        let player = harness.player;
        harness
            .world
            .entity_mut(player)
            .insert(QuestBook::default());

        set_global_var(&mut harness.world, player, VAR_KEY, 2);
        harness.settle();
        harness
    }

    /// The harness saves no quest state, so the var comes back by hand.
    fn relog_keeping_the_var(harness: &mut Harness) {
        harness.relog_with(|world, player| {
            world.entity_mut(player).insert(QuestBook::default());
            set_global_var(world, player, VAR_KEY, 2);
        });
    }

    fn registered_groups(harness: &Harness) -> Vec<GroupId> {
        let registered = harness.caught().registered.iter();
        registered.map(|intent| intent.group_id).collect()
    }

    #[test]
    fn a_meeting_cond_runs_its_meet_execs_once() {
        let mut harness = met_var_cond();
        let player = harness.player;

        set_global_var(&mut harness.world, player, VAR_KEY + 1, 5);
        harness.settle();

        assert_eq!(registered_groups(&harness), [VAR_GROUP]);
        let tags = &harness.caught().scene_tags;
        assert_eq!(tags.len(), 1);
        assert_eq!((tags[0].scene_id, tags[0].tag), (MAIN_WORLD_SCENE, VAR_TAG));
    }

    #[test]
    fn a_relog_loads_the_met_conds_groups_again_and_nothing_else() {
        let mut harness = met_var_cond();

        relog_keeping_the_var(&mut harness);

        assert_eq!(harness.record(OTHER).conds_in(CondState::Met), [COND_VAR]);
        assert_eq!(registered_groups(&harness), [VAR_GROUP, VAR_GROUP]);
        assert_eq!(harness.caught().scene_tags.len(), 1);
    }

    #[test]
    fn an_expiring_cond_runs_its_expire_execs() {
        let mut harness = met_var_cond();
        let player = harness.player;

        set_global_var(&mut harness.world, player, VAR_KEY, 3);
        harness.settle();

        let unregistered = &harness.caught().unregistered;
        assert_eq!(unregistered.len(), 1);
        assert_eq!(
            (&unregistered[0].groups[..], unregistered[0].unload),
            (&[VAR_GROUP][..], GroupUnload::Now)
        );
    }

    #[test]
    fn a_refresh_replays_only_the_dynamic_group_execs() {
        let row = camp_cond();
        let group = GroupId(133_002_165);

        let met = planned(&row, CondState::Met, Pass::Refresh);
        let expired = planned(&row, CondState::Expired, Pass::Refresh);

        assert_eq!(met, [CondAction::LoadGroups(vec![group])]);
        let unload = CondAction::UnloadGroups(vec![group], GroupUnload::Now);
        assert_eq!(expired, [unload]);
    }

    #[test]
    fn the_close_content_exec_closes_the_record_once_and_resends_the_info() {
        let mut harness = Harness::open(FUNGUS);
        let (player, activity) = (harness.player, ActivityId(FUNGUS));

        for _ in 0..2 {
            run(
                &mut harness.world,
                player,
                activity,
                CondAction::CloseContent,
            );
            harness.settle();
        }

        assert!(harness.record(FUNGUS).content_closed);
        let infos = harness.sent_of::<ActivityInfoNotify>();
        let closed = infos.iter().map(|notify| {
            let info = notify.activity_info.as_ref();
            info.is_some_and(|info| info.is_common_content_closed)
        });
        // Fungus fighter's own hook sends one more, as official's `clearBinData` does.
        assert_eq!(closed.collect::<Vec<_>>(), [true, true]);
    }

    fn mail_configs(harness: &Harness) -> Vec<u32> {
        let mails = harness.caught().mails.iter();
        let config = |mail: &SendMail| match &mail.mail.content {
            MailContent::Template { config_id, .. } => *config_id,
            MailContent::Text { .. } => 0,
        };
        mails.map(config).collect()
    }

    #[test]
    fn a_meeting_cond_sends_its_notify_mail_with_the_schedule_end() {
        let harness = met_var_cond();

        let mails = &harness.caught().mails;
        assert_eq!(mails.len(), 1);
        assert_eq!(mails[0].to, UID);
        let content = MailContent::Template {
            config_id: VAR_MAIL,
            arguments: vec!["2026-12-18 04:00:00".to_owned()],
        };
        assert_eq!(mails[0].mail.content, content);
        assert_eq!(mails[0].mail.expire_days, None);
        assert!(mails[0].mail.items.is_empty());
        let reason = (mails[0].mail.reason, mails[0].mail.item_limit);
        let official = (
            ActionReasonType::ACTIVITY_COND,
            ItemLimitType::ACTIVITY_CONDITION_MAIL_REWARD,
        );
        assert_eq!(reason, official);
        assert!(harness.record(OTHER).notify_mail_sent);
    }

    #[test]
    fn a_notify_mail_whose_reward_is_refused_is_not_marked_sent() {
        let reward_without_a_row = RewardId(240_003);
        let mail = MailRow {
            id: VAR_MAIL,
            reward_id: reward_without_a_row,
            ..MailRow::default()
        };
        let mut pack = test_pack();
        pack.set_drops(DropTables {
            mails: Table::from_rows("mails", vec![mail]).unwrap(),
            ..DropTables::default()
        });

        let harness = met_var_cond_in(pack);

        assert!(harness.caught().mails.is_empty());
        assert!(!harness.record(OTHER).notify_mail_sent);
    }

    #[test]
    fn the_notify_mail_goes_once_per_schedule() {
        let mut harness = met_var_cond();
        let player = harness.player;

        set_global_var(&mut harness.world, player, VAR_KEY, 3);
        harness.settle();
        set_global_var(&mut harness.world, player, VAR_KEY, 2);
        harness.settle();
        relog_keeping_the_var(&mut harness);

        assert_eq!(mail_configs(&harness), [VAR_MAIL]);
        assert_eq!(harness.record(OTHER).conds_in(CondState::Met), [COND_VAR]);
    }

    #[test]
    fn a_new_schedule_sends_the_notify_mail_again() {
        let mut harness = met_var_cond();
        let next = entry(
            2,
            OTHER,
            UnixMillis(NOW.0 - DAY_MS),
            UnixMillis(NOW.0 + 10 * DAY_MS),
        );

        harness.apply_next(vec![next]);

        assert_eq!(mail_configs(&harness), [VAR_MAIL, VAR_MAIL]);
    }

    #[test]
    fn a_suite_exec_asks_the_seam_to_refresh_the_group() {
        let mut harness = Harness::open(OTHER);
        let player = harness.player;

        let refresh = CondAction::RefreshSuite {
            scene: MAIN_WORLD_SCENE,
            group: VAR_GROUP,
            suite: 2,
        };
        run(&mut harness.world, player, ActivityId(OTHER), refresh);
        harness.settle();

        let expected = RefreshGroupSuite {
            uid: UID,
            scene_id: MAIN_WORLD_SCENE,
            group_id: VAR_GROUP,
            suite: 2,
        };
        assert_eq!(harness.caught().suite_refreshes, [expected]);
    }

    #[test]
    fn the_bundle_execs_drop_only_held_bundles_and_unload_forces() {
        let mut harness = Harness::open(OTHER);
        let player = harness.player;
        harness.world.resource_mut::<Caught>().held = BTreeSet::from([1, 3]);

        let unregister = CondAction::UnregisterBundles(vec![1, 2], GroupUnload::WhenOutOfRange);
        run(&mut harness.world, player, ActivityId(OTHER), unregister);
        let unload = CondAction::UnregisterBundles(vec![3], GroupUnload::Now);
        run(&mut harness.world, player, ActivityId(OTHER), unload);
        harness.settle();

        let dropped = harness.caught().unregistered_bundles.iter();
        let dropped: Vec<_> = dropped
            .map(|intent| (intent.bundle_id, intent.force))
            .collect();
        assert_eq!(dropped, [(1, false), (3, true)]);
    }

    #[test]
    fn the_unregister_all_exec_asks_for_the_records_schedule() {
        let mut harness = Harness::open(OTHER);
        let player = harness.player;

        let all = CondAction::UnregisterActivityBundles(GroupUnload::Now);
        run(&mut harness.world, player, ActivityId(OTHER), all);
        harness.settle();

        let expected = UnregisterActivityBundles {
            uid: UID,
            activity_id: OTHER,
            schedule_id: 1,
            force: true,
        };
        assert_eq!(harness.caught().activity_bundle_drops, [expected]);
    }

    #[test]
    fn a_cond_default_exec_switches_its_cond_off_and_expires_it() {
        let mut harness = met_var_cond();
        let player = harness.player;

        let off = CondAction::CondDefault {
            cond: ActivityCondId(COND_VAR),
            state: CondActive::Inactive,
        };
        run(&mut harness.world, player, ActivityId(OTHER), off);
        harness.settle();

        let record = harness.record(OTHER);
        assert_eq!(record.conds_in(CondState::Expired), [COND_VAR]);
        let state = record.cond_overrides.get(&ActivityCondId(COND_VAR));
        assert_eq!(state, Some(&CondActive::Inactive));
    }

    #[test]
    fn a_cond_default_exec_in_a_pass_leaves_one_notify_with_the_final_lists() {
        const KEY: u32 = 41;
        const TARGET: u32 = 5_073_011;
        const SOURCE: u32 = 5_073_012;
        let var_cond = |cond_id, meet_exec| ActivityCondRow {
            cond_id,
            items: vec![cond_item(
                NewActivityCondType::QuestGlobalVarEqual,
                &[&KEY.to_string(), "1"],
            )],
            meet_exec,
            ..ActivityCondRow::default()
        };
        let mut tables = activity_tables();
        add_cond(&mut tables, OTHER, var_cond(TARGET, Vec::new()));
        let off = exec(
            Action::ModifyActivityCondDefault,
            &[&TARGET.to_string(), "否"],
        );
        add_cond(&mut tables, OTHER, var_cond(SOURCE, vec![off]));
        let mut pack = test_pack();
        pack.set_activity(tables);
        let mut harness = Harness::open_in(OTHER, pack);
        let player = harness.player;
        harness
            .world
            .entity_mut(player)
            .insert(QuestBook::default());

        set_global_var(&mut harness.world, player, KEY, 1);
        harness.settle();

        let notifies = harness.sent_of::<ActivityCondStateChangeNotify>();
        assert_eq!(notifies.len(), 1);
        assert_eq!(notifies[0].meet_cond_list, [SOURCE]);
        assert_eq!(notifies[0].expire_cond_list, [TARGET]);
    }

    #[test]
    fn a_cond_default_exec_on_a_cond_of_another_activity_changes_nothing() {
        let mut harness = met_var_cond();
        let player = harness.player;

        let off = CondAction::CondDefault {
            cond: ActivityCondId(COND_VAR),
            state: CondActive::Inactive,
        };
        run(&mut harness.world, player, ActivityId(FUNGUS), off);
        harness.settle();

        let record = harness.record(OTHER);
        assert_eq!(record.conds_in(CondState::Met), [COND_VAR]);
        assert!(record.cond_overrides.is_empty());
    }

    #[test]
    fn scene_tag_ops_go_per_scene_adds_first_and_a_rowless_tag_stops_them_all() {
        let scene_of = |tag: u32| match tag {
            155 | 156 => Some(SceneId(3)),
            9 => Some(SceneId(1)),
            _ => None,
        };
        let ops = [(TagOp::Del, 155), (TagOp::Add, 156), (TagOp::Add, 9)];

        let changes = scene_tag_changes(&ops, scene_of);
        let rowless = scene_tag_changes(&[(TagOp::Add, 156), (TagOp::Add, 7)], scene_of);

        let expected = vec![
            (SceneId(1), 9, TagOp::Add),
            (SceneId(3), 156, TagOp::Add),
            (SceneId(3), 155, TagOp::Del),
        ];
        assert_eq!(changes, Some(expected));
        assert_eq!(rowless, None);
    }

    #[test]
    fn the_banner_exec_sends_the_banner_until_it_is_cleared() {
        let mut harness = Harness::open(OTHER);
        let (player, activity) = (harness.player, ActivityId(OTHER));

        run(
            &mut harness.world,
            player,
            activity,
            CondAction::NotifyBanner,
        );
        harness.settle();
        let first = harness.sent_of::<ActivityBannerNotify>();
        harness
            .world
            .get_mut::<Activities>(player)
            .unwrap()
            .records
            .get_mut(&activity)
            .unwrap()
            .banner = BannerState::Cleared;
        run(
            &mut harness.world,
            player,
            activity,
            CondAction::NotifyBanner,
        );
        harness.settle();

        let expected = ActivityBannerNotify {
            activity_id: OTHER,
            schedule_id: 1,
            ..ActivityBannerNotify::default()
        };
        assert_eq!(first, [expected]);
        assert!(harness.sent_of::<ActivityBannerNotify>().is_empty());
    }

    /// Meets on day one and sends the banner.
    const BANNER_MEET: u32 = 5_073_021;
    /// Meets on day one; its expire list sends the banner.
    const BANNER_EXPIRE: u32 = 5_073_022;

    fn banner_pack() -> ResourcePack {
        let day_one = |cond_id, meet_exec, expire_exec| ActivityCondRow {
            cond_id,
            items: vec![cond_item(NewActivityCondType::DaysGreatEqual, &["1"])],
            meet_exec,
            expire_exec,
            ..ActivityCondRow::default()
        };
        let banner = || vec![exec(Action::ActivityBannerNotify, &[])];
        let mut tables = activity_tables();
        add_cond(
            &mut tables,
            OTHER,
            day_one(BANNER_MEET, banner(), Vec::new()),
        );
        add_cond(
            &mut tables,
            OTHER,
            day_one(BANNER_EXPIRE, Vec::new(), banner()),
        );
        let mut pack = test_pack();
        pack.set_activity(tables);

        pack
    }

    fn banner_harness() -> Harness {
        Harness::open_in(OTHER, banner_pack())
    }

    fn set_cond(harness: &mut Harness, cond: u32, state: CondState) {
        let player = harness.player;
        let mut activities = harness.world.get_mut::<Activities>(player).unwrap();
        let record = activities.records.get_mut(&ActivityId(OTHER)).unwrap();
        record.conds.insert(ActivityCondId(cond), state);
    }

    fn burst_banners(harness: &mut Harness) -> Vec<ActivityBannerNotify> {
        let sent = harness.burst().into_iter();
        sent.filter_map(|packet| ActivityBannerNotify::try_from(packet).ok())
            .collect()
    }

    #[test]
    fn the_login_burst_resends_the_banner_of_a_met_cond_carrying_it() {
        let mut harness = banner_harness();

        let banners = burst_banners(&mut harness);

        let expected = ActivityBannerNotify {
            activity_id: OTHER,
            schedule_id: 1,
            ..ActivityBannerNotify::default()
        };
        assert_eq!(
            harness.record(OTHER).conds_in(CondState::Met),
            [BANNER_MEET, BANNER_EXPIRE]
        );
        assert_eq!(banners, [expected]);
    }

    #[test]
    fn an_expired_cond_resends_the_banner_only_through_its_expire_list() {
        let mut harness = banner_harness();
        set_cond(&mut harness, BANNER_MEET, CondState::Expired);
        set_cond(&mut harness, BANNER_EXPIRE, CondState::Unmet);
        let none = burst_banners(&mut harness);

        set_cond(&mut harness, BANNER_EXPIRE, CondState::Expired);
        let one = burst_banners(&mut harness);

        assert!(none.is_empty());
        assert_eq!(one.len(), 1);
    }

    #[test]
    fn a_cleared_banner_is_not_resent_at_login() {
        let mut harness = banner_harness();
        let player = harness.player;
        let uncleared = burst_banners(&mut harness);
        let mut activities = harness.world.get_mut::<Activities>(player).unwrap();
        activities
            .records
            .get_mut(&ActivityId(OTHER))
            .unwrap()
            .banner = BannerState::Cleared;

        assert_eq!(uncleared.len(), 1);
        assert!(burst_banners(&mut harness).is_empty());
    }

    #[test]
    fn a_calendar_landing_between_the_login_hook_and_the_burst_sends_one_banner() {
        let mut harness = Harness::restored_in(&SaveEnvelope::default(), banner_pack());
        // A login hook whose burst waits, as on the born screen.
        harness.login();

        harness.apply_next(vec![month(1, OTHER)]);
        let at_calendar = harness.sent_of::<ActivityBannerNotify>();
        let at_burst = burst_banners(&mut harness);

        assert!(at_calendar.is_empty());
        assert_eq!(at_burst.len(), 1);
    }
}
