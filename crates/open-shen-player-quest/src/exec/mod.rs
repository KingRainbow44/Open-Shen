//! Begin, finish and fail exec handlers, keyed by `QuestExecType`.

mod abyss_war;
pub mod co_op;
mod holy_soil;
mod items;
pub mod moon_blessing;
mod player;
mod quest;
mod records;
pub mod state;
pub(crate) mod trial;
mod world;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};

use metrics::counter;
use open_shen_ecs::prelude::*;
use open_shen_resources::{QuestExec, QuestExecType};
use open_shen_types::{MainQuestId, QuestId, Retcode, SceneId, Uid};
use tracing::{debug, warn};

use crate::content::world::scene::placed_point;
use crate::gate::handler::{ACTIVITY, EXPLORATION, Handlers, Needs, Provenance};
use crate::intent::ScenePoint;
use crate::reads::WorldReads;
use crate::{daily, giving, pages::bargain, story::coop, tables, vars};
use trial::mirror;
use world::{deferred, scene, vehicle};

pub(crate) use quest::{change_global_var, restart_parent};
pub(crate) use records::unlock_events_item_of;
#[cfg(test)]
pub(crate) use records::{set_glasses_chat_progress, set_notebook_value};
pub(crate) use trial::mirror::{begin_dungeon_loans, unlock_quest_team};
pub(crate) use trial::shooter_place::{cross_shooter_place, is_place_lock, rearm_shooter_places};
pub(crate) use trial::{clear_ended_trials, clear_ended_trials_on_login};
pub(crate) use world::deferred::{drop_held, run_held};
pub(crate) use world::request_game_time;

pub struct ExecCx<'w> {
    pub world: &'w mut World,
    pub player: Entity,
    pub uid: Uid,
    pub quest: QuestId,
    pub main: MainQuestId,
}

#[derive(Debug, thiserror::Error)]
pub enum ExecError {
    #[error("param {index} is {raw:?}, expected {want}")]
    BadParam {
        index: usize,
        raw: Box<str>,
        want: &'static str,
    },
    #[error("param {index} is missing")]
    MissingParam { index: usize },
    #[error("target refused: {0:?}")]
    Refused(Retcode),
}

/// A quest exec's params, read.
#[derive(Clone, Copy, Debug)]
pub struct ExecParams<'a>(&'a [Box<str>]);

impl<'a> ExecParams<'a> {
    pub fn of(exec: &'a QuestExec) -> Self {
        Self(&exec.params)
    }

    /// For params outside a `QuestExec`, such as a talk exec's.
    pub fn new(params: &'a [Box<str>]) -> Self {
        Self(params)
    }

    pub fn u32(&self, index: usize) -> Result<u32, ExecError> {
        self.integer(index, "an unsigned number")
    }

    pub fn i32(&self, index: usize) -> Result<i32, ExecError> {
        self.integer(index, "a signed number")
    }

    pub fn f32(&self, index: usize) -> Result<f32, ExecError> {
        let raw = self.raw(index)?;
        if raw.trim().is_empty() {
            return Ok(0.0);
        }

        raw.parse().map_err(|_| self.bad(index, "a decimal number"))
    }

