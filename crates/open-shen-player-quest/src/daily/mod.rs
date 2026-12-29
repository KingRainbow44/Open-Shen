//! Daily commissions: refresh, progress, rewards and vars.

mod attendance;
mod refresh;

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::{DailyRules, boundaries_crossed};
use open_shen_player_core::basic::open_state::OpenStateId;
use open_shen_player_core::basic::props::{is_open as is_state_open, level};
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
use open_shen_player_core::item::{ActionReason, Currency, check_grant, grant, roll_drop};
use open_shen_player_core::scene_progress::is_point_unlocked;
use open_shen_player_core::team::facts::WorldFacts;
use open_shen_proto::game::{self as wire, ActionReasonType};
use open_shen_resources::{
    DailyFinishType, DailyTaskAction, DailyTaskActionType, DailyTaskCondType,
    DailyTaskConditionType, DailyTaskPoolRow, DailyTaskRow, DailyTaskSatisfiedCond,
    DailyTaskTables, DailyTaskType, MainQuestType, QuestCond, QuestCondType, QuestExec,
    ResourcePack, Table, TalkExec, drop,
};
use open_shen_types::{
    ConfigId, DropId, GadgetId, GroupId, ItemCount, ItemLimitType, MonsterId, PointId, QuestId,
    Retcode, RewardId, SceneId, TalkId, Uid, UnixMillis,
};
use tracing::{debug, warn};

use crate::api::{is_quest_finished, state};
use crate::cond::CondCx;
use crate::event::{DailyTaskFinished, DailyTaskVarChanged, ParentQuestStateChanged, TalkFinished};
use crate::exec::{ExecCx, ExecError, ExecParams};
use crate::intent::{RegisterDailyTaskGroups, UnregisterDailyTaskGroups};
use crate::lifecycle::start_all;
use crate::notify::{Refreshing, audience, uid};
use crate::ops::{QuestOp, push};
use crate::reads::{ACHIEVEMENT_UNFINISHED, WorldReads};
use crate::state::{ParentQuestState, QuestState};
use crate::tables;
use crate::talk::TalkCx;
use crate::trigger::accept_by_cond;
use crate::vars::quest_global_var;

pub(crate) use attendance::Attendance;
use attendance::Rules;
pub use attendance::{ChestTier, PointSource};
use refresh::{
    CommonPool, GenerateInput, Generated, RELATED_TAG_PROB_SCALE, conds_hold, cycle_spent,
    generate, open_cities,
};

const DAILY_TASK_PARAM: &str = "CONST_VALUE_DAILY_TASK_PARAM";
const DAILY_TASK_PARAM2: &str = "CONST_VALUE_DAILY_TASK_PARAM2";
const OPEN_CUSTOM_POOL: &str = "CONST_VALUE_DAILY_TASK_OPEN_CUSTOM_POOL";
const RELATED_TAG_PROB: &str = "CONST_VALUE_DAILY_TASK_RELATED_TAG_EFFECT_PROB";
/// A finished task's monsters stay this long for the loot.
const UNREGISTER_DELAY: Duration = Duration::from_secs(1800);
/// The 7.2 client opens the encounter point page on either of these.
const ATTENDANCE_OPEN_STATES: [OpenStateId; 2] = [OpenStateId(4104), OpenStateId(4105)];
/// The `DailyTaskRewardExcelConfigData` row most commissions carry, which the client names none of.
const ATTENDANCE_REWARD: u32 = 2;
/// 7.2's `ACTION_REASON_DAILY_ATTENDANCE`, which the base schema lacks.
const DAILY_ATTENDANCE: ActionReasonType = ActionReasonType(116);

#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct DailyTasks {
    pub(crate) tasks: BTreeMap<u32, DailyTask>,
    /// Task id to its vars, kept across refreshes.
    pub(crate) vars: BTreeMap<u32, Vec<i32>>,
    /// Set only by a refresh that issued a task, so an empty one retries.
    pub(crate) last_refresh: UnixMillis,
    pub(crate) refresh_times: u32,
    pub(crate) total_reward_num: u32,
    pub(crate) score_level: u32,
    pub(crate) score_taken: bool,
    pub(crate) finished_num: u32,
    pub(crate) filter_city: u32,
    pub(crate) random_city: u32,
    pub(crate) attendance: Attendance,
    /// Issued on a later refresh once room and tags allow.
    pub(crate) sure_pool: BTreeSet<u32>,
    /// The front is drawn from, then dropped, each refresh.
    pub(crate) possible_pools: VecDeque<BTreeSet<u32>>,
    /// Finishes per quest task since its pool last reset.
    pub(crate) cycle_counts: BTreeMap<u32, u32>,
}

impl DailyTasks {
    /// Today's finished commissions and claimed encounter stages, which the client counts as one.
    fn day_rewards(&self) -> u32 {
        self.finished_num + self.attendance.taken
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct DailyTask {
    pub progress: u32,
    pub finished: bool,
    /// The band of the player's level when the task was issued.
    pub drop_id: DropId,
    pub preview_reward_id: RewardId,
}

/// Runtime only: finished scene tasks whose groups wait for `UNREGISTER_DELAY`.
#[derive(Component, Debug, Default)]
pub(crate) struct PendingUnregister(BTreeMap<u32, TimerId>);

/// A world event a scene task may count, routed by the seam to the world owner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DailyEvent {
    Monster {
        monster_id: MonsterId,
        config_id: ConfigId,
        group_id: GroupId,
    },
    Gadget {
        gadget_id: GadgetId,
        config_id: ConfigId,
        group_id: GroupId,
    },
    Chest {
        config_id: ConfigId,
        group_id: GroupId,
    },
    /// A successful challenge only.
    Challenge {
        challenge_id: u32,
        group_id: GroupId,
    },
}

/// Whether a refresh tells the client.
///
/// The `Login` one leaves it to the burst.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tell {
    Client,
    Nobody,
}

/// `CONST_VALUE_DAILY_TASK_PARAM` slots 0 to 4, `PARAM2` slot 0, custom pools and tag probability.
struct DailyConsts {
    count: usize,
    finish_num: u32,
    reward_talk: TalkId,
    reward_max: u32,
    possible_pool_num: u32,
    var_num: u32,
    custom: Vec<Vec<u32>>,
    related_tag_prob: u32,
}

impl DailyConsts {
    fn of(data: &ResourcePack) -> Self {
        let consts = &data.item().const_values;
        let param = |slot| consts.u32_at(DAILY_TASK_PARAM, slot).unwrap_or(0);
        let custom = consts.get(OPEN_CUSTOM_POOL).unwrap_or_default();
        let lists = custom.iter().filter(|slot| !slot.is_empty());

        Self {
            count: param(0) as usize,
            finish_num: param(1),
            reward_talk: TalkId(param(2)),
            reward_max: param(3),
            possible_pool_num: param(4),
            var_num: consts.u32(DAILY_TASK_PARAM2).unwrap_or(0),
            custom: lists.map(|slot| split_ids(slot)).collect(),
            related_tag_prob: scaled_prob(consts.get(RELATED_TAG_PROB)),
        }
    }
}

/// `["0.15"]` as 1500 of `RELATED_TAG_PROB_SCALE`.
///
/// Absent or not a number is 0.
fn scaled_prob(slots: Option<&[String]>) -> u32 {
    let prob: f64 = slots
        .and_then(|slots| slots.first())
        .and_then(|slot| slot.trim().parse().ok())
        .unwrap_or(0.0);
    (prob.clamp(0.0, 1.0) * f64::from(RELATED_TAG_PROB_SCALE)).round() as u32
}

/// Splits `"10106,10107,10204,21700"` into ids, dropping a piece that is not a number.
fn split_ids(slot: &str) -> Vec<u32> {
    slot.split(',')
        .filter_map(|piece| piece.trim().parse().ok())
        .collect()
}

/// `false` when a refresh already ran today, which a guest does too.
pub(crate) fn try_refresh(world: &mut World, player: Entity, tell: Tell) -> bool {
    let Some(last) = world
        .get::<DailyTasks>(player)
        .map(|tasks| tasks.last_refresh)
    else {
        return false;
    };

    let now = world.resource::<WallClock>().now();
    let rules = world
        .get_resource::<DailyRules>()
        .copied()
        .unwrap_or_default();
    if last != UnixMillis(0) && boundaries_crossed(last, now, rules) == 0 {
        return false;
    }

    do_refresh(world, player, now, tell);

    true
}

