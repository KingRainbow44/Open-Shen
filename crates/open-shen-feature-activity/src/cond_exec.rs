//! Cond meet and expire execs: official `BaseActivity::execAction` and `refreshAction`.

use std::collections::BTreeSet;
use std::sync::Mutex;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::DailyRules;
use open_shen_player_core::intent::{MailContent, MailImportance, OutgoingMail, SendMail};
use open_shen_player_core::scene_progress::{lock_point, unlock_point};
use open_shen_player_quest::intent::{AreaState, GroupUnload, SetSceneTag, SetWeatherArea, TagOp};
use open_shen_player_quest::{AcceptSource, api};
use open_shen_proto::game::ActionReasonType;
use open_shen_resources::{ActivityCondExec, ActivityCondRow, NewActivityActionType, TypeName};
use open_shen_types::{GroupId, ItemLimitType, MainQuestId, PointId, QuestId, SceneId, Uid};
use tracing::{debug, warn};

use crate::MAIN_WORLD_SCENE;
use crate::aster::{self, AsterExec};
use crate::bartender::{self, BartenderExec};
use crate::coin_collect;
use crate::electrohercules;
use crate::fleur_fair::{self, FleurFairExec};
use crate::fungus_fighter;
use crate::gacha_activity;
use crate::gear;
use crate::graven_innocence::{self, GravenExec};
use crate::group_bundle;
use crate::ids::{ActivityCondId, ActivityId};
use crate::info::send_info;
use crate::irodori;
use crate::kind::kind_of;
use crate::mp_play::{self, MpPlayChange, ScenePlayChange, ToggleMpPlay};
use crate::record::{Activities, CondState};
use crate::region_search;
use crate::rogue_diary;
use crate::roguelike;
use crate::sale::{self, SaleChange};
use crate::score;
use crate::spice;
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
        CondAction::Nothing => debug!("activity {activity:?}: a group exec official only logs"),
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

/// Official `SEND_MAIL`: once per record, the schedule's end as `getStrByTime` writes it.
fn send_notify_mail(
    world: &mut World,
    uid: Uid,
    player: Entity,
    activity: ActivityId,
    config_id: u32,
) {
    let timezone = world.resource::<DailyRules>().timezone;
    let Some(mut activities) = world.get_mut::<Activities>(player) else {
        return;
    };
    let Some(record) = activities.records.get_mut(&activity) else {
        return;
    };
    if record.notify_mail_sent {
        debug!("activity {activity:?}: notify mail {config_id} already sent this schedule");
        return;
    }

    record.notify_mail_sent = true;
    let end = timezone.wall_clock_text(record.end);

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
        item_limit: ItemLimitType::ACTIVITY_CONDITION_MAIL_REWARD,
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
    use open_shen_proto::game::ActivityInfoNotify;
    use open_shen_resources::{
        ActivityCondDefaultState, NewActivityActionType as Action, TypeName,
    };
    use open_shen_types::UnixMillis;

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
        ];
        for (exec, expected) in checks {
            assert_eq!(parse(&exec), Ok(expected), "{exec:?}");
        }
    }

    #[test]
    fn an_exec_the_base_cannot_run_or_read_is_refused() {
        let refusals = [
            (
                unknown(
                    "NEW_ACTIVITY_ACTION_MODIFY_ACTIVITY_COND_DEFAULT",
                    &["1", "否"],
                ),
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
        let mut harness = Harness::open(OTHER);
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
}