    /// 0 or 1, nothing else.
    pub fn flag(&self, index: usize) -> Result<bool, ExecError> {
        match self.integer::<u8>(index, "0 or 1")? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(self.bad(index, "0 or 1")),
        }
    }

    /// A blank piece reads 0, a padded one is refused.
    pub fn list(&self, index: usize, separators: &[char]) -> Result<Vec<u32>, ExecError> {
        self.split(index, separators, false)
    }

    /// `list` of signed numbers.
    pub fn signed_list(&self, index: usize, separators: &[char]) -> Result<Vec<i32>, ExecError> {
        self.split(index, separators, false)
    }

    /// Which only the group execs pass.
    pub fn trimmed_list(&self, index: usize, separators: &[char]) -> Result<Vec<u32>, ExecError> {
        self.split(index, separators, true)
    }

    /// `"1,2;3"`, split on `outer`, then on commas.
    pub fn list_of_lists(&self, index: usize, outer: char) -> Result<Vec<Vec<u32>>, ExecError> {
        let numbers = |list: &str| list.split(',').map(number).collect::<Option<Vec<u32>>>();

        self.raw(index)?
            .split(outer)
            .map(|list| numbers(list).ok_or_else(|| self.bad(index, "lists of numbers")))
            .collect()
    }

    pub fn bad(&self, index: usize, want: &'static str) -> ExecError {
        let raw = self.0.get(index).cloned().unwrap_or_default();
        ExecError::BadParam { index, raw, want }
    }

    fn split<T: TryFrom<i64>>(
        &self,
        index: usize,
        separators: &[char],
        trim: bool,
    ) -> Result<Vec<T>, ExecError> {
        self.raw(index)?
            .split(separators)
            .map(|piece| if trim { piece.trim() } else { piece })
            .map(|piece| number(piece).ok_or_else(|| self.bad(index, "a list of numbers")))
            .collect()
    }

    fn raw(&self, index: usize) -> Result<&'a str, ExecError> {
        let raw = self.0.get(index).ok_or(ExecError::MissingParam { index })?;
        Ok(&**raw)
    }

    fn integer<T: TryFrom<i64>>(&self, index: usize, want: &'static str) -> Result<T, ExecError> {
        number(self.raw(index)?).ok_or_else(|| self.bad(index, want))
    }
}

/// A scene, then a dummy point of it by name or a placed one as 7.2 mostly writes it.
pub(crate) fn scene_point(
    world: &World,
    params: ExecParams,
    scene: usize,
    point: usize,
) -> Result<(SceneId, ScenePoint), ExecError> {
    let name = params.raw(point)?;
    let scene_id = SceneId(params.u32(scene)?);

    let point = match name.trim().strip_prefix('[') {
        Some(placed) => {
            if !tables(world).scene().scenes.contains(scene_id) {
                return Err(params.bad(scene, "a scene"));
            }
            let (pos, rot) =
                placed_point(placed).ok_or_else(|| params.bad(point, "a placed point"))?;

            ScenePoint::Placed { pos, rot }
        }
        None => {
            if (WorldReads::of(world).dummy_point)(world, scene_id, name).is_none() {
                return Err(params.bad(point, "a dummy point of the scene"));
            }
            ScenePoint::Named(Arc::from(name))
        }
    };

    Ok((scene_id, point))
}

/// Blank is 0, padding or a value that does not fit is refused.
fn number<T: TryFrom<i64>>(raw: &str) -> Option<T> {
    let wide = if raw.trim().is_empty() {
        0
    } else {
        raw.parse().ok()?
    };
    T::try_from(wide).ok()
}

pub struct ExecHandler {
    pub kind: QuestExecType,
    pub needs: Needs,
    pub provenance: Provenance,
    pub run: fn(&mut ExecCx, &QuestExec) -> Result<(), ExecError>,
}

const fn official(
    kind: QuestExecType,
    run: fn(&mut ExecCx, &QuestExec) -> Result<(), ExecError>,
) -> ExecHandler {
    ExecHandler {
        kind,
        needs: Needs::Core,
        provenance: Provenance::Official,
        run,
    }
}

/// An exec onto feature-activity's records.
///
/// Without that plugin its quests are blocked.
const fn activity(
    kind: QuestExecType,
    run: fn(&mut ExecCx, &QuestExec) -> Result<(), ExecError>,
) -> ExecHandler {
    ExecHandler {
        kind,
        needs: Needs::Plugin(ACTIVITY),
        provenance: Provenance::Official,
        run,
    }
}