/// The clear runs whether or not a city is open.
fn do_refresh(world: &mut World, player: Entity, now: UnixMillis, tell: Tell) {
    clear(world, player);
    if !is_open(world, player) {
        return;
    }

    let issued = generate_tasks(world, player);
    if !issued {
        debug!("{player}: no daily task generated");
        return;
    }

    if let Some(mut tasks) = world.get_mut::<DailyTasks>(player) {
        tasks.last_refresh = now;
        tasks.refresh_times += 1;
    }

    start(world, player);

    if tell == Tell::Client {
        broadcast(world, player);
    }
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum SetTasksError {
    #[error("no daily task {0}")]
    Unknown(u32),
    #[error("commissions are the world owner's and the player is a guest")]
    NotOwnWorld,
}

/// The console's `dailytask set`: `DAILYTASK CLEAR`, then `ADD` of each id.
pub fn set_by_gm(world: &mut World, player: Entity, ids: &[u32]) -> Result<(), SetTasksError> {
    if !is_owner(world, player) {
        return Err(SetTasksError::NotOwnWorld);
    }

    let data = tables(world);
    let player_level = level(world, player);
    let held = gm_tasks(&data.quest().daily, ids, player_level)?;

    clear(world, player);

    let now = world.resource::<WallClock>().now();
    if let Some(mut tasks) = world.get_mut::<DailyTasks>(player) {
        tasks.tasks = held;
        tasks.score_taken = false;
        // `CLEAR` zeroes it, so the next login would draw a new day over these.
        tasks.last_refresh = now;
    }

    start(world, player);
    broadcast(world, player);

    Ok(())
}

/// The tasks with their level band's rewards.
///
/// `Err` names the first id with no row.
fn gm_tasks(
    daily: &DailyTaskTables,
    ids: &[u32],
    player_level: u32,
) -> Result<BTreeMap<u32, DailyTask>, SetTasksError> {
    let mut held = BTreeMap::new();
    for &id in ids {
        if !daily.tasks.contains(id) {
            return Err(SetTasksError::Unknown(id));
        }
        held.insert(id, issued(daily, id, player_level));
    }

    Ok(held)
}

/// A fresh `DailyTaskInfo`: no progress, the reward of the player's level band.
fn issued(daily: &DailyTaskTables, id: u32, player_level: u32) -> DailyTask {
    let reward = daily.task_reward(id, player_level).unwrap_or_default();
    DailyTask {
        drop_id: reward.drop_id,
        preview_reward_id: reward.preview_reward_id,
        ..DailyTask::default()
    }
}

/// A guest's commissions belong to their own world, not to this one.
fn is_owner(world: &World, player: Entity) -> bool {
    uid(world, player) == Some(world.resource::<WorldOwner>().uid)
}

/// Scene groups go, quest tasks' parents are cancelled, vars stay.
///
/// `score_taken` stays too: a day that issues nothing clears at every claim.
fn clear(world: &mut World, player: Entity) {
    let player_level = level(world, player);
    let Some(mut tasks) = world.get_mut::<DailyTasks>(player) else {
        return;
    };

    let old = std::mem::take(&mut tasks.tasks);
    // Claimed stages open the last reward on a day with no commission too.
    tasks.score_level = player_level;
    tasks.finished_num = 0;
    tasks.random_city = 0;

    let data = tables(world);
    for id in old.keys() {
        let Some(row) = data.quest().daily.tasks.get(*id) else {
            continue;
        };
        match row.task_type {
            DailyTaskType::Scene => unregister_groups(world, player, row),
            DailyTaskType::Quest => cancel_quest_task(world, player, row),
        }
    }

    let pending = world
        .get_mut::<PendingUnregister>(player)
        .map(|mut pending| std::mem::take(&mut pending.0));

    for timer in pending.unwrap_or_default().into_values() {
        cancel(world, timer);
    }
}

fn cancel_quest_task(world: &mut World, player: Entity, row: &DailyTaskRow) {
    let data = tables(world);
    let Some(main) = data.quest().subs.get(row.quest_id).map(|sub| sub.main) else {
        return;
    };
    push(world, player, QuestOp::CancelParent { main });
}

/// Some city's open quest is finished.
fn is_open(world: &World, player: Entity) -> bool {
    let data = tables(world);
    let cities = &data.quest().daily.cities;

    cities
        .iter()
        .any(|city| is_quest_finished(world, player, city.quest_id))
}

/// `false` when nothing was issued.
fn generate_tasks(world: &mut World, player: Entity) -> bool {
    let Some(generated) = draw_tasks(world, player) else {
        return false;
    };

    apply_generated(world, player, generated)
}

/// Draws the day's tasks from the held pools, `None` for a player with no daily state.
fn draw_tasks(world: &mut World, player: Entity) -> Option<Generated> {
    let data = tables(world);
    let daily = &data.quest().daily;
    let consts = DailyConsts::of(&data);
    let held = world.get::<DailyTasks>(player)?;

    let (refresh_times, filter) = (held.refresh_times, held.filter_city);
    let sure = held.sure_pool.clone();
    let possible = held.possible_pools.front().cloned();
    let spent = cycle_spent(&daily.tasks, &daily.finish_execs, &held.cycle_counts);
    let finished = |quest| is_quest_finished(world, player, quest);
    let cities = open_cities(&daily.cities, filter, &finished);
    let satisfied = satisfied_tasks(world, player, &daily.pool);
    let common = (!daily.pool.is_empty()).then(|| CommonPool {
        cities: &cities,
        pool: &daily.pool,
        satisfied: &satisfied,
        related_tag_prob: consts.related_tag_prob,
    });

    debug!(
        "{player}: {} open cities, {} of {} pool tasks satisfied",
        cities.len(),
        satisfied.len(),
        daily.pool.len()
    );
    let input = GenerateInput {
        count: consts.count,
        rows: &daily.tasks,
        refresh_times,
        custom: &consts.custom,
        sure: &sure,
        possible: possible.as_ref(),
        cycle_spent: &spent,
        common,
    };

    let mut rng = world.resource_mut::<WorldRng>();

    Some(generate(&input, &mut |bound| rng.below(bound)))
}

/// Issues the drawn tasks and updates the pools and resets.
fn apply_generated(world: &mut World, player: Entity, generated: Generated) -> bool {
    let data = tables(world);
    let daily = &data.quest().daily;
    let player_level = level(world, player);
    let Some(mut held) = world.get_mut::<DailyTasks>(player) else {
        return false;
    };

    for id in &generated.tasks {
        held.tasks.insert(*id, issued(daily, *id, player_level));
    }

    held.random_city = generated.random_city;
    held.sure_pool = generated.sure_kept;
    if generated.possible_popped {
        held.possible_pools.pop_front();
    }

    for pool in generated.cycle_resets {
        let reset = daily.tasks.iter().filter(|row| row.pool_id == pool);
        for row in reset {
            held.cycle_counts.remove(&row.id);
        }
    }

    !held.tasks.is_empty()
}

fn satisfied_tasks(world: &World, player: Entity, pool: &Table<DailyTaskPoolRow>) -> BTreeSet<u32> {
    let holds = |cond: &DailyTaskSatisfiedCond| cond_holds(world, player, cond);
    let rows = pool.iter().filter(|row| conds_hold(row, &holds));

    rows.map(|row| row.id).collect()
}

/// The activity type cond is not built.
fn cond_holds(world: &World, player: Entity, cond: &DailyTaskSatisfiedCond) -> bool {
    let (param1, param2, param3) = (cond.param1, cond.param2, cond.param3);
    // Both vars compare unsigned, so a negative one reads huge.
    let var = || var(world, player, param1, param2).cast_unsigned();
    let global = || quest_global_var(world, player, param1).cast_unsigned();

    match cond.cond_type {
        DailyTaskConditionType::None => true,
        DailyTaskConditionType::Quest => is_quest_finished(world, player, QuestId(param1)),
        DailyTaskConditionType::PlayerLevel | DailyTaskConditionType::PlayerLevelGtEq => {
            level(world, player) >= param1
        }
        DailyTaskConditionType::PlayerLevelLt => level(world, player) < param1,
        DailyTaskConditionType::VarEq => var() == param3,
        DailyTaskConditionType::VarNe => var() != param3,
        DailyTaskConditionType::VarGt => var() > param3,
        DailyTaskConditionType::VarLt => var() < param3,
        DailyTaskConditionType::UnlockPoint => {
            is_point_unlocked(world, player, SceneId(param1), PointId(param2))
        }
        DailyTaskConditionType::QuestGlobalVarEqual => global() == param2,
        DailyTaskConditionType::QuestGlobalVarGreater => global() > param2,
        DailyTaskConditionType::QuestGlobalVarLess => global() < param2,
        DailyTaskConditionType::SpecificActivityOpen => {
            (WorldReads::of(world).activity_open)(world, player, param1)
        }
        DailyTaskConditionType::FinishAchievement => {
            let status = (WorldReads::of(world).achievement_status)(world, player, param1);
            status.is_some_and(|status| status > ACHIEVEMENT_UNFINISHED)
        }
        DailyTaskConditionType::ActivityTypeOpen => false,
    }
}

/// Unfinished scene tasks register, quest tasks accept by cond.
fn start(world: &mut World, player: Entity) {
    let data = tables(world);
    let ids: Vec<u32> = world
        .get::<DailyTasks>(player)
        .map(|tasks| tasks.tasks.keys().copied().collect())
        .unwrap_or_default();

    let mut accept = false;
    for id in ids {
        let Some(row) = data.quest().daily.tasks.get(id) else {
            continue;
        };
        match row.task_type {
            DailyTaskType::Quest => accept = true,
            DailyTaskType::Scene if !task_finished(world, player, id) => {
                register_groups(world, player, row);
            }
            DailyTaskType::Scene => {}
        }
    }

    if accept {
        accept_by_cond(world, player, QuestCondType::DailyTaskStart, None);
    }
}

fn task_finished(world: &World, player: Entity, id: u32) -> bool {
    let tasks = world.get::<DailyTasks>(player);
    let task = tasks.and_then(|tasks| tasks.tasks.get(&id));

    task.is_some_and(|task| task.finished)
}

fn is_started(world: &World, player: Entity, id: u32) -> bool {
    let tasks = world.get::<DailyTasks>(player);
    let task = tasks.and_then(|tasks| tasks.tasks.get(&id));

    task.is_some_and(|task| !task.finished)
}

/// Every group goes to the scene of the first.
fn register_groups(world: &mut World, player: Entity, row: &DailyTaskRow) {
    let Some(intent) = group_intent(world, player, row) else {
        return;
    };

    let data = tables(world);
    let revise_level = data.quest().daily.group_revise_level(level(world, player));

    request(
        world,
        RegisterDailyTaskGroups {
            uid: intent.0,
            task_id: row.id,
            scene_id: intent.1,
            groups: row.new_group_vec.clone(),
            revise_level,
        },
    );
}

fn unregister_groups(world: &mut World, player: Entity, row: &DailyTaskRow) {
    let Some(intent) = group_intent(world, player, row) else {
        return;
    };
    request(
        world,
        UnregisterDailyTaskGroups {
            uid: intent.0,
            task_id: row.id,
            scene_id: intent.1,
            groups: row.new_group_vec.clone(),
        },
    );
}

/// `None` for a guest: the scene is looked up in the player's own world, never the host's.
fn group_intent(world: &World, player: Entity, row: &DailyTaskRow) -> Option<(Uid, SceneId)> {
    if !is_owner(world, player) {
        return None;
    }

    let uid = uid(world, player)?;
    let first = *row.new_group_vec.first()?;
    let Some(scene_id) = (WorldReads::of(world).group_scene)(world, first) else {
        warn!("daily task {}: group {first} is in no scene", row.id);
        return None;
    };

    Some((uid, scene_id))
}

/// The owner's own world, no refresh this call.
pub fn on_event(world: &mut World, player: Entity, event: DailyEvent) {
    if !WorldFacts::of(world, player).in_own_world {
        return;
    }

    let Some(ids) = world
        .get::<DailyTasks>(player)
        .map(|tasks| tasks.tasks.keys().copied().collect::<Vec<u32>>())
    else {
        return;
    };

    if ids.is_empty() || try_refresh(world, player, Tell::Client) {
        return;
    }

    let data = tables(world);

    for id in ids {
        let Some(row) = data.quest().daily.tasks.get(id) else {
            continue;
        };
        if is_started(world, player, id) && counts(row, &event) {
            add_progress(world, player, row);
        }
    }
}

/// The cond validity and each finish type's match.
fn counts(row: &DailyTaskRow, event: &DailyEvent) -> bool {
    let group = match *event {
        DailyEvent::Monster { group_id, .. }
        | DailyEvent::Gadget { group_id, .. }
        | DailyEvent::Chest { group_id, .. }
        | DailyEvent::Challenge { group_id, .. } => group_id,
    };

    if !row.new_group_vec.contains(&group) {
        return false;
    }

    let param = row.finish_param1;

    match (row.finish_type, *event) {
        (DailyFinishType::MonsterNum, DailyEvent::Monster { .. }) => true,
        (DailyFinishType::MonsterIdNum, DailyEvent::Monster { monster_id, .. }) => {
            param == 0 || param == monster_id.0
        }
        (DailyFinishType::MonsterConfigNum, DailyEvent::Monster { config_id, .. }) => {
            param == 0 || param == config_id.0
        }
        (DailyFinishType::GadgetIdNum, DailyEvent::Gadget { gadget_id, .. }) => {
            param == gadget_id.0
        }
        (DailyFinishType::GadgetConfigNum, DailyEvent::Gadget { config_id, .. })
        | (DailyFinishType::ChestConfig, DailyEvent::Chest { config_id, .. }) => {
            param == config_id.0
        }
        (DailyFinishType::Challenge, DailyEvent::Challenge { challenge_id, group_id }) => {
            param == challenge_id && row.finish_param2 == group_id.0
        }
        _ => false,
    }
}

/// Adds one step, the notify going out before the reward.
fn add_progress(world: &mut World, player: Entity, row: &DailyTaskRow) {
    let finish = row.finish_progress();
    let Some(mut tasks) = world.get_mut::<DailyTasks>(player) else {
        return;
    };

    let Some(task) = tasks.tasks.get_mut(&row.id) else {
        return;
    };

    if task.finished {
        return;
    }

    task.progress += 1;
    task.finished = finish <= task.progress;
    let notify = wire::DailyTaskProgressNotify {
        info: Some(info_proto(row.id, task, finish)),
        ..Default::default()
    };

    let task = *task;

    if let Some(uid) = audience(world, player) {
        send(world, Recipient::Player(uid), notify.clone());
    }

    if task.finished {
        if let Some(mut tasks) = world.get_mut::<DailyTasks>(player)
            && let Some(held) = tasks.tasks.get_mut(&row.id)
        {
            held.progress = finish;
        }

        take_task_reward(world, player, task.drop_id);
        exec_finish_actions(world, player, row.id);
        count_cycle(world, player, row);
        delay_unregister(world, player, row);
    }

    for guest in guests(world, player) {
        send(world, Recipient::Player(guest), notify.clone());
    }
}

/// An unmet cond skips its action, a failed action stops the rest.
fn exec_finish_actions(world: &mut World, player: Entity, task: u32) {
    let data = tables(world);
    let Some(row) = data.quest().daily.finish_execs.get(task) else {
        return;
    };

    for action in &row.finish_exec {
        if !action_cond_holds(world, player, action) {
            debug!("daily task {task}: finish action cond not met");
            continue;
        }

        if let Err(code) = run_action(world, player, action) {
            debug!("daily task {task}: finish action {action:?} failed: {code:?}");
            break;
        }
    }
}

fn action_cond_holds(world: &World, player: Entity, action: &DailyTaskAction) -> bool {
    let task = action.cond_param(0).cast_unsigned();
    let index = action.cond_param(1).cast_unsigned();
    let value = action.cond_param(2);
    let held = || var(world, player, task, index);

    match action.cond_type {
        DailyTaskCondType::None => true,
        DailyTaskCondType::VarEq => held() == value,
        DailyTaskCondType::VarNe => held() != value,
        DailyTaskCondType::VarGt => held() > value,
        DailyTaskCondType::VarLt => held() < value,
    }
}

fn run_action(world: &mut World, player: Entity, action: &DailyTaskAction) -> Result<(), Retcode> {
    let task = action.param(0).cast_unsigned();
    let index = action.param(1).cast_unsigned();

    match action.action_type {
        DailyTaskActionType::None => Ok(()),
        DailyTaskActionType::SetVar => set_var(world, player, task, index, action.param(2)),
        DailyTaskActionType::IncVar => {
            let value = var(world, player, task, index).wrapping_add(1);
            set_var(world, player, task, index, value)
        }
        DailyTaskActionType::DecVar => {
            let value = var(world, player, task, index).wrapping_sub(1);
            set_var(world, player, task, index, value)
        }
        DailyTaskActionType::AddSurePool => add_to_sure_pool(world, player, task),
        DailyTaskActionType::AddPossiblePool => add_to_possible_pool(world, player, task, index),
    }
}

fn add_to_sure_pool(world: &mut World, player: Entity, task: u32) -> Result<(), Retcode> {
    let known = tables(world).quest().daily.tasks.contains(task);
    if !is_open(world, player) || !known {
        return Err(Retcode::FAIL);
    }

    let mut tasks = world.get_mut::<DailyTasks>(player).ok_or(Retcode::FAIL)?;
    tasks.sure_pool.insert(task);

    Ok(())
}

/// Refuses where the client would index past the queue.
fn add_to_possible_pool(
    world: &mut World,
    player: Entity,
    task: u32,
    next_days: u32,
) -> Result<(), Retcode> {
    let data = tables(world);
    let pool_num = DailyConsts::of(&data).possible_pool_num;
    let known = data.quest().daily.tasks.contains(task);
    if !is_open(world, player) || !known || next_days >= pool_num {
        return Err(Retcode::FAIL);
    }

    let mut tasks = world.get_mut::<DailyTasks>(player).ok_or(Retcode::FAIL)?;
    tasks
        .possible_pools
        .resize(pool_num as usize, BTreeSet::new());
    tasks.possible_pools[next_days as usize].insert(task);

    Ok(())
}

/// A quest task's cycle count goes up.
fn count_cycle(world: &mut World, player: Entity, row: &DailyTaskRow) {
    if row.task_type != DailyTaskType::Quest {
        return;
    }
    if let Some(mut tasks) = world.get_mut::<DailyTasks>(player) {
        *tasks.cycle_counts.entry(row.id).or_default() += 1;
    }
}

fn info_proto(id: u32, task: &DailyTask, finish: u32) -> wire::DailyTaskInfo {
    wire::DailyTaskInfo {
        daily_task_id: id,
        reward_id: task.preview_reward_id.0,
        progress: task.progress,
        finish_progress: finish,
        is_finished: task.finished,
        ..Default::default()
    }
}

/// Every other player in the owner's world.
fn guests(world: &World, player: Entity) -> Vec<Uid> {
    let index = world.resource::<PlayerIndex>();
    let others = index.iter().filter(|&(_, entity)| entity != player);

    others.map(|(uid, _)| uid).collect()
}

/// The host, then each guest, with the host's drop.
fn take_task_reward(world: &mut World, player: Entity, drop_id: DropId) {
    reward_one(world, player, drop_id, ActionReasonType::DAILY_TASK_HOST);
    let guests: Vec<Entity> = {
        let index = world.resource::<PlayerIndex>();
        let others = index.iter().filter(|&(_, entity)| entity != player);

        others.map(|(_, entity)| entity).collect()
    };

    for guest in guests {
        reward_one(world, guest, drop_id, ActionReasonType::DAILY_TASK_GUEST);
    }
}

/// The grant, counted even when withheld.
///
/// Claimed encounter stages share the cap.
fn reward_one(world: &mut World, player: Entity, drop_id: DropId, reason: ActionReasonType) {
    let reward_max = DailyConsts::of(&tables(world)).reward_max;
    roll_attendance(world, player);
    let Some(mut tasks) = world.get_mut::<DailyTasks>(player) else {
        return;
    };

    tasks.finished_num += 1;
    tasks.total_reward_num += 1;
    let under_max = tasks.day_rewards() <= reward_max;
    let Some(uid) = uid(world, player) else {
        return;
    };

    let rewarded = under_max && is_open(world, player);
    if rewarded {
        let reason = ActionReason::limited(reason, ItemLimitType::DAILY_TASK);
        grant_drop(world, player, drop_id, reason);
    } else {
        let message = wire::ShowMessageNotify {
            msg_id: wire::SvrMsgId::DAILY_TASK_REWARD_MAX_NUM,
            ..Default::default()
        };
        send(world, Recipient::Player(uid), message);
    }

    emit(world, DailyTaskFinished { uid, rewarded });
}

/// Rolls and grants a drop without checking the bag, so a failed roll gives nothing.
pub(crate) fn grant_drop(
    world: &mut World,
    player: Entity,
    drop_id: DropId,
    reason: ActionReason,
) -> Vec<ItemCount> {
    let Some(items) = roll(world, player, drop_id, reason.item_limit) else {
        return Vec::new();
    };
    grant(world, player, &items, reason);

    items
}

fn roll(
    world: &mut World,
    player: Entity,
    drop_id: DropId,
    limit: ItemLimitType,
) -> Option<Vec<ItemCount>> {
    let player_level = level(world, player);
    match roll_drop(world, player, drop_id, 1, player_level, limit) {
        Ok(items) => Some(items),
        Err(error) => {
            warn!("{error}; the daily task drop gives nothing");
            None
        }
    }
}

/// Clears the group on finish, then unregisters the groups once the delay passed.
fn delay_unregister(world: &mut World, player: Entity, row: &DailyTaskRow) {
    if row.task_type != DailyTaskType::Scene {
        return;
    }

    let spec = TimerSpec {
        clock: Clock::Wall,
        delay: UNREGISTER_DELAY,
        repeat: Repeat::Once,
        owner: player,
        callback: on_unregister_due,
        payload: u64::from(row.id),
    };

    let timer = match schedule(world, spec) {
        Ok(timer) => timer,
        Err(error) => {
            warn!("daily task {}: no unregister timer: {error}", row.id);
            return;
        }
    };

    let mut entity = world.entity_mut(player);
    let mut pending = entity.entry::<PendingUnregister>().or_default();
    pending.get_mut().0.insert(row.id, timer);
}

fn on_unregister_due(world: &mut World, fired: Fired) {
    let task = fired.payload as u32;
    if let Some(mut pending) = world.get_mut::<PendingUnregister>(fired.owner) {
        pending.0.remove(&task);
    }

    let data = tables(world);

    if let Some(row) = data.quest().daily.tasks.get(task) {
        unregister_groups(world, fired.owner, row);
    }
}

/// Every finished task's groups go now.
pub(crate) fn on_leaving(world: &mut World, player: Entity) {
    let pending = world
        .get_mut::<PendingUnregister>(player)
        .map(|mut pending| std::mem::take(&mut pending.0))
        .unwrap_or_default();
    let data = tables(world);

    for (task, timer) in pending {
        cancel(world, timer);
        if let Some(row) = data.quest().daily.tasks.get(task) {
            unregister_groups(world, player, row);
        }
    }
}

/// A silent refresh, then every task starts again.
pub(crate) fn on_login(world: &mut World, player: Entity) {
    if world.get::<DailyTasks>(player).is_none() {
        return;
    }

    world.entity_mut(player).insert(Refreshing);

    try_refresh(world, player, Tell::Nobody);
    start(world, player);

    world.entity_mut(player).remove::<Refreshing>();
}

/// A city's open quest tells the cities and refreshes an empty day.
pub(crate) fn on_quest_finished(world: &mut World, player: Entity, quest: QuestId) {
    let data = tables(world);
    let opens_city = data
        .quest()
        .daily
        .cities
        .iter()
        .any(|city| city.quest_id == quest);
    if !opens_city {
        return;
    }

    notify_cities(world, player);
    let empty = world
        .get::<DailyTasks>(player)
        .is_some_and(|tasks| tasks.tasks.is_empty());

    if empty && WorldFacts::of(world, player).in_own_world {
        try_refresh(world, player, Tell::Client);
    }
}

/// The score talk refreshes first, then takes the score reward.
pub(crate) fn on_talk_finished(world: &mut World, event: &TalkFinished) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };

    if event.talk_id != DailyConsts::of(&tables(world)).reward_talk {
        return;
    }

    try_refresh(world, player, Tell::Client);

    if let Err(code) = take_score_reward(world, player) {
        debug!("{player}: daily score reward not taken: {code:?}");
    }
}