const fn recovered(
    kind: QuestExecType,
    run: fn(&mut ExecCx, &QuestExec) -> Result<(), ExecError>,
) -> ExecHandler {
    ExecHandler {
        kind,
        needs: Needs::Core,
        provenance: Provenance::Recovered,
        run,
    }
}

/// Sorted by kind, the enum's declaration order, which a test keeps.
pub(crate) static EXECS: &[ExecHandler] = &[
    official(QuestExecType::DelPackItem, items::del_pack_item),
    official(QuestExecType::UnlockPoint, player::unlock_point),
    official(QuestExecType::UnlockArea, player::unlock_area),
    official(QuestExecType::UnlockForce, player::unlock_force),
    official(QuestExecType::LockForce, player::lock_force),
    official(
        QuestExecType::ChangeAvatarElemet,
        player::change_avatar_elemet,
    ),
    official(
        QuestExecType::RefreshGroupMonster,
        world::refresh_group_monster,
    ),
    official(QuestExecType::SetIsFlyable, player::set_is_flyable),
    official(
        QuestExecType::SetIsWeatherLocked,
        player::set_is_weather_locked,
    ),
    official(
        QuestExecType::SetIsGameTimeLocked,
        player::set_is_game_time_locked,
    ),
    official(
        QuestExecType::SetIsTransferable,
        player::set_is_transferable,
    ),
    official(QuestExecType::GrantTrialAvatar, trial::grant_trial_avatar),
    official(QuestExecType::OpenBored, records::open_bored),
    official(QuestExecType::RollbackQuest, quest::rollback_quest),
    official(QuestExecType::NotifyGroupLua, world::notify_group_lua),
    official(QuestExecType::SetOpenState, player::set_open_state),
    official(QuestExecType::LockPoint, player::lock_point),
    official(QuestExecType::DelPackItemBatch, items::del_pack_item_batch),
    official(QuestExecType::RefreshGroupSuite, world::refresh_group_suite),
    official(QuestExecType::RemoveTrialAvatar, trial::remove_trial_avatar),
    official(QuestExecType::SetGameTime, world::set_game_time),
    official(QuestExecType::SetWeatherGadget, world::set_weather_gadget),
    official(QuestExecType::AddQuestProgress, quest::add_quest_progress),
    official(QuestExecType::NotifyDailyTask, daily::notify_daily_task),
    official(
        QuestExecType::CreatePatternGroup,
        world::create_pattern_group,
    ),
    official(
        QuestExecType::RemovePatternGroup,
        world::remove_pattern_group,
    ),
    official(
        QuestExecType::RefreshGroupSuiteRandom,
        world::refresh_group_suite_random,
    ),
    official(QuestExecType::ActiveItemGiving, giving::active_item_giving),
    official(
        QuestExecType::DelAllSpecificPackItem,
        items::del_all_specific_pack_item,
    ),
    official(
        QuestExecType::RollbackParentQuest,
        quest::rollback_parent_quest,
    ),
    official(QuestExecType::LockAvatarTeam, trial::lock_avatar_team),
    official(QuestExecType::UnlockAvatarTeam, trial::unlock_avatar_team),
    official(
        QuestExecType::UpdateParentQuestRewardIndex,
        quest::update_parent_quest_reward_index,
    ),
    official(QuestExecType::SetDailyTaskVar, daily::set_daily_task_var),
    official(QuestExecType::IncDailyTaskVar, daily::inc_daily_task_var),
    official(QuestExecType::DecDailyTaskVar, daily::dec_daily_task_var),
    activity(
        QuestExecType::ActiveActivityCondState,
        player::active_activity_cond_state,
    ),
    activity(
        QuestExecType::InactiveActivityCondState,
        player::inactive_activity_cond_state,
    ),
    official(
        QuestExecType::AddCurAvatarEnergy,
        world::add_cur_avatar_energy,
    ),
    official(QuestExecType::StartBargain, bargain::start_bargain),
    official(QuestExecType::StopBargain, bargain::stop_bargain),
    official(
        QuestExecType::SetQuestGlobalVar,
        quest::set_quest_global_var,
    ),
    official(
        QuestExecType::IncQuestGlobalVar,
        quest::inc_quest_global_var,
    ),
    official(
        QuestExecType::DecQuestGlobalVar,
        quest::dec_quest_global_var,
    ),
    official(
        QuestExecType::RegisterDynamicGroup,
        world::register_dynamic_group,
    ),
    official(
        QuestExecType::UnregisterDynamicGroup,
        world::unregister_dynamic_group,
    ),
    official(QuestExecType::SetQuestVar, quest::set_quest_var),
    official(QuestExecType::IncQuestVar, quest::inc_quest_var),
    official(QuestExecType::DecQuestVar, quest::dec_quest_var),
    official(QuestExecType::RandomQuestVar, quest::random_quest_var),
    official(QuestExecType::ReloadSceneTag, world::reload_scene_tag),
    official(
        QuestExecType::RegisterDynamicGroupOnly,
        world::register_dynamic_group_only,
    ),
    official(QuestExecType::ChangeSkillDepot, player::change_skill_depot),
    official(QuestExecType::AddSceneTag, world::add_scene_tag),
    official(QuestExecType::DelSceneTag, world::del_scene_tag),
    official(QuestExecType::InitTimeVar, vars::time::init_time_var),
    official(QuestExecType::ClearTimeVar, vars::time::clear_time_var),
    official(QuestExecType::ModifyClimateArea, world::modify_climate_area),
    official(
        QuestExecType::GrantTrialAvatarAndLockTeam,
        trial::grant_trial_avatar_and_lock_team,
    ),
    official(
        QuestExecType::ChangeMapAreaState,
        player::change_map_area_state,
    ),
    official(
        QuestExecType::DeactiveItemGiving,
        giving::deactive_item_giving,
    ),
    official(
        QuestExecType::ChangeSceneLevelTag,
        world::change_scene_level_tag,
    ),
    official(
        QuestExecType::UnlockPlayerWorldScene,
        player::unlock_player_world_scene,
    ),
    official(
        QuestExecType::LockPlayerWorldScene,
        player::lock_player_world_scene,
    ),
    official(QuestExecType::FailMaincoop, coop::fail_maincoop),
    official(QuestExecType::ModifyWeatherArea, world::modify_weather_area),
    ExecHandler {
        kind: QuestExecType::ModifyAranaraCollectionState,
        needs: Needs::Plugin(EXPLORATION),
        provenance: Provenance::Official,
        run: player::modify_aranara_collection_state,
    },
    official(
        QuestExecType::GrantTrialAvatarBatchAndLockTeam,
        trial::grant_trial_avatar_batch_and_lock_team,
    ),
    official(
        QuestExecType::RefreshWorldQuestFlowGroupSuite,
        world::refresh_world_quest_flow_group_suite,
    ),
    official(QuestExecType::HideScenePoint, player::hide_scene_point),
    official(QuestExecType::UnhideScenePoint, player::unhide_scene_point),
    official(
        QuestExecType::RefreshWorldQuestFlowGroupSuiteBuiltin,
        world::refresh_world_quest_flow_group_suite_builtin,
    ),
    official(
        QuestExecType::RandomClosedQuestVar,
        quest::random_closed_quest_var,
    ),
    official(
        QuestExecType::OptionalRevivalTeam,
        world::optional_revival_team,
    ),
    recovered(QuestExecType::LockAvatarTeamV2, trial::lock_avatar_team_v2),
    recovered(QuestExecType::UnlockAvatarTeamV2, trial::unlock_avatar_team),
    recovered(
        QuestExecType::GrantTrialAvatarBatchAndLockTeamV2,
        trial::grant_trial_avatar_batch_and_lock_team_v2,
    ),
    recovered(
        QuestExecType::GrantTrialAvatarAndLockTeamV2,
        trial::grant_trial_avatar_and_lock_team_v2,
    ),
    recovered(
        QuestExecType::SetIsGameTimeLockedV2,
        player::set_is_game_time_locked,
    ),
    recovered(QuestExecType::ClearVehicle, vehicle::clear_vehicle),
    recovered(
        QuestExecType::ShowMapLayerGroup,
        player::show_map_layer_group,
    ),
    recovered(
        QuestExecType::SetMapLayerUnlockState,
        player::set_map_layer_unlock_state,
    ),
    recovered(QuestExecType::SetIsDiveable, player::set_is_diveable),
    recovered(QuestExecType::UnlockEventsItem, records::unlock_events_item),
    recovered(
        QuestExecType::LockMirrorAvatarTeam,
        mirror::lock_mirror_avatar_team,
    ),
    recovered(
        QuestExecType::UnlockMirrorAvatarTeam,
        mirror::unlock_mirror_avatar_team,
    ),
    recovered(
        QuestExecType::ClearQuestCheckData,
        records::clear_quest_check_data,
    ),
    recovered(
        QuestExecType::InheritFinishedParentQuestSceneTempResource,
        scene::inherit_finished_parent_quest_scene_temp_resource,
    ),
    recovered(QuestExecType::DelSceneTempRes, scene::del_scene_temp_res),
    recovered(QuestExecType::EnterVehicle, vehicle::enter_vehicle),
    recovered(QuestExecType::ExitVehicle, vehicle::exit_vehicle),
    recovered(
        QuestExecType::ClearFeatureTagVehicle,
        vehicle::clear_feature_tag_vehicle,
    ),
    recovered(
        QuestExecType::UniqueRandomQuestVar,
        quest::unique_random_quest_var,
    ),
    recovered(
        QuestExecType::SetAbyssWarLevelState,
        abyss_war::set_abyss_war_level_state,
    ),
    recovered(
        QuestExecType::SetAbyssWarLimitRegionState,
        abyss_war::set_abyss_war_limit_region_state,
    ),
    recovered(
        QuestExecType::FinishAbyssWarAccountPerformance,
        abyss_war::finish_abyss_war_account_performance,
    ),
    recovered(
        QuestExecType::ClearAbyssWarData,
        abyss_war::clear_abyss_war_data,
    ),
    recovered(QuestExecType::BatchSetQuestVar, quest::batch_set_quest_var),
    recovered(
        QuestExecType::ActivatePersistentDungeonScene,
        scene::activate_persistent_dungeon_scene,
    ),
    recovered(
        QuestExecType::ClearPersistentDungeonScene,
        scene::clear_persistent_dungeon_scene,
    ),
    recovered(QuestExecType::CreateVehicle, vehicle::create_vehicle),
    recovered(
        QuestExecType::AddAbyssWarAccountData,
        abyss_war::add_abyss_war_account_data,
    ),
    recovered(QuestExecType::SetOpenStateV2, player::set_open_state_v2),
    recovered(
        QuestExecType::ActiveDamseletteFreeMoonPhase,
        moon_blessing::active_damselette_free_moon_phase,
    ),
    recovered(
        QuestExecType::ChangeCurrentAvatar,
        records::change_current_avatar,
    ),
    recovered(QuestExecType::ActivateScenery, scene::activate_scenery),
    recovered(
        QuestExecType::ChangeAvatarCostume,
        player::change_avatar_costume,
    ),
    recovered(
        QuestExecType::BatchSetOpenState,
        player::batch_set_open_state,
    ),
    recovered(QuestExecType::UnlockSceneMp, co_op::unlock_scene_mp),
    recovered(
        QuestExecType::ModifyDungeonExitPoint,
        deferred::modify_dungeon_exit_point,
    ),
    recovered(QuestExecType::SetSceneVar, scene::set_scene_var),
    recovered(
        QuestExecType::SetTpsGlassesChatProgress,
        records::set_glasses_chat_progress,
    ),
    recovered(QuestExecType::UnlockTpsAvatar, mirror::unlock_tps_avatar),
    recovered(
        QuestExecType::LockDungeonMirrorAvatarTeam,
        mirror::lock_dungeon_mirror_avatar_team,
    ),
    recovered(
        QuestExecType::UnlockDungeonMirrorAvatarTeam,
        mirror::unlock_dungeon_mirror_avatar_team,
    ),
    recovered(
        QuestExecType::SetWorkerNotebookDataValue,
        records::set_notebook_value,
    ),
    recovered(QuestExecType::BeginHolySoil, holy_soil::begin_holy_soil),
    recovered(QuestExecType::FinishHolySoil, holy_soil::finish_holy_soil),
    recovered(
        QuestExecType::ChangePlayerTrainFigureSgv,
        records::change_player_train_figure,
    ),
    recovered(
        QuestExecType::DeferredDungeonRefreshGroupSuite,
        deferred::deferred_dungeon_refresh_group_suite,
    ),
    recovered(
        QuestExecType::DeferredDungeonModifyWeatherArea,
        deferred::deferred_dungeon_modify_weather_area,
    ),
    recovered(
        QuestExecType::EnableHolySoilMapRegion,
        holy_soil::enable_holy_soil_map_region,
    ),
    recovered(
        QuestExecType::DisableHolySoilMapRegion,
        holy_soil::disable_holy_soil_map_region,
    ),
    recovered(
        QuestExecType::DeferredDungeonNotifyGroupLua,
        deferred::deferred_dungeon_notify_group_lua,
    ),
    recovered(
        QuestExecType::DeferredDungeonAddSceneTag,
        deferred::deferred_dungeon_add_scene_tag,
    ),
    recovered(
        QuestExecType::DeferredDungeonDelSceneTag,
        deferred::deferred_dungeon_del_scene_tag,
    ),
    recovered(QuestExecType::ChangeSceneTag, world::change_scene_tag),
    recovered(
        QuestExecType::BatchChangeMapArea,
        player::batch_change_map_area,
    ),
];

/// One per process: the game's world preset clones it into every world, so all share one table.
#[derive(Resource, Clone, Debug, Default)]
pub struct QuestExecFailures(Arc<Mutex<BTreeMap<(MainQuestId, QuestExecType), u64>>>);

impl QuestExecFailures {
    pub fn record(&self, main: MainQuestId, kind: QuestExecType) {
        let mut counts = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        *counts.entry((main, kind)).or_default() += 1;
    }

    pub fn snapshot(&self) -> BTreeMap<(MainQuestId, QuestExecType), u64> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

pub fn exec_handler(kind: QuestExecType) -> Option<&'static ExecHandler> {
    Handlers::BUILT.exec(kind)
}

/// Runs in data order.
///
/// If an exec fails, it is warned.
pub(crate) fn run_execs(
    world: &mut World,
    player: Entity,
    quest: QuestId,
    main: MainQuestId,
    execs: &[QuestExec],
) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };

    let handlers = Handlers::of(world);

    for (index, exec) in execs.iter().enumerate() {
        let Some(handler) = exec.kind.known().and_then(|kind| handlers.exec(kind)) else {
            debug!(
                "quest {quest}: exec {index} {:?} has no handler, skipped",
                exec.kind
            );
            continue;
        };

        let mut cx = ExecCx { world, player, uid, quest, main };

        if let Err(error) = (handler.run)(&mut cx, exec) {
            warn!(
                "quest {quest}: exec {index} {:?} failed: {error}",
                handler.kind
            );
            count_failure(world, main, handler.kind);
        }
    }
}