/// The 7.2 page's score claim.
///
/// With the flag set, open encounter stages are claimed first.
pub fn on_take_score_reward(
    world: &mut World,
    ctx: &HandlerCtx,
    req: wire::TakeDailyTaskScoreRewardReq,
) -> wire::TakeDailyTaskScoreRewardRsp {
    try_refresh(world, ctx.player, Tell::Client);
    let mut items = Vec::new();
    if req.is_claim_daily_attendance {
        items.extend(take_attendance_reward(world, ctx.player).unwrap_or_default());
    }

    let taken = take_score_reward(world, ctx.player);
    let retcode = taken.as_ref().err().copied().unwrap_or(Retcode::SUCC);
    items.extend(taken.unwrap_or_default());

    wire::TakeDailyTaskScoreRewardRsp {
        retcode: retcode.0,
        item_list: item_params(&items),
        is_claim_daily_attendance: req.is_claim_daily_attendance,
        ..Default::default()
    }
}

/// Taken before the drop's most is checked, so claimed stages count.
pub(crate) fn take_score_reward(
    world: &mut World,
    player: Entity,
) -> Result<Vec<ItemCount>, Retcode> {
    if !WorldFacts::of(world, player).in_own_world {
        return Err(Retcode::FAIL);
    }

    let finish_num = DailyConsts::of(&tables(world)).finish_num;
    roll_attendance(world, player);
    let mut tasks = world.get_mut::<DailyTasks>(player).ok_or(Retcode::FAIL)?;
    if tasks.day_rewards() < finish_num {
        return Err(Retcode::DAILY_TASK_NOT_FINISH);
    }

    if tasks.score_taken {
        return Err(Retcode::DAILY_TAKS_HAS_TAKEN);
    }

    tasks.score_taken = true;
    let score_level = tasks.score_level;

    let data = tables(world);
    let row = data.quest().daily.score_level(score_level);
    let (drop_id, preview) = row.map_or((DropId(0), RewardId(0)), |row| {
        (row.score_drop_id, row.score_preview_reward_id)
    });

    let mut items = Vec::new();
    if drop_id.0 != 0 {
        let reason = ActionReason::limited(
            ActionReasonType::DAILY_TASK_SCORE,
            ItemLimitType::DAILY_TASK_SCORE,
        );
        let most = drop::max_items(&data, drop_id);
        check_grant(world, player, &most, reason).map_err(|code| Retcode(code.0))?;
        items = roll(world, player, drop_id, reason.item_limit).unwrap_or_default();
        grant(world, player, &items, reason);
    }

    let notify = wire::DailyTaskScoreRewardNotify { reward_id: preview.0, ..Default::default() };
    if let Some(uid) = uid(world, player) {
        send(world, Recipient::Player(uid), notify);
    }

    Ok(items)
}

/// The console's `dailytask claim`: Katheryne's score talk, refresh then the reward claim.
pub fn claim_by_gm(world: &mut World, player: Entity) -> Result<Vec<ItemCount>, Retcode> {
    try_refresh(world, player, Tell::Client);
    take_score_reward(world, player)
}

/// Encounter points for `source`, only in the player's own world with the page open.
pub fn earn_attendance(world: &mut World, player: Entity, source: PointSource) {
    if !WorldFacts::of(world, player).in_own_world || !attendance_open(world, player) {
        return;
    }

    let data = tables(world);
    let rules = attendance_rules(&data);
    let points = source_points(&data, source);
    roll_attendance(world, player);

    if let Some(mut tasks) = world.get_mut::<DailyTasks>(player) {
        tasks.attendance.earn(rules, points);
    }

    send_attendance(world, player);
}

fn source_points(data: &ResourcePack, source: PointSource) -> u32 {
    let config = &data.quest().daily.attendance;
    match source {
        PointSource::Quest => config.quest_point,
        PointSource::Chest(gadget) => chest_tier(data, gadget).points(config),
    }
}

pub fn chest_tier(data: &ResourcePack, gadget: GadgetId) -> ChestTier {
    let row = data.gadget().gadgets.get(gadget);

    ChestTier::of(row.map_or("", |row| row.json_name.as_str()))
}

/// Resin the player spent draws stored encounter points onto today's bar.
pub(crate) fn on_items_lost(world: &mut World, event: &PlayerEvent) {
    let PlayerEventKind::ItemsLost { items, .. } = &event.kind else {
        return;
    };

    let resin = items
        .iter()
        .filter(|line| line.item == Currency::Resin.item_id());
    let spent: u32 = resin.map(|line| line.count).sum();
    if spent == 0 || !attendance_open(world, event.player) {
        return;
    }

    let rules = attendance_rules(&tables(world));
    roll_attendance(world, event.player);

    if let Some(mut tasks) = world.get_mut::<DailyTasks>(event.player) {
        tasks.attendance.spend_resin(rules, spent);
    }

    send_attendance(world, event.player);
}

/// The 7.2 claim on the commission page's encounter bar.
pub fn on_take_attendance_reward(
    world: &mut World,
    ctx: &HandlerCtx,
    _req: wire::DailyAttendanceTakeRewardReq,
) -> wire::DailyAttendanceTakeRewardRsp {
    let taken = take_attendance_reward(world, ctx.player);
    let retcode = taken.as_ref().err().copied().unwrap_or(Retcode::SUCC);

    wire::DailyAttendanceTakeRewardRsp {
        retcode: retcode.0,
        item_list: item_params(&taken.unwrap_or_default()),
        ..Default::default()
    }
}

/// Claims every claimable encounter stage, one commission drop each.
pub fn take_attendance_reward(
    world: &mut World,
    player: Entity,
) -> Result<Vec<ItemCount>, Retcode> {
    if !WorldFacts::of(world, player).in_own_world {
        return Err(Retcode::FAIL);
    }

    if !attendance_open(world, player) {
        return Err(Retcode::DAILY_ATTENDANCE_NOT_OPEN);
    }

    let data = tables(world);
    let rules = attendance_rules(&data);
    let reward = data
        .quest()
        .daily
        .reward_drop(ATTENDANCE_REWARD, level(world, player));
    let drop_id = reward.ok_or(Retcode::NOT_FOUND_CONFIG)?.drop_id;
    roll_attendance(world, player);

    let mut tasks = world.get_mut::<DailyTasks>(player).ok_or(Retcode::FAIL)?;
    let finished_num = tasks.finished_num;
    let count = tasks.attendance.take(rules, finished_num)?;
    tasks.total_reward_num += count;
    let mut items = Vec::new();
    for _ in 0..count {
        items.extend(grant_drop(world, player, drop_id, DAILY_ATTENDANCE.into()));
    }

    send_attendance(world, player);
    if let Some(uid) = uid(world, player) {
        // The page counts its finished commissions from here, claimed stages included.
        send_day(world, player, uid);
        for _ in 0..count {
            emit(world, DailyTaskFinished { uid, rewarded: true });
        }
    }

    Ok(items)
}