/// Quest ids stay out of the metric labels so their number stays bounded.
fn count_failure(world: &World, main: MainQuestId, kind: QuestExecType) {
    if let Some(failures) = world.get_resource::<QuestExecFailures>() {
        failures.record(main, kind);
    }
    counter!("open_shen_game_quest_exec_failures_total", "exec" => kind.excel_name()).increment(1);
}

#[cfg(test)]
mod tests {
    use open_shen_resources::TypeName;

    use super::*;
    use crate::gate::handler::is_sorted_without_repeats;

    #[derive(Resource, Default)]
    struct Ran(Vec<Box<str>>);

    fn record(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
        let param = exec.params[0].clone();
        if &*param == "bad" {
            return Err(ExecError::BadParam { index: 0, raw: param, want: "a number" });
        }

        cx.world.resource_mut::<Ran>().0.push(param);

        Ok(())
    }

    static TEST_EXECS: &[ExecHandler] = &[ExecHandler {
        kind: QuestExecType::SetQuestVar,
        needs: Needs::Core,
        provenance: Provenance::Official,
        run: record,
    }];

    fn exec(kind: TypeName<QuestExecType>, param: &str) -> QuestExec {
        QuestExec { kind, params: vec![param.into()] }
    }

    fn params(raw: &[&str]) -> QuestExec {
        QuestExec {
            kind: TypeName::Known(QuestExecType::SetQuestVar),
            params: raw.iter().map(|param| (*param).into()).collect(),
        }
    }

    #[test]
    fn params_read_a_blank_one_as_zero_and_refuse_padding() {
        let exec = params(&["7", "  ", "-3", "14.5", "4294967295", " 144", "1.5 "]);
        let read = ExecParams::of(&exec);

        assert_eq!(read.u32(0).unwrap(), 7);
        assert_eq!(read.u32(1).unwrap(), 0);
        assert_eq!(read.i32(2).unwrap(), -3);
        assert_eq!(read.f32(3).unwrap(), 14.5);
        assert_eq!(read.u32(4).unwrap(), u32::MAX);
        assert_eq!(read.f32(1).unwrap(), 0.0);
        assert!(!read.flag(1).unwrap());
        assert!(matches!(
            read.u32(5),
            Err(ExecError::BadParam { index: 5, .. })
        ));
        assert!(matches!(
            read.f32(6),
            Err(ExecError::BadParam { index: 6, .. })
        ));
    }

    #[test]
    fn a_bad_or_missing_param_names_its_index() {
        let exec = params(&["1", "-3", "2x", "4294967296"]);
        let read = ExecParams::of(&exec);

        assert!(matches!(
            read.u32(1),
            Err(ExecError::BadParam { index: 1, .. })
        ));
        assert!(matches!(
            read.i32(2),
            Err(ExecError::BadParam { index: 2, .. })
        ));
        assert!(matches!(
            read.u32(3),
            Err(ExecError::BadParam { index: 3, .. })
        ));
        assert!(matches!(
            read.u32(4),
            Err(ExecError::MissingParam { index: 4 })
        ));
        assert!(matches!(
            read.list(4, &[',']),
            Err(ExecError::MissingParam { index: 4 })
        ));
    }