/// A finished parent quest earns encounter points unless it is a commission's.
pub(crate) fn on_parent_quest_changed(world: &mut World, event: &ParentQuestStateChanged) {
    if event.state != ParentQuestState::Finished {
        return;
    }

    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };

    let data = tables(world);
    let kind = data.quest().mains.get(event.main_id).map(|row| row.kind);
    if matches!(kind, None | Some(MainQuestType::Daily)) {
        return;
    }

    earn_attendance(world, player, PointSource::Quest);
}

fn attendance_open(world: &World, player: Entity) -> bool {
    let states = ATTENDANCE_OPEN_STATES.iter();
    states.copied().any(|id| is_state_open(world, player, id))
}

/// Stages are the commission reward cap: the 7.2 client text caps rewards by any means at it.
fn attendance_rules(data: &ResourcePack) -> Rules {
    let config = &data.quest().daily.attendance;
    Rules {
        daily_max: config.daily_max_point,
        stages: DailyConsts::of(data).reward_max,
        resin_per_stage: config.resin_per_stage,
    }
}

/// Tells the client only when a day the bar had started is over.
pub(crate) fn renew_attendance(world: &mut World, player: Entity) {
    if !roll_attendance(world, player) {
        return;
    }

    send_attendance(world, player);
    if let Some(uid) = uid(world, player) {
        // A day with no commission to issue has no other notify to clear the count.
        send_day(world, player, uid);
    }
}

/// Only with the page open.
///
/// The reset time stays 0, as the store's expiry is server-only.
fn send_attendance(world: &mut World, player: Entity) {
    let Some(uid) = uid(world, player) else {
        return;
    };

    if !attendance_open(world, player) {
        return;
    }

    let data = tables(world);
    let rules = attendance_rules(&data);
    let reward = data
        .quest()
        .daily
        .reward_drop(ATTENDANCE_REWARD, level(world, player));

    let Some(tasks) = world.get::<DailyTasks>(player) else {
        return;
    };

    let notify = wire::DailyAttendanceDataNotify {
        max_point: rules.daily_max,
        point: tasks.attendance.points,
        taken_reward_num: tasks.attendance.taken,
        long_term_point: tasks.attendance.long_term,
        reward_id: reward.map_or(0, |stage| stage.preview_reward_id.0),
        ..Default::default()
    };

    send(world, Recipient::Player(uid), notify);
}

fn item_params(items: &[ItemCount]) -> Vec<wire::ItemParam> {
    let params = items.iter().map(|line| wire::ItemParam {
        item_id: line.item.0,
        count: line.count,
        ..Default::default()
    });

    params.collect()
}

/// The bar's and last reward's day, as the refresh reruns all day when it issued nothing.
fn roll_attendance(world: &mut World, player: Entity) -> bool {
    let now = world.resource::<WallClock>().now();
    let rules = world
        .get_resource::<DailyRules>()
        .copied()
        .unwrap_or_default();

    let Some(mut tasks) = world.get_mut::<DailyTasks>(player) else {
        return false;
    };

    let day = tasks.attendance.day;
    let started = day != UnixMillis(0);
    if started && boundaries_crossed(day, now, rules) == 0 {
        return false;
    }

    tasks.attendance.new_day(now);
    tasks.score_taken = false;

    started
}

/// A task or index never set reads 0.
pub fn var(world: &World, player: Entity, task: u32, index: u32) -> i32 {
    let tasks = world.get::<DailyTasks>(player);
    let vars = tasks.and_then(|tasks| tasks.vars.get(&task));
    let value = vars.and_then(|vars| vars.get(index as usize));

    value.copied().unwrap_or(0)
}

/// Any task the pack has, not only today's.
pub(crate) fn set_var(
    world: &mut World,
    player: Entity,
    task: u32,
    index: u32,
    value: i32,
) -> Result<(), Retcode> {
    let data = tables(world);
    if index >= DailyConsts::of(&data).var_num || !data.quest().daily.tasks.contains(task) {
        return Err(Retcode::FAIL);
    }

    let mut tasks = world.get_mut::<DailyTasks>(player).ok_or(Retcode::FAIL)?;
    let vars = tasks.vars.entry(task).or_default();
    if vars.len() < index as usize + 1 {
        vars.resize(index as usize + 1, 0);
    }

    vars[index as usize] = value;

    notify_vars(world, player, &[task]);
    if let Some(uid) = uid(world, player) {
        emit(
            world,
            DailyTaskVarChanged { uid, task_id: task, index, value },
        );
    }

    accept_by_cond(world, player, QuestCondType::DailyTaskVarEq, None);
    accept_by_cond(world, player, QuestCondType::DailyTaskVarGt, None);
    accept_by_cond(world, player, QuestCondType::DailyTaskVarLt, None);
    start_all(world, player);

    Ok(())
}

/// Console `dailytask resetvar`, `DAILYTASK RESETVAR`.
///
/// False when no vars were held.
pub fn reset_vars_by_gm(
    world: &mut World,
    player: Entity,
    task: Option<u32>,
) -> Result<bool, Retcode> {
    let Some(tasks) = world.get::<DailyTasks>(player) else {
        return Ok(false);
    };

    let lengths: Vec<(u32, usize)> = match task {
        Some(id) => tasks
            .vars
            .get(&id)
            .map(|values| (id, values.len()))
            .into_iter()
            .collect(),
        None => tasks
            .vars
            .iter()
            .map(|(&id, values)| (id, values.len()))
            .collect(),
    };

    let held = lengths.iter().any(|&(_, len)| len > 0);

    for (id, len) in lengths {
        for index in 0..len {
            set_var(world, player, id, index as u32, 0)?;
        }
    }

    Ok(held)
}

/// The city is echoed whatever the retcode.
pub fn on_filter_city(
    world: &mut World,
    ctx: &HandlerCtx,
    req: wire::DailyTaskFilterCityReq,
) -> wire::DailyTaskFilterCityRsp {
    let filtered = filter_city(world, ctx.player, req.city_id);

    wire::DailyTaskFilterCityRsp {
        retcode: filtered.err().unwrap_or(Retcode::SUCC).0,
        city_id: req.city_id,
        ..Default::default()
    }
}

/// It applies from the next refresh.
pub fn filter_city(world: &mut World, player: Entity, city: u32) -> Result<(), Retcode> {
    let held = world.get::<DailyTasks>(player).ok_or(Retcode::FAIL)?;
    if held.filter_city == city {
        return Ok(());
    }

    if city != 0 {
        let data = tables(world);
        let row = data
            .quest()
            .daily
            .city(city)
            .ok_or(Retcode::NOT_FOUND_CONFIG)?;

        if !is_quest_finished(world, player, row.quest_id) {
            return Err(Retcode::DAILY_TASK_FILTER_CITY_NOT_OPEN);
        }
    }

    if let Some(mut tasks) = world.get_mut::<DailyTasks>(player) {
        tasks.filter_city = city;
    }

    Ok(())
}

/// A filter on a city no longer open is dropped.
fn repair_filter(world: &mut World, player: Entity) {
    let Some(filter) = world
        .get::<DailyTasks>(player)
        .map(|tasks| tasks.filter_city)
    else {
        return;
    };

    if filter == 0 {
        return;
    }

    let data = tables(world);
    let city = data.quest().daily.city(filter);
    if city.is_some_and(|city| is_quest_finished(world, player, city.quest_id)) {
        return;
    }

    if let Some(mut tasks) = world.get_mut::<DailyTasks>(player) {
        tasks.filter_city = 0;
    }
}

/// The burst: unlocked cities, the score state and vars, then the encounter bar.
pub(crate) fn notify_all(world: &mut World, player: Entity) {
    repair_filter(world, player);
    let Some(uid) = uid(world, player) else {
        return;
    };

    notify_cities(world, player);
    send_data(world, player, uid);
    send_attendance(world, player);
}

/// The owner's data, then the task list to the whole world.
fn broadcast(world: &mut World, player: Entity) {
    let Some(uid) = audience(world, player) else {
        return;
    };

    send_data(world, player, uid);
    // The list goes to the guest's own world, where nobody is.
    if !is_owner(world, player) {
        return;
    }

    let Some(owner) = world_notify(world, player) else {
        return;
    };

    send(world, Recipient::Player(uid), owner.clone());

    for guest in guests(world, player) {
        send(world, Recipient::Player(guest), owner.clone());
    }
}

/// `DailyTaskDataNotify`, then every var.
fn send_data(world: &mut World, player: Entity, uid: Uid) {
    if roll_attendance(world, player) {
        send_attendance(world, player);
    }
    send_day(world, player, uid);

    let Some(tasks) = world.get::<DailyTasks>(player) else {
        return;
    };

    let keys: Vec<u32> = tasks.vars.keys().copied().collect();
    notify_vars(world, player, &keys);
}

fn send_day(world: &mut World, player: Entity, uid: Uid) {
    let Some(tasks) = world.get::<DailyTasks>(player) else {
        return;
    };

    let data = tables(world);
    let score = data.quest().daily.score_level(tasks.score_level);
    let notify = wire::DailyTaskDataNotify {
        score_reward_id: score.map_or(0, |row| row.score_preview_reward_id.0),
        is_taken_score_reward: tasks.score_taken,
        finished_num: tasks.day_rewards(),
        ..Default::default()
    };

    send(world, Recipient::Player(uid), notify);
}

/// Heard before a level loads, the 7.2 client marks no map.
pub fn world_notify(world: &World, owner: Entity) -> Option<wire::WorldOwnerDailyTaskNotify> {
    let tasks = world.get::<DailyTasks>(owner)?;
    let data = tables(world);
    let rows = &data.quest().daily.tasks;
    let task_list = tasks.tasks.iter().filter_map(|(&id, task)| {
        let row = rows.get(id)?;
        Some(info_proto(id, task, row.finish_progress()))
    });

    Some(wire::WorldOwnerDailyTaskNotify {
        task_list: task_list.collect(),
        finished_daily_task_num: tasks.day_rewards(),
        filter_city_id: tasks.filter_city,
        ..Default::default()
    })
}

/// Sent even when no listed task has vars.
fn notify_vars(world: &mut World, player: Entity, keys: &[u32]) {
    let Some(uid) = audience(world, player) else {
        return;
    };

    let Some(tasks) = world.get::<DailyTasks>(player) else {
        return;
    };

    let task_var_list = keys.iter().filter_map(|key| {
        let values = tasks.vars.get(key)?;
        Some(wire::TaskVar {
            key: *key,
            value_list: values.clone(),
            ..Default::default()
        })
    });

    let notify = wire::TaskVarNotify {
        task_var_list: task_var_list.collect(),
        ..Default::default()
    };

    send(world, Recipient::Player(uid), notify);
}

/// Cities in file order whose open quest is finished.
fn notify_cities(world: &mut World, player: Entity) {
    let Some(uid) = audience(world, player) else {
        return;
    };

    let data = tables(world);
    let cities = data.quest().daily.cities.iter();
    let unlocked = cities.filter(|city| is_quest_finished(world, player, city.quest_id));
    let notify = wire::DailyTaskUnlockedCitiesNotify {
        unlocked_city_list: unlocked.map(|city| city.city_id).collect(),
        ..Default::default()
    };

    send(world, Recipient::Player(uid), notify);
}

pub(crate) fn daily_task_start(cx: &CondCx, cond: &QuestCond) -> bool {
    let Some(task) = cond.params.first().and_then(|&id| u32::try_from(id).ok()) else {
        return false;
    };
    is_started(cx.world, cx.player, task)
}

fn var_cond(cx: &CondCx, cond: &QuestCond, holds: fn(i64, i64) -> bool) -> bool {
    let [task, index, value, ..] = cond.params[..] else {
        return false;
    };

    let (Ok(task), Ok(index)) = (u32::try_from(task), u32::try_from(index)) else {
        return false;
    };

    holds(i64::from(var(cx.world, cx.player, task, index)), value)
}

pub(crate) fn daily_task_var_gt(cx: &CondCx, cond: &QuestCond) -> bool {
    var_cond(cx, cond, |var, value| var > value)
}

pub(crate) fn daily_task_var_eq(cx: &CondCx, cond: &QuestCond) -> bool {
    var_cond(cx, cond, |var, value| var == value)
}

pub(crate) fn daily_task_var_lt(cx: &CondCx, cond: &QuestCond) -> bool {
    var_cond(cx, cond, |var, value| var < value)
}

/// The running quest must be finished and no refresh may run first.
pub(crate) fn notify_daily_task(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    let task = ExecParams::of(exec).u32(0)?;
    let data = tables(cx.world);
    let Some(row) = data.quest().daily.tasks.get(task) else {
        return Ok(());
    };

    let finished = state(cx.world, cx.player, cx.quest) == QuestState::Finished;
    if row.task_type != DailyTaskType::Quest || !finished {
        return Ok(());
    }

    let held = world_holds(cx.world, cx.player, task);
    if !WorldFacts::of(cx.world, cx.player).in_own_world || !held {
        return Ok(());
    }

    if !try_refresh(cx.world, cx.player, Tell::Client) {
        add_progress(cx.world, cx.player, row);
    }

    Ok(())
}

fn world_holds(world: &World, player: Entity, task: u32) -> bool {
    let tasks = world.get::<DailyTasks>(player);
    tasks.is_some_and(|tasks| tasks.tasks.contains_key(&task))
}

pub(crate) fn set_daily_task_var(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    change_var(cx.world, cx.player, ExecParams::of(exec), VarStep::Set)
}