    #[test]
    fn a_flag_takes_only_0_or_1() {
        let exec = params(&["0", "1", "2", ""]);
        let read = ExecParams::of(&exec);

        assert!(!read.flag(0).unwrap());
        assert!(read.flag(1).unwrap());
        assert!(matches!(
            read.flag(2),
            Err(ExecError::BadParam { index: 2, .. })
        ));
        assert!(!read.flag(3).unwrap());
    }

    #[test]
    fn a_list_splits_on_every_separator() {
        let exec = params(&[
            "133004058,2;133004059,3",
            "100515:1,100520:2",
            "4,,9",
            "1,x",
        ]);
        let read = ExecParams::of(&exec);

        assert_eq!(
            read.list(0, &[',', ';']).unwrap(),
            [133004058, 2, 133004059, 3]
        );
        assert_eq!(read.list(1, &[',', ':']).unwrap(), [100515, 1, 100520, 2]);
        assert_eq!(read.list(2, &[',']).unwrap(), [4, 0, 9]);
        assert!(matches!(
            read.list(3, &[',']),
            Err(ExecError::BadParam { index: 3, .. })
        ));
    }

    #[test]
    fn params_read_from_a_bare_slice_as_from_an_exec() {
        let raw: Vec<Box<str>> = vec!["7".into(), "".into()];
        let read = ExecParams::new(&raw);

        assert_eq!(read.u32(0).unwrap(), 7);
        assert_eq!(read.u32(1).unwrap(), 0);
        assert!(matches!(
            read.u32(2),
            Err(ExecError::MissingParam { index: 2 })
        ));
    }