pub(crate) fn inc_daily_task_var(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    change_var(cx.world, cx.player, ExecParams::of(exec), VarStep::Inc)
}

pub(crate) fn dec_daily_task_var(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    change_var(cx.world, cx.player, ExecParams::of(exec), VarStep::Dec)
}

pub(crate) fn talk_set_var(cx: &mut TalkCx, exec: &TalkExec) -> Result<(), ExecError> {
    change_var(
        cx.world,
        cx.player,
        ExecParams::new(&exec.params),
        VarStep::Set,
    )
}

pub(crate) fn talk_inc_var(cx: &mut TalkCx, exec: &TalkExec) -> Result<(), ExecError> {
    change_var(
        cx.world,
        cx.player,
        ExecParams::new(&exec.params),
        VarStep::Inc,
    )
}

pub(crate) fn talk_dec_var(cx: &mut TalkCx, exec: &TalkExec) -> Result<(), ExecError> {
    change_var(
        cx.world,
        cx.player,
        ExecParams::new(&exec.params),
        VarStep::Dec,
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum VarStep {
    /// Task, index, value.
    Set,
    /// Task and index, ignoring a third param.
    Inc,
    Dec,
}

/// Sets, increments or decrements a daily task var.
///
/// A refused write only logs.
fn change_var(
    world: &mut World,
    player: Entity,
    params: ExecParams,
    step: VarStep,
) -> Result<(), ExecError> {
    let (task, index) = (params.u32(0)?, params.u32(1)?);
    let held = var(world, player, task, index);
    let value = match step {
        VarStep::Set => params.i32(2)?,
        VarStep::Inc => held.wrapping_add(1),
        VarStep::Dec => held.wrapping_sub(1),
    };

    if let Err(code) = set_var(world, player, task, index, value) {
        debug!("daily task {task}: var {index} not set: {code:?}");
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_player_core::basic::open_state;
    use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
    use open_shen_player_core::item::{count, count_output};
    use open_shen_proto::{MessageKind, Packet};
    use open_shen_resources::{PlayMode, TypeName};

    use super::*;
    use crate::gate::Gate;
    use crate::ops::{AcceptSource, QuestOp};
    use crate::story::personal_line::PersonalLines;
    use crate::testing::{
        DAILY_CITY_QUEST, DAILY_COMMON, DAILY_GROUP, DAILY_MAIN, DAILY_PREVIEW, DAILY_QUEST,
        DAILY_QUEST_STEP, DAILY_REVISE_LEVEL, DAILY_SCENE, DAILY_SCORE_TALK, Harness, MAIN,
        MATERIAL, QUEST, SCORE_PREVIEW, UID, kinds, of, run_exec, test_pack, test_tables,
    };

    const HOST: Uid = Uid(99);
    const PERSONAL_LINES_OPEN: OpenStateId = OpenStateId(57);

    /// The groups in scene 3, the city quest live.
    fn city_harness() -> Harness {
        let mut harness = Harness::new();
        harness.world.insert_resource(WorldReads {
            group_scene: |_, _| Some(SceneId(3)),
            ..WorldReads::default()
        });

        harness.push(QuestOp::Accept {
            quest: DAILY_CITY_QUEST,
            source: AcceptSource::Gm,
            gate: Gate::Skip,
        });

        harness.sent();
        harness.clear_events();

        harness
    }

    /// City 1 open, which issued the day's tasks.
    fn refreshed() -> Harness {
        let mut harness = city_harness();
        harness.push(QuestOp::Finish { quest: DAILY_CITY_QUEST });
        harness.sent();
        harness.clear_events();

        harness
    }

    fn tasks(harness: &Harness) -> &DailyTasks {
        harness.world.get::<DailyTasks>(harness.player).unwrap()
    }

    fn kill(harness: &mut Harness, group: GroupId) {
        let event = DailyEvent::Monster {
            monster_id: MonsterId(21010101),
            config_id: ConfigId(1),
            group_id: group,
        };
        on_event(&mut harness.world, harness.player, event);
        harness.settle();
    }

    fn cond(params: &[i64]) -> QuestCond {
        QuestCond {
            kind: TypeName::Known(QuestCondType::DailyTaskVarEq),
            params: params.to_vec(),
            ..QuestCond::default()
        }
    }

    #[test]
    fn the_activity_open_and_finished_achievement_conds_read_the_players_records() {
        let mut harness = Harness::new();
        harness.world.insert_resource(WorldReads {
            activity_open: |_, _, activity| activity == 2001,
            achievement_status: |_, _, id| match id {
                84504 => Some(2),
                84508 => Some(3),
                84534 => Some(1),
                _ => None,
            },
            ..WorldReads::default()
        });

        let holds = |cond_type, param1| {
            let cond = DailyTaskSatisfiedCond {
                cond_type,
                param1,
                ..DailyTaskSatisfiedCond::default()
            };
            cond_holds(&harness.world, harness.player, &cond)
        };

        assert!(holds(DailyTaskConditionType::SpecificActivityOpen, 2001));
        assert!(!holds(DailyTaskConditionType::SpecificActivityOpen, 2002));
        assert!(holds(DailyTaskConditionType::FinishAchievement, 84504));
        assert!(holds(DailyTaskConditionType::FinishAchievement, 84508));
        assert!(!holds(DailyTaskConditionType::FinishAchievement, 84534));
        assert!(!holds(DailyTaskConditionType::FinishAchievement, 84533));
    }

    #[test]
    fn a_refresh_with_no_open_city_issues_nothing_and_retries() {
        let mut harness = Harness::new();

        try_refresh(&mut harness.world, harness.player, Tell::Client);
        harness.settle();

        assert!(tasks(&harness).tasks.is_empty());
        assert_eq!(tasks(&harness).last_refresh, UnixMillis(0));
        assert!(harness.sent().is_empty());
    }

    #[test]
    fn opening_the_first_city_issues_the_custom_pool_and_starts_each_task() {
        let mut harness = city_harness();

        harness.push(QuestOp::Finish { quest: DAILY_CITY_QUEST });

        let held: Vec<u32> = tasks(&harness).tasks.keys().copied().collect();
        assert_eq!(held, [DAILY_SCENE, DAILY_QUEST]);
        assert_eq!(tasks(&harness).refresh_times, 1);
        let task = tasks(&harness).tasks[&DAILY_SCENE];
        assert_eq!(
            (task.drop_id, task.preview_reward_id),
            (DropId(MATERIAL.0), DAILY_PREVIEW)
        );
        let register = format!(
            "{:?}",
            RegisterDailyTaskGroups {
                uid: UID,
                task_id: DAILY_SCENE,
                scene_id: SceneId(3),
                groups: vec![DAILY_GROUP],
                revise_level: DAILY_REVISE_LEVEL,
            }
        );
        assert_eq!(harness.intents(), [register]);
        let accepted = harness.quest_states();
        assert_eq!(
            tasks(&harness).last_refresh,
            harness.world.resource::<WallClock>().now()
        );
        assert!(accepted.contains(&(DAILY_QUEST_STEP, QuestState::Unfinished)));
        let sent = harness.sent();
        let owner = of::<wire::WorldOwnerDailyTaskNotify>(&sent);
        assert_eq!(owner[0].task_list.len(), 2);
        let cities = of::<wire::DailyTaskUnlockedCitiesNotify>(&sent);
        assert_eq!(cities[0].unlocked_city_list, [1]);
        assert_eq!(
            of::<wire::DailyTaskDataNotify>(&sent)[0].score_reward_id,
            SCORE_PREVIEW.0
        );
    }

    #[test]
    fn a_city_quest_finished_as_a_guest_never_refreshes() {
        let mut harness = city_harness();
        visit_host(&mut harness);

        harness.push(QuestOp::Finish { quest: DAILY_CITY_QUEST });

        assert!(tasks(&harness).tasks.is_empty());
    }

    #[test]
    fn a_second_refresh_the_same_day_does_nothing() {
        let mut harness = refreshed();

        assert!(!try_refresh(
            &mut harness.world,
            harness.player,
            Tell::Client
        ));
        assert_eq!(tasks(&harness).refresh_times, 1);
    }

    #[test]
    fn a_refresh_the_next_day_cancels_the_quest_task_and_unregisters_scene_groups() {
        let mut harness = refreshed();
        let tomorrow = UnixMillis(harness.world.resource::<WallClock>().now().0 + 86_400_000);
        harness.world.resource_mut::<WallClock>().set(tomorrow);

        assert!(try_refresh(
            &mut harness.world,
            harness.player,
            Tell::Client
        ));
        harness.settle();

        let intents = harness.intents();
        assert!(
            intents[0].starts_with("UnregisterDailyTaskGroups"),
            "{intents:?}"
        );
        assert!(harness.book().quest(DAILY_QUEST_STEP).is_none());
    }

    #[test]
    fn a_refresh_stamped_on_a_later_day_holds_until_that_day_has_passed() {
        let mut harness = refreshed();
        let now = harness.world.resource::<WallClock>().now();
        let later = UnixMillis(now.0 + 2 * 86_400_000);
        let player = harness.player;
        harness
            .world
            .get_mut::<DailyTasks>(player)
            .unwrap()
            .last_refresh = later;

        let held = try_refresh(&mut harness.world, player, Tell::Client);
        let day_after = UnixMillis(later.0 + 86_400_000);
        harness.world.resource_mut::<WallClock>().set(day_after);
        let refreshed = try_refresh(&mut harness.world, player, Tell::Client);

        assert_eq!((held, refreshed), (false, true));
        assert_eq!(tasks(&harness).last_refresh, day_after);
    }

    #[test]
    fn a_refresh_past_the_custom_lists_draws_the_common_pool_of_the_open_city() {
        let mut harness = refreshed();
        let tomorrow = UnixMillis(harness.world.resource::<WallClock>().now().0 + 86_400_000);
        harness.world.resource_mut::<WallClock>().set(tomorrow);

        try_refresh(&mut harness.world, harness.player, Tell::Client);
        harness.settle();

        let held: Vec<u32> = tasks(&harness).tasks.keys().copied().collect();
        assert_eq!(held, [DAILY_COMMON]);
        assert_eq!(tasks(&harness).random_city, 1);
        assert_eq!(tasks(&harness).last_refresh, tomorrow);
        let owner = of::<wire::WorldOwnerDailyTaskNotify>(&harness.sent());
        assert_eq!(owner[0].task_list.len(), 1);
    }

    #[test]
    fn finish_actions_run_in_order_skip_an_unmet_cond_and_stop_at_a_failure() {
        let mut harness = refreshed();

        kill(&mut harness, DAILY_GROUP);
        kill(&mut harness, DAILY_GROUP);

        assert_eq!(var(&harness.world, harness.player, DAILY_SCENE, 0), 5);
        let held = tasks(&harness);
        assert!(held.sure_pool.is_empty());
        let possible: Vec<&BTreeSet<u32>> = held.possible_pools.iter().collect();
        assert_eq!(possible.len(), 5);
        assert_eq!(possible[1], &BTreeSet::from([DAILY_QUEST]));
        assert!(held.cycle_counts.is_empty());
    }

    #[test]
    fn a_finished_quest_task_counts_toward_its_cycle() {
        let mut harness = refreshed();
        let data = tables(&harness.world);
        let row = data.quest().daily.tasks.get(DAILY_QUEST).unwrap();

        add_progress(&mut harness.world, harness.player, row);
        harness.settle();

        let counts = &tasks(&harness).cycle_counts;
        assert_eq!(counts, &BTreeMap::from([(DAILY_QUEST, 1)]));
    }

    #[test]
    fn the_next_refresh_issues_the_sure_pool_then_the_front_possible_pool() {
        let mut harness = refreshed();
        let mut held = harness.world.get_mut::<DailyTasks>(harness.player).unwrap();
        held.sure_pool = BTreeSet::from([DAILY_QUEST]);
        held.possible_pools = VecDeque::from([
            BTreeSet::from([DAILY_SCENE]),
            BTreeSet::from([DAILY_COMMON]),
        ]);
        let tomorrow = UnixMillis(harness.world.resource::<WallClock>().now().0 + 86_400_000);
        harness.world.resource_mut::<WallClock>().set(tomorrow);

        try_refresh(&mut harness.world, harness.player, Tell::Client);
        harness.settle();

        let held = tasks(&harness);
        let issued: Vec<u32> = held.tasks.keys().copied().collect();
        assert_eq!(issued, [DAILY_SCENE, DAILY_QUEST]);
        assert!(held.sure_pool.is_empty());
        assert_eq!(
            held.possible_pools,
            VecDeque::from([BTreeSet::from([DAILY_COMMON])])
        );
    }

    #[test]
    fn a_kill_outside_the_task_groups_never_counts() {
        let mut harness = refreshed();

        kill(&mut harness, GroupId(1));

        assert_eq!(tasks(&harness).tasks[&DAILY_SCENE].progress, 0);
        assert!(harness.sent().is_empty());
    }

    #[test]
    fn kills_in_another_world_never_count() {
        let mut harness = refreshed();
        let mut facts = WorldFacts::of(&harness.world, harness.player);
        facts.in_own_world = false;
        harness.world.entity_mut(harness.player).insert(facts);

        kill(&mut harness, DAILY_GROUP);

        assert_eq!(tasks(&harness).tasks[&DAILY_SCENE].progress, 0);
    }

    #[test]
    fn finishing_a_task_notifies_progress_before_the_reward() {
        let mut harness = refreshed();

        kill(&mut harness, DAILY_GROUP);
        let first = harness.only_sent::<wire::DailyTaskProgressNotify>();
        kill(&mut harness, DAILY_GROUP);

        assert_eq!(first.info.unwrap().progress, 1);
        let sent = harness.sent();
        let done = wire::DailyTaskProgressNotify::try_from(sent[0].clone()).unwrap();
        let info = done.info.unwrap();
        assert!(info.is_finished);
        assert_eq!((info.progress, info.finish_progress), (2, 2));
        assert_eq!(tasks(&harness).finished_num, 1);
        assert_eq!(count(&harness.world, harness.player, MATERIAL), 1);
        assert!(of::<wire::ShowMessageNotify>(&sent).is_empty());
        let pending = harness.world.get::<PendingUnregister>(harness.player);
        assert!(pending.unwrap().0.contains_key(&DAILY_SCENE));
    }

    /// Whether a scene task finished after `before` others and `taken` stages got its reward.
    fn rewarded_after(before: u32, taken: u32) -> bool {
        let mut harness = refreshed();
        harness
            .world
            .get_mut::<DailyTasks>(harness.player)
            .unwrap()
            .finished_num = before;
        attendance_today(&mut harness, taken);

        kill(&mut harness, DAILY_GROUP);
        kill(&mut harness, DAILY_GROUP);

        assert_eq!(tasks(&harness).finished_num, before + 1);
        let messages = of::<wire::ShowMessageNotify>(&harness.sent());
        let withheld = messages
            .iter()
            .any(|message| message.msg_id == wire::SvrMsgId::DAILY_TASK_REWARD_MAX_NUM);
        let landed = count(&harness.world, harness.player, MATERIAL) == 1;
        assert_eq!(withheld, !landed);

        landed
    }

    #[test]
    fn a_reward_past_the_daily_max_is_withheld_with_a_message() {
        assert!(rewarded_after(3, 0));
        assert!(!rewarded_after(4, 0));
    }

    fn open_page(harness: &mut Harness) {
        open_state::set(&mut harness.world, harness.player, OpenStateId(4105), 1);
        harness.sent();
    }

    /// Today's claimed stages, dated now so the next use does not start a new day.
    fn attendance_today(harness: &mut Harness, taken: u32) {
        let now = harness.world.resource::<WallClock>().now();
        let mut tasks = harness.world.get_mut::<DailyTasks>(harness.player).unwrap();
        tasks.attendance.taken = taken;
        tasks.attendance.day = now;
    }

    fn earn(harness: &mut Harness, source: PointSource, times: u32) {
        for _ in 0..times {
            earn_attendance(&mut harness.world, harness.player, source);
        }
    }

    #[test]
    fn encounter_points_need_the_page_open() {
        let mut harness = refreshed();

        earn(&mut harness, PointSource::Quest, 1);
        let refused = take_attendance_reward(&mut harness.world, harness.player);

        assert_eq!(tasks(&harness).attendance.points, 0);
        assert_eq!(refused, Err(Retcode::DAILY_ATTENDANCE_NOT_OPEN));
    }

    #[test]
    fn a_claim_grants_one_commission_drop_per_stage() {
        let mut harness = refreshed();
        open_page(&mut harness);
        earn(&mut harness, PointSource::Quest, 4);

        let taken = take_attendance_reward(&mut harness.world, harness.player);

        assert_eq!(taken.map(|items| items.len()), Ok(2));
        assert_eq!(count(&harness.world, harness.player, MATERIAL), 2);
        let held = tasks(&harness);
        assert_eq!((held.attendance.taken, held.total_reward_num), (2, 2));
    }

    #[test]
    fn claimed_stages_reach_the_client_as_finished_commissions() {
        let mut harness = refreshed();
        let player = harness.player;
        open_page(&mut harness);
        earn(&mut harness, PointSource::Quest, 4);
        harness
            .world
            .get_mut::<DailyTasks>(player)
            .unwrap()
            .finished_num = 1;
        harness.sent();

        take_attendance_reward(&mut harness.world, player).unwrap();

        let sent = harness.sent();
        let told = of::<wire::DailyTaskDataNotify>(&sent);
        assert_eq!(told.last().map(|data| data.finished_num), Some(3));
        let owner = world_notify(&harness.world, player).unwrap();
        assert_eq!(owner.finished_daily_task_num, 3);
        assert_eq!(tasks(&harness).finished_num, 1);
    }

    #[test]
    fn a_claim_sends_the_bar_before_the_new_count_and_counts_a_commission_per_stage() {
        let mut harness = refreshed();
        let player = harness.player;
        open_page(&mut harness);
        open_state::set(&mut harness.world, player, PERSONAL_LINES_OPEN, 1);
        earn(&mut harness, PointSource::Quest, 4);
        harness.settle();
        harness.sent();

        take_attendance_reward(&mut harness.world, player).unwrap();
        let sent = kinds(&harness.sent());
        harness.settle();

        let bar = MessageKind::DailyAttendanceDataNotify;
        let count = MessageKind::DailyTaskDataNotify;
        assert!(sent.ends_with(&[bar, count]), "{sent:?}");
        let lines = harness.world.get::<PersonalLines>(player).unwrap();
        assert_eq!(lines.finished_daily_tasks, 2);
    }

    /// No city open, so no day issues a commission.
    fn without_commissions() -> Harness {
        let mut harness = Harness::new();
        open_page(&mut harness);
        harness.login();
        harness.sent();

        harness
    }

    fn claim_stages(harness: &mut Harness) {
        earn(harness, PointSource::Quest, 8);
        take_attendance_reward(&mut harness.world, harness.player).unwrap();
    }

    /// Out of the world and back in from the save.
    fn relog(harness: &mut Harness) {
        let registry = harness.registry.clone();
        let world = &mut harness.world;
        let envelope = registry.extract_player(world, UID).unwrap();
        harness.player = registry
            .restore_player(world, UID, &envelope, WorldRole::Owner)
            .unwrap();

        harness.login();
    }

    fn take_score(harness: &mut Harness) -> i32 {
        let ctx = harness.ctx();

        on_take_score_reward(&mut harness.world, &ctx, Default::default()).retcode
    }

    fn pass_a_day(harness: &mut Harness) {
        let tomorrow = UnixMillis(harness.world.resource::<WallClock>().now().0 + 86_400_000);
        harness.world.resource_mut::<WallClock>().set(tomorrow);
        reset_day(harness);
    }

    #[test]
    fn a_daily_reset_that_issues_no_commission_clears_the_client_s_finished_count() {
        let mut harness = without_commissions();
        claim_stages(&mut harness);
        harness.sent();

        pass_a_day(&mut harness);

        assert!(tasks(&harness).tasks.is_empty());
        let sent = harness.sent();
        let told = of::<wire::DailyTaskDataNotify>(&sent);
        assert_eq!(told.len(), 1, "{:?}", kinds(&sent));
        assert_eq!(told[0].finished_num, 0);
    }

    #[test]
    fn a_day_without_commissions_pays_the_score_reward_once_even_over_a_relog() {
        let mut harness = without_commissions();
        claim_stages(&mut harness);
        let claimed = count(&harness.world, harness.player, MATERIAL);

        let first = take_score(&mut harness);
        let again = take_score(&mut harness);
        relog(&mut harness);
        let after_login = take_score(&mut harness);

        assert_eq!(first, Retcode::SUCC.0);
        let taken = Retcode::DAILY_TAKS_HAS_TAKEN.0;
        assert_eq!((again, after_login), (taken, taken));
        let paid = count(&harness.world, harness.player, MATERIAL) - claimed;
        assert_eq!(paid, 1);

        pass_a_day(&mut harness);
        claim_stages(&mut harness);
        assert_eq!(take_score(&mut harness), Retcode::SUCC.0);
    }

    #[test]
    fn commissions_issued_after_the_score_reward_do_not_pay_it_again_that_day() {
        let mut harness = without_commissions();
        claim_stages(&mut harness);
        take_score(&mut harness);
        harness.push(QuestOp::Accept {
            quest: DAILY_CITY_QUEST,
            source: AcceptSource::Gm,
            gate: Gate::Skip,
        });
        harness.push(QuestOp::Finish { quest: DAILY_CITY_QUEST });

        let again = take_score(&mut harness);

        assert!(!tasks(&harness).tasks.is_empty());
        assert_eq!(again, Retcode::DAILY_TAKS_HAS_TAKEN.0);
    }

    #[test]
    fn claimed_stages_count_toward_the_commission_reward_cap() {
        assert!(rewarded_after(0, 3));
        assert!(!rewarded_after(0, 4));
    }

    #[test]
    fn claimed_stages_count_toward_the_score_reward() {
        let mut harness = refreshed();
        let player = harness.player;
        harness
            .world
            .get_mut::<DailyTasks>(player)
            .unwrap()
            .finished_num = 1;

        attendance_today(&mut harness, 1);
        let early = take_score_reward(&mut harness.world, player);
        attendance_today(&mut harness, 2);
        let taken = take_score_reward(&mut harness.world, player);

        assert_eq!(early, Err(Retcode::DAILY_TASK_NOT_FINISH));
        assert!(taken.is_ok());
    }

    #[test]
    fn a_gm_claim_takes_the_score_reward_once_the_day_is_done() {
        let mut harness = refreshed();
        let player = harness.player;
        let finish_num = DailyConsts::of(&tables(&harness.world)).finish_num;
        let finished = |harness: &mut Harness, num: u32| {
            let mut held = harness.world.get_mut::<DailyTasks>(harness.player).unwrap();
            held.finished_num = num;
        };

        finished(&mut harness, finish_num - 1);
        let early = claim_by_gm(&mut harness.world, player);
        let untaken = tasks(&harness).score_taken;
        finished(&mut harness, finish_num);
        let taken = claim_by_gm(&mut harness.world, player);
        let notified = of::<wire::DailyTaskScoreRewardNotify>(&harness.sent()).len();
        let again = claim_by_gm(&mut harness.world, player);

        assert_eq!(early, Err(Retcode::DAILY_TASK_NOT_FINISH));
        assert!(!untaken);
        assert!(taken.is_ok());
        assert!(tasks(&harness).score_taken);
        assert_eq!(notified, 1);
        assert_eq!(again, Err(Retcode::DAILY_TAKS_HAS_TAKEN));
    }

    #[test]
    fn points_reset_on_the_next_day() {
        let mut harness = refreshed();
        open_page(&mut harness);
        earn(&mut harness, PointSource::Quest, 9);
        attendance_today(&mut harness, 1);
        let tomorrow = UnixMillis(harness.world.resource::<WallClock>().now().0 + 86_400_000);
        harness.world.resource_mut::<WallClock>().set(tomorrow);

        earn(&mut harness, PointSource::Chest(GadgetId(70210011)), 1);

        let attendance = tasks(&harness).attendance;
        assert_eq!((attendance.points, attendance.taken), (100, 0));
        assert_eq!((attendance.long_term, attendance.day), (200, tomorrow));
    }

    #[test]
    fn points_dated_on_a_later_day_hold_until_that_day_has_passed() {
        let mut harness = refreshed();
        open_page(&mut harness);
        earn(&mut harness, PointSource::Quest, 9);
        harness.sent();
        let earned = tasks(&harness).attendance.points;
        let now = harness.world.resource::<WallClock>().now();
        let later = UnixMillis(now.0 + 2 * 86_400_000);
        let player = harness.player;
        harness
            .world
            .get_mut::<DailyTasks>(player)
            .unwrap()
            .attendance
            .day = later;

        renew_attendance(&mut harness.world, player);
        let held = tasks(&harness).attendance;
        let quiet = harness.sent().is_empty();
        let day_after = UnixMillis(later.0 + 86_400_000);
        harness.world.resource_mut::<WallClock>().set(day_after);
        renew_attendance(&mut harness.world, player);

        assert!(quiet);
        assert_eq!((held.points, held.day), (earned, later));
        let attendance = tasks(&harness).attendance;
        assert_eq!((attendance.points, attendance.day), (0, day_after));
    }

    #[test]
    fn a_finished_parent_quest_earns_points_but_a_commission_quest_does_not() {
        let mut harness = refreshed();
        open_page(&mut harness);
        let finished = |main_id| ParentQuestStateChanged {
            uid: UID,
            main_id,
            state: ParentQuestState::Finished,
        };

        on_parent_quest_changed(&mut harness.world, &finished(DAILY_MAIN));
        let after_commission = tasks(&harness).attendance.points;
        on_parent_quest_changed(&mut harness.world, &finished(MAIN));

        assert_eq!(after_commission, 0);
        assert_eq!(tasks(&harness).attendance.points, 200);
    }

    #[test]
    fn spent_resin_draws_stored_points_onto_the_bar_and_tells_the_client() {
        let mut harness = refreshed();
        open_page(&mut harness);
        earn(&mut harness, PointSource::Quest, 10);
        harness.sent();
        let lost = PlayerEvent {
            uid: UID,
            player: harness.player,
            kind: PlayerEventKind::ItemsLost {
                items: vec![ItemCount { item: Currency::Resin.item_id(), count: 30 }],
                reason: ActionReasonType::DUNGEON_STATUE_DROP,
            },
        };

        let mut drained = tasks(&harness).attendance;
        drained.points = 1000;
        harness
            .world
            .get_mut::<DailyTasks>(harness.player)
            .unwrap()
            .attendance = drained;

        on_items_lost(&mut harness.world, &lost);

        let attendance = tasks(&harness).attendance;
        assert_eq!((attendance.points, attendance.long_term), (1400, 0));
        let notify = harness.last_sent::<wire::DailyAttendanceDataNotify>();
        assert_eq!((notify.max_point, notify.point), (1600, 1400));
    }

    #[test]
    fn the_claim_request_answers_with_the_items_and_the_new_bar() {
        let mut harness = refreshed();
        open_page(&mut harness);
        earn(&mut harness, PointSource::Quest, 2);
        let ctx = harness.ctx();

        let rsp = on_take_attendance_reward(&mut harness.world, &ctx, Default::default());

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert_eq!(rsp.item_list.len(), 1);
        let sent = harness.sent();
        let bars = of::<wire::DailyAttendanceDataNotify>(&sent);
        let bar = bars.last().unwrap();
        assert_eq!((bar.point, bar.taken_reward_num), (400, 1));
    }

    #[test]
    fn the_bar_names_the_stage_reward_preview_for_the_player_level() {
        let mut harness = refreshed();
        open_page(&mut harness);

        earn(&mut harness, PointSource::Quest, 1);

        let notify = harness.last_sent::<wire::DailyAttendanceDataNotify>();
        assert_eq!(notify.reward_id, DAILY_PREVIEW.0);
    }

    #[test]
    fn the_flagged_score_claim_takes_open_stages_before_the_score_reward() {
        let mut harness = refreshed();
        open_page(&mut harness);
        harness
            .world
            .get_mut::<DailyTasks>(harness.player)
            .unwrap()
            .finished_num = 2;
        earn(&mut harness, PointSource::Quest, 2);
        let ctx = harness.ctx();
        let req = wire::TakeDailyTaskScoreRewardReq {
            is_claim_daily_attendance: true,
            ..Default::default()
        };

        let rsp = on_take_score_reward(&mut harness.world, &ctx, req);

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert!(rsp.is_claim_daily_attendance);
        assert_eq!(rsp.item_list.len(), 2);
        assert_eq!(tasks(&harness).attendance.taken, 1);
    }

    #[test]
    fn leaving_unregisters_a_finished_task_s_groups_at_once() {
        let mut harness = refreshed();
        kill(&mut harness, DAILY_GROUP);
        kill(&mut harness, DAILY_GROUP);
        harness.clear_events();

        on_leaving(&mut harness.world, harness.player);
        harness.settle();

        let intents = harness.intents();
        assert_eq!(intents.len(), 1);
        assert!(intents[0].starts_with("UnregisterDailyTaskGroups"));
    }

    // A login never unregisters; only a logout after the reconnect wait does.
    #[test]
    fn a_relogin_keeps_a_finished_task_s_groups_until_the_delay() {
        let mut harness = refreshed();
        kill(&mut harness, DAILY_GROUP);
        kill(&mut harness, DAILY_GROUP);
        harness.clear_events();

        on_login(&mut harness.world, harness.player);
        harness.settle();

        let intents = harness.intents();
        let unregister = "UnregisterDailyTaskGroups";
        assert!(!intents.iter().any(|intent| intent.starts_with(unregister)));
        let pending = harness.world.get::<PendingUnregister>(harness.player);
        assert_eq!(pending.unwrap().0.len(), 1);
    }

    #[test]
    fn the_score_reward_needs_enough_finished_tasks_and_is_taken_once() {
        let mut harness = refreshed();
        let player = harness.player;

        let finished = |harness: &mut Harness, num| {
            harness
                .world
                .get_mut::<DailyTasks>(player)
                .unwrap()
                .finished_num = num;
        };

        finished(&mut harness, 2);
        let early = take_score_reward(&mut harness.world, player);
        finished(&mut harness, 3);
        let taken = take_score_reward(&mut harness.world, player);
        let again = take_score_reward(&mut harness.world, player);

        assert_eq!(early, Err(Retcode::DAILY_TASK_NOT_FINISH));
        assert!(taken.is_ok());
        assert_eq!(again, Err(Retcode::DAILY_TAKS_HAS_TAKEN));
        assert_eq!(count(&harness.world, player, MATERIAL), 1);
        let notify = harness.last_sent::<wire::DailyTaskScoreRewardNotify>();
        assert_eq!(notify.reward_id, SCORE_PREVIEW.0);
    }

    #[test]
    fn a_score_reward_that_could_drop_a_forbidden_line_is_refused_whole_and_stays_taken() {
        let mut harness = refreshed();
        let player = harness.player;
        let held = [ItemCount { item: MATERIAL, count: 2 }];
        count_output(
            &mut harness.world,
            player,
            &held,
            ItemLimitType::DAILY_TASK_SCORE,
        );
        harness
            .world
            .get_mut::<DailyTasks>(player)
            .unwrap()
            .finished_num = 3;

        let refused = take_score_reward(&mut harness.world, player);
        let again = take_score_reward(&mut harness.world, player);

        assert_eq!(
            refused,
            Err(Retcode(wire::Retcode::ITEM_EXCEED_OUTPUT_LIMIT.0))
        );
        assert_eq!(again, Err(Retcode::DAILY_TAKS_HAS_TAKEN));
        assert_eq!(count(&harness.world, player, MATERIAL), 0);
    }

    #[test]
    fn a_var_write_past_the_var_count_or_on_an_unknown_task_is_refused() {
        let mut harness = refreshed();
        let player = harness.player;

        let past = set_var(&mut harness.world, player, DAILY_SCENE, 5, 1);
        let far = set_var(&mut harness.world, player, DAILY_SCENE, u32::MAX, 1);
        let unknown = set_var(&mut harness.world, player, 4242, 0, 1);

        assert_eq!((past, far), (Err(Retcode::FAIL), Err(Retcode::FAIL)));
        assert_eq!(unknown, Err(Retcode::FAIL));
        assert!(harness.sent().is_empty());
    }

    #[test]
    fn a_var_write_pads_the_list_and_tells_the_client() {
        let mut harness = refreshed();
        let player = harness.player;

        set_var(&mut harness.world, player, DAILY_SCENE, 2, 7).unwrap();
        harness.settle();

        let notify = harness.only_sent::<wire::TaskVarNotify>();
        assert_eq!(notify.task_var_list[0].key, DAILY_SCENE);
        assert_eq!(notify.task_var_list[0].value_list, [0, 0, 7]);
        let cx = CondCx {
            world: &harness.world,
            player,
            quest: QUEST,
            main: MAIN,
        };

        let scene = i64::from(DAILY_SCENE);
        assert!(daily_task_var_eq(&cx, &cond(&[scene, 2, 7])));
        assert!(daily_task_var_eq(&cx, &cond(&[scene, 4, 0])));
        assert!(daily_task_var_gt(&cx, &cond(&[scene, 2, -1])));
        assert!(!daily_task_var_lt(&cx, &cond(&[scene, 2, 7])));
        assert!(!daily_task_var_eq(&cx, &cond(&[scene, 2])));
    }

    #[test]
    fn the_inc_exec_adds_one_to_a_var_never_set() {
        let mut harness = refreshed();
        let task = DAILY_SCENE.to_string();

        run_exec(&mut harness, QUEST, MAIN, inc_daily_task_var, &[&task, "1"]).unwrap();
        run_exec(&mut harness, QUEST, MAIN, inc_daily_task_var, &[&task, "1"]).unwrap();
        run_exec(&mut harness, QUEST, MAIN, dec_daily_task_var, &[&task, "0"]).unwrap();

        assert_eq!(var(&harness.world, harness.player, DAILY_SCENE, 1), 2);
        assert_eq!(var(&harness.world, harness.player, DAILY_SCENE, 0), -1);
    }

    #[test]
    fn the_notify_exec_finishes_a_quest_task_only_from_a_finished_quest() {
        let mut harness = refreshed();
        let task = DAILY_QUEST.to_string();

        run_exec(
            &mut harness,
            DAILY_QUEST_STEP,
            MAIN,
            notify_daily_task,
            &[&task],
        )
        .unwrap();
        assert!(!tasks(&harness).tasks[&DAILY_QUEST].finished);
        run_exec(
            &mut harness,
            DAILY_CITY_QUEST,
            MAIN,
            notify_daily_task,
            &[&task],
        )
        .unwrap();

        assert!(tasks(&harness).tasks[&DAILY_QUEST].finished);
        assert_eq!(tasks(&harness).finished_num, 1);
    }

    #[test]
    fn the_filter_city_must_exist_and_be_open() {
        let mut harness = Harness::new();
        let player = harness.player;

        let missing = filter_city(&mut harness.world, player, 9);
        let closed = filter_city(&mut harness.world, player, 1);
        let cleared = filter_city(&mut harness.world, player, 0);

        assert_eq!(missing, Err(Retcode::NOT_FOUND_CONFIG));
        assert_eq!(closed, Err(Retcode::DAILY_TASK_FILTER_CITY_NOT_OPEN));
        assert_eq!(cleared, Ok(()));
        let mut open = refreshed();
        let player = open.player;
        assert_eq!(filter_city(&mut open.world, player, 1), Ok(()));
        assert_eq!(tasks(&open).filter_city, 1);
    }

    #[test]
    fn the_filter_city_rsp_echoes_the_requested_city_on_success_and_refusal() {
        let mut open = refreshed();
        let ctx = open.ctx();
        let request = |city_id| wire::DailyTaskFilterCityReq { city_id, ..Default::default() };

        let set = on_filter_city(&mut open.world, &ctx, request(1));
        let missing = on_filter_city(&mut open.world, &ctx, request(9));

        assert_eq!((set.retcode, set.city_id), (Retcode::SUCC.0, 1));
        assert_eq!(tasks(&open).filter_city, 1);
        assert_eq!(
            (missing.retcode, missing.city_id),
            (Retcode::NOT_FOUND_CONFIG.0, 9)
        );
        assert_eq!(tasks(&open).filter_city, 1);
    }

    /// `refreshed`, moved to the next day with the custom pool's first list due again.
    fn next_day() -> (Harness, UnixMillis) {
        let mut harness = refreshed();
        let tomorrow = UnixMillis(harness.world.resource::<WallClock>().now().0 + 86_400_000);
        harness.world.resource_mut::<WallClock>().set(tomorrow);
        harness
            .world
            .get_mut::<DailyTasks>(harness.player)
            .unwrap()
            .refresh_times = 0;
        harness.clear_events();

        (harness, tomorrow)
    }

    #[test]
    fn a_login_on_a_new_day_refreshes_and_sends_nothing_before_the_burst() {
        let (mut harness, tomorrow) = next_day();

        harness.login();

        assert_eq!(tasks(&harness).last_refresh, tomorrow);
        let held: Vec<u32> = tasks(&harness).tasks.keys().copied().collect();
        assert_eq!(held, [DAILY_SCENE, DAILY_QUEST]);
        let intents = harness.intents();
        assert!(
            intents
                .iter()
                .any(|intent| intent.starts_with("RegisterDailyTaskGroups")),
            "{intents:?}"
        );
        assert!(harness.sent().is_empty());
    }

    #[test]
    fn the_daily_refresh_event_refreshes_and_tells_the_client() {
        let (mut harness, tomorrow) = next_day();
        let refresh = PlayerEvent {
            uid: UID,
            player: harness.player,
            kind: PlayerEventKind::DailyRefresh { boundaries: 1 },
        };

        emit(&mut harness.world, refresh);
        harness.settle();

        assert_eq!(tasks(&harness).last_refresh, tomorrow);
        let owner = of::<wire::WorldOwnerDailyTaskNotify>(&harness.sent());
        assert_eq!(owner.len(), 1);
        assert_eq!(owner[0].task_list.len(), 2);
    }

    /// The harness player made a guest in `HOST`'s world, `HOST` logged in beside it.
    fn visit_host(harness: &mut Harness) {
        let envelope = SaveEnvelope::default();
        let registry = harness.registry.clone();
        registry
            .restore_player(&mut harness.world, HOST, &envelope, WorldRole::Owner)
            .unwrap();
        harness.world.resource_mut::<WorldOwner>().uid = HOST;

        let guest = WorldFacts {
            players: 2,
            in_own_world: false,
            is_host: false,
            ..WorldFacts::default()
        };

        harness.world.entity_mut(harness.player).insert(guest);

        harness.settle();
        harness.sent();
        harness.clear_events();
    }

    fn reset_day(harness: &mut Harness) {
        let refresh = PlayerEvent {
            uid: UID,
            player: harness.player,
            kind: PlayerEventKind::DailyRefresh { boundaries: 1 },
        };
        emit(&mut harness.world, refresh);
        harness.settle();
    }

    #[test]
    fn a_guest_refreshes_at_the_daily_reset_and_hears_only_its_own_data() {
        let (mut harness, tomorrow) = next_day();
        visit_host(&mut harness);
        let reward_max = DailyConsts::of(&harness.data()).reward_max;
        harness
            .world
            .get_mut::<DailyTasks>(harness.player)
            .unwrap()
            .finished_num = reward_max;

        reset_day(&mut harness);

        assert_eq!(tasks(&harness).last_refresh, tomorrow);
        assert_eq!(tasks(&harness).finished_num, 0);

        let intents = harness.intents();
        let groups = intents
            .iter()
            .filter(|intent| intent.contains("DailyTaskGroups"));
        assert_eq!(groups.count(), 0, "{intents:?}");

        let outbound = harness.world.resource_mut::<Outbox>().take();
        let to_host = outbound.iter().any(|out| out.to == Recipient::Player(HOST));
        assert!(!to_host);
        let sent: Vec<Packet> = outbound.into_iter().map(|out| out.packet).collect();
        assert_eq!(of::<wire::DailyTaskDataNotify>(&sent)[0].finished_num, 0);
        assert!(of::<wire::WorldOwnerDailyTaskNotify>(&sent).is_empty());
    }

    #[test]
    fn a_guest_past_yesterday_s_reward_cap_is_rewarded_after_the_daily_reset() {
        let (mut harness, tomorrow) = next_day();
        visit_host(&mut harness);
        let reward_max = DailyConsts::of(&harness.data()).reward_max;
        harness
            .world
            .get_mut::<DailyTasks>(harness.player)
            .unwrap()
            .finished_num = reward_max;
        reset_day(&mut harness);

        let host = harness.world.resource::<PlayerIndex>().get(HOST).unwrap();
        let task = tasks(&harness).tasks[&DAILY_SCENE];
        let mut held = harness.world.get_mut::<DailyTasks>(host).unwrap();
        held.tasks = BTreeMap::from([(DAILY_SCENE, task)]);
        held.last_refresh = tomorrow;

        for _ in 0..2 {
            let kill = DailyEvent::Monster {
                monster_id: MonsterId(21010101),
                config_id: ConfigId(1),
                group_id: DAILY_GROUP,
            };
            on_event(&mut harness.world, host, kill);
            harness.settle();
        }

        assert_eq!(tasks(&harness).finished_num, 1);
        assert_eq!(count(&harness.world, harness.player, MATERIAL), 1);
    }

    /// The guest back in its own world, alone, logging in there.
    fn go_home(harness: &mut Harness) {
        harness.world.resource_mut::<WorldOwner>().uid = UID;
        harness
            .world
            .entity_mut(harness.player)
            .insert(WorldFacts::default());
        harness.login();
    }

    #[test]
    fn a_guest_s_quest_commission_is_cancelled_and_accepted_again_at_the_daily_reset() {
        let (mut harness, _) = next_day();
        visit_host(&mut harness);

        reset_day(&mut harness);

        let cancelled = (DAILY_MAIN, ParentQuestState::Canceled);
        assert!(harness.parent_states().contains(&cancelled));
        let accepted = (DAILY_QUEST_STEP, QuestState::Unfinished);
        assert!(harness.quest_states().contains(&accepted));
        assert!(harness.book().quest(DAILY_QUEST_STEP).is_some());
    }

    /// `DAILY_MAIN` single-player, as one commission main is.
    fn single_mode_daily_main(harness: &mut Harness) {
        let mut quest = test_tables();
        let mains = quest.mains.iter().cloned().map(|mut main| {
            if main.id == DAILY_MAIN {
                main.active_mode = PlayMode::Single;
            }
            main
        });

        quest.mains = Table::from_rows("mains", mains.collect()).unwrap();
        let mut pack = test_pack();
        pack.set_quest(quest);
        harness.world.insert_resource(GameData(Arc::new(pack)));
    }

    #[test]
    fn a_guest_s_single_mode_quest_commission_waits_for_the_own_world_login() {
        let (mut harness, _) = next_day();
        single_mode_daily_main(&mut harness);
        visit_host(&mut harness);

        reset_day(&mut harness);
        let cancelled = (DAILY_MAIN, ParentQuestState::Canceled);
        assert!(harness.parent_states().contains(&cancelled));
        assert!(harness.book().quest(DAILY_QUEST_STEP).is_none());

        go_home(&mut harness);
        let accepted = harness.book().quest(DAILY_QUEST_STEP);
        assert_eq!(
            accepted.map(|quest| quest.state),
            Some(QuestState::Unfinished)
        );
    }

    #[test]
    fn finishing_the_score_talk_takes_the_score_reward_once() {
        let mut harness = refreshed();
        harness
            .world
            .get_mut::<DailyTasks>(harness.player)
            .unwrap()
            .finished_num = 3;
        let talk = |talk_id| TalkFinished { uid: UID, talk_id };

        emit(&mut harness.world, talk(TalkId(1)));
        harness.settle();
        let other = tasks(&harness).score_taken;
        emit(&mut harness.world, talk(DAILY_SCORE_TALK));
        harness.settle();
        emit(&mut harness.world, talk(DAILY_SCORE_TALK));
        harness.settle();

        assert!(!other);
        assert!(tasks(&harness).score_taken);
        assert_eq!(count(&harness.world, harness.player, MATERIAL), 1);
        let notifies = of::<wire::DailyTaskScoreRewardNotify>(&harness.sent());
        assert_eq!(notifies.len(), 1);
    }

    #[test]
    fn a_finished_task_s_groups_unregister_after_the_delay() {
        let mut harness = refreshed();
        kill(&mut harness, DAILY_GROUP);
        kill(&mut harness, DAILY_GROUP);
        harness.clear_events();
        let now = harness.world.resource::<WallClock>().now();
        let unregisters = |harness: &Harness| {
            let intents = harness.intents();
            let unregister = intents.iter();

            unregister
                .filter(|intent| intent.starts_with("UnregisterDailyTaskGroups"))
                .count()
        };

        let early = UnixMillis(now.0 + UNREGISTER_DELAY.as_millis() as u64 - 1);
        harness.world.resource_mut::<WallClock>().set(early);
        fire_due(&mut harness.world, &mut |_| {});
        harness.settle();
        let before = unregisters(&harness);
        let due = UnixMillis(now.0 + UNREGISTER_DELAY.as_millis() as u64);
        harness.world.resource_mut::<WallClock>().set(due);
        fire_due(&mut harness.world, &mut |_| {});
        harness.settle();

        assert_eq!((before, unregisters(&harness)), (0, 1));
        let pending = harness.world.get::<PendingUnregister>(harness.player);
        assert!(pending.unwrap().0.is_empty());
    }

    #[test]
    fn the_burst_sends_cities_data_vars_then_the_encounter_bar() {
        let mut harness = refreshed();
        open_page(&mut harness);

        notify_all(&mut harness.world, harness.player);

        let sent = harness.sent();
        let cities = of::<wire::DailyTaskUnlockedCitiesNotify>(&sent);
        assert_eq!(cities[0].unlocked_city_list, [1]);
        let kinds = kinds(&sent);
        assert_eq!(kinds.len(), 4, "{kinds:?}");
        assert!(wire::TaskVarNotify::try_from(sent[2].clone()).is_ok());
        let bar = wire::DailyAttendanceDataNotify::try_from(sent[3].clone()).unwrap();
        assert_eq!(bar.max_point, 1600);
    }

    #[test]
    fn gm_tasks_hold_each_known_id_once_with_its_level_reward() {
        let harness = Harness::new();
        let data = tables(&harness.world);

        let held = gm_tasks(
            &data.quest().daily,
            &[DAILY_QUEST, DAILY_SCENE, DAILY_QUEST],
            30,
        );

        let held = held.unwrap();
        let ids: Vec<u32> = held.keys().copied().collect();
        assert_eq!(ids, [DAILY_SCENE, DAILY_QUEST]);
        let task = held[&DAILY_QUEST];
        assert_eq!(
            (
                task.drop_id,
                task.preview_reward_id,
                task.progress,
                task.finished
            ),
            (DropId(MATERIAL.0), DAILY_PREVIEW, 0, false)
        );
    }

    #[test]
    fn gm_tasks_refuse_the_first_id_with_no_row() {
        let harness = Harness::new();
        let data = tables(&harness.world);

        let held = gm_tasks(&data.quest().daily, &[DAILY_SCENE, 9998, 9999], 30);

        assert_eq!(held, Err(SetTasksError::Unknown(9998)));
    }

    #[test]
    fn a_gm_set_cancels_the_old_tasks_and_starts_the_new_ones() {
        let mut harness = refreshed();

        let set = set_by_gm(&mut harness.world, harness.player, &[DAILY_COMMON]);
        harness.settle();

        assert_eq!(set, Ok(()));
        let held: Vec<u32> = tasks(&harness).tasks.keys().copied().collect();
        assert_eq!(held, [DAILY_COMMON]);
        assert!(harness.book().quest(DAILY_QUEST_STEP).is_none());
        let intents = harness.intents();
        assert!(
            intents[0].starts_with("UnregisterDailyTaskGroups"),
            "{intents:?}"
        );
        assert!(
            intents[1].starts_with("RegisterDailyTaskGroups"),
            "{intents:?}"
        );
        let owner = of::<wire::WorldOwnerDailyTaskNotify>(&harness.sent());
        assert_eq!(owner[0].task_list.len(), 1);
    }

    #[test]
    fn a_gm_set_quest_task_accepts_its_step_and_holds_past_a_same_day_login() {
        let mut harness = city_harness();
        let now = harness.world.resource::<WallClock>().now();

        let set = set_by_gm(&mut harness.world, harness.player, &[DAILY_QUEST]);
        harness.settle();
        harness.login();

        assert_eq!(set, Ok(()));
        let held: Vec<u32> = tasks(&harness).tasks.keys().copied().collect();
        assert_eq!(held, [DAILY_QUEST]);
        assert_eq!(tasks(&harness).last_refresh, now);
        assert_eq!(tasks(&harness).refresh_times, 0);
        let accepted = harness.quest_states();
        assert!(accepted.contains(&(DAILY_QUEST_STEP, QuestState::Unfinished)));
    }

    #[test]
    fn a_gm_set_is_refused_for_an_unknown_id_or_a_guest_and_keeps_the_tasks() {
        let mut harness = refreshed();
        let player = harness.player;

        let unknown = set_by_gm(&mut harness.world, player, &[DAILY_COMMON, 9999]);
        harness.world.resource_mut::<WorldOwner>().uid = Uid(99);
        let guest = set_by_gm(&mut harness.world, player, &[DAILY_COMMON]);

        assert_eq!(unknown, Err(SetTasksError::Unknown(9999)));
        assert_eq!(guest, Err(SetTasksError::NotOwnWorld));
        let held: Vec<u32> = tasks(&harness).tasks.keys().copied().collect();
        assert_eq!(held, [DAILY_SCENE, DAILY_QUEST]);
    }

    #[test]
    fn a_gm_set_keeps_every_var() {
        let mut harness = refreshed();
        let player = harness.player;
        set_var(&mut harness.world, player, DAILY_SCENE, 1, 1).unwrap();
        set_var(&mut harness.world, player, DAILY_QUEST, 0, 3).unwrap();

        set_by_gm(&mut harness.world, player, &[DAILY_COMMON]).unwrap();

        assert_eq!(tasks(&harness).vars[&DAILY_SCENE], [0, 1]);
        assert_eq!(tasks(&harness).vars[&DAILY_QUEST], [3]);
    }

    #[test]
    fn a_gm_reset_of_one_task_zeroes_only_its_vars() {
        let mut harness = refreshed();
        let player = harness.player;
        set_var(&mut harness.world, player, DAILY_SCENE, 1, 1).unwrap();
        set_var(&mut harness.world, player, DAILY_QUEST, 0, 3).unwrap();

        let reset = reset_vars_by_gm(&mut harness.world, player, Some(DAILY_SCENE));

        assert_eq!(reset, Ok(true));
        assert_eq!(tasks(&harness).vars[&DAILY_SCENE], [0, 0]);
        assert_eq!(tasks(&harness).vars[&DAILY_QUEST], [3]);
    }

    #[test]
    fn a_gm_reset_without_an_id_zeroes_every_task() {
        let mut harness = refreshed();
        let player = harness.player;
        set_var(&mut harness.world, player, DAILY_SCENE, 1, 1).unwrap();
        set_var(&mut harness.world, player, DAILY_QUEST, 0, 3).unwrap();

        let reset = reset_vars_by_gm(&mut harness.world, player, None);

        assert_eq!(reset, Ok(true));
        assert_eq!(tasks(&harness).vars[&DAILY_SCENE], [0, 0]);
        assert_eq!(tasks(&harness).vars[&DAILY_QUEST], [0]);
    }

    #[test]
    fn a_gm_reset_of_a_task_with_no_vars_changes_and_sends_nothing() {
        let mut harness = refreshed();
        let player = harness.player;
        set_var(&mut harness.world, player, DAILY_QUEST, 0, 3).unwrap();
        harness.settle();
        harness.sent();

        let reset = reset_vars_by_gm(&mut harness.world, player, Some(DAILY_SCENE));
        harness.settle();

        assert_eq!(reset, Ok(false));
        assert!(!tasks(&harness).vars.contains_key(&DAILY_SCENE));
        assert!(of::<wire::TaskVarNotify>(&harness.sent()).is_empty());
    }

    #[test]
    fn a_gm_reset_tells_the_client_each_zeroed_var() {
        let mut harness = refreshed();
        let player = harness.player;
        set_var(&mut harness.world, player, DAILY_SCENE, 1, 4).unwrap();
        harness.settle();
        harness.sent();

        reset_vars_by_gm(&mut harness.world, player, Some(DAILY_SCENE)).unwrap();
        harness.settle();

        let notifies = of::<wire::TaskVarNotify>(&harness.sent());
        let lists: Vec<_> = notifies
            .iter()
            .map(|notify| notify.task_var_list[0].value_list.clone())
            .collect();
        assert_eq!(lists, [vec![0, 4], vec![0, 0]]);
    }
}