    #[test]
    fn only_a_trimmed_list_accepts_padded_pieces() {
        let exec = params(&[" 4 , 9 "]);
        let read = ExecParams::of(&exec);

        assert_eq!(read.trimmed_list(0, &[',']).unwrap(), [4, 9]);
        assert!(matches!(
            read.list(0, &[',']),
            Err(ExecError::BadParam { index: 0, .. })
        ));
    }

    #[test]
    fn the_exec_table_is_sorted_by_kind_without_repeats() {
        assert!(is_sorted_without_repeats(EXECS, |handler| handler.kind));
    }

    #[test]
    fn execs_run_in_data_order_past_failing_and_unsupported_ones() {
        let mut world = World::new();
        world.init_resource::<Ran>();
        let player = world.spawn(PlayerUid(Uid(10001))).id();
        let set = TypeName::Known(QuestExecType::SetQuestVar);
        let execs = [
            exec(set.clone(), "1"),
            exec(set.clone(), "bad"),
            exec(TypeName::Known(QuestExecType::RollbackQuest), "9"),
            exec(
                TypeName::Unknown("QUEST_EXEC_FROM_A_LATER_CLIENT".into()),
                "9",
            ),
            exec(set, "2"),
        ];

        world.insert_resource(Handlers { execs: TEST_EXECS, ..Handlers::BUILT });
        run_execs(&mut world, player, QuestId(35100), MainQuestId(351), &execs);

        let ran: Vec<&str> = world.resource::<Ran>().0.iter().map(|p| &**p).collect();
        assert_eq!(ran, ["1", "2"]);
    }

    #[test]
    fn a_failing_exec_is_counted_per_main_quest_and_type() {
        let mut world = World::new();
        world.init_resource::<Ran>();
        world.init_resource::<QuestExecFailures>();
        let player = world.spawn(PlayerUid(Uid(10001))).id();
        let set = TypeName::Known(QuestExecType::SetQuestVar);
        let execs = [
            exec(set.clone(), "bad"),
            exec(set.clone(), "1"),
            exec(set, "bad"),
        ];
        world.insert_resource(Handlers { execs: TEST_EXECS, ..Handlers::BUILT });

        run_execs(&mut world, player, QuestId(35100), MainQuestId(351), &execs);
        run_execs(
            &mut world,
            player,
            QuestId(35200),
            MainQuestId(352),
            &execs[..1],
        );

        let counts = world.resource::<QuestExecFailures>().snapshot();
        let expected = BTreeMap::from([
            ((MainQuestId(351), QuestExecType::SetQuestVar), 2),
            ((MainQuestId(352), QuestExecType::SetQuestVar), 1),
        ]);
        assert_eq!(counts, expected);
    }

    #[test]
    fn clones_of_quest_exec_failures_record_into_one_table() {
        let failures = QuestExecFailures::default();
        let clone = failures.clone();

        clone.record(MainQuestId(351), QuestExecType::RollbackQuest);
        failures.record(MainQuestId(351), QuestExecType::RollbackQuest);

        let key = (MainQuestId(351), QuestExecType::RollbackQuest);
        assert_eq!(failures.snapshot(), BTreeMap::from([(key, 2)]));
    }
}
