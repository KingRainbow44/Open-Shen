//! Official `GachaActivity`: stages of targets that build robots, and robots to furniture.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_player_core::item::{self, ActionReason};
use open_shen_player_watcher::{self as watcher, Step, WatcherConfig};
use open_shen_proto::game::activity_info::Detail;
use open_shen_proto::game::{
    ActionReasonType, GachaActivityDetailInfo, GachaActivityPercentNotify,
    GachaActivityTakeRewardReq, GachaActivityTakeRewardRsp, GachaStageData,
};
use open_shen_resources::{
    ActivityCondItem, GachaActivityTables, GachaBaseRow, GachaRobotKind, GachaRobotTrait,
    GachaTargetType, NewActivityCondType, NewActivityType, TypeName, WatcherTriggerType,
};
use open_shen_types::{ItemCount, ItemId, ItemLimitType, Retcode};
use tracing::debug;

use crate::cond::update_conds;
use crate::cond_exec::{self, CondAction};
use crate::dungeon_context::opening_of_type;
use crate::ids::ActivityId;
use crate::info::send_info;
use crate::kind::ActivityKind;
use crate::proto::{GachaActivityDetailBin, GachaStageBin};
use crate::quest_content::update_quest_content;
use crate::record::{Activities, CondState, read_detail, write_detail};

pub(crate) const KIND: ActivityKind = ActivityKind {
    on_pre_start,
    on_login,
    on_daily_refresh: send_info,
    cond,
    detail,
    ..ActivityKind::base(NewActivityType::Gacha)
};

const FIRST_STAGE: u32 = 1;
const FULL_PERCENT: u32 = 100;
/// Official `randWeightProduct` weighs the stage and the two before it.
const WEIGHED_STAGES: u32 = 3;

/// Official's unsaved `group_num_map_`, still full after a later robot cleared the saved counts.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
struct KeptFull(ActivityId);

/// Official `onPreStart`: every robot at 0, every stage closed, stage 1.
fn on_pre_start(world: &mut World, player: Entity, activity: ActivityId) {
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().gacha_activity;
    let detail = GachaActivityDetailBin {
        robot_nums: tables.robots.iter().map(|row| (row.robot_id, 0)).collect(),
        stages: tables
            .stages
            .iter()
            .map(|row| GachaStageBin {
                stage_id: row.stage_id,
                ..GachaStageBin::default()
            })
            .collect(),
        item_stage: FIRST_STAGE,
        ..GachaActivityDetailBin::default()
    };

    world.entity_mut(player).remove::<KeptFull>();
    write_detail(world, player, activity, &detail);
}

/// A record the base kind opened has no detail: official's start setup, then its met opens.
fn on_login(world: &mut World, player: Entity, activity: ActivityId) {
    let Some(record) = world
        .get::<Activities>(player)
        .and_then(|all| all.get(activity))
    else {
        return;
    };
    if !record.detail.is_empty() {
        return;
    }
    let met = record.conds_in(CondState::Met);

    on_pre_start(world, player, activity);

    let data = world.resource::<GameData>().0.clone();
    let rows = met
        .iter()
        .filter_map(|&cond| data.activity().conds.get(cond));
    for exec in rows.flat_map(|row| &row.meet_exec) {
        if let Ok(CondAction::OpenGachaStages(stages)) = cond_exec::parse(exec) {
            open_stages(world, player, activity, &stages);
        }
    }
}

/// Official `execAction`'s `OPEN_GACHA_STAGE`: a stage without an entry stops the exec.
pub(crate) fn open_stages(world: &mut World, player: Entity, activity: ActivityId, stages: &[u32]) {
    let Some(mut detail) = read_detail::<GachaActivityDetailBin>(world, player, activity) else {
        return;
    };
    for &stage_id in stages {
        let Some(stage) = stage_mut(&mut detail, stage_id) else {
            debug!("gacha {activity:?}: no stage {stage_id}, the open exec stops");
            write_detail(world, player, activity, &detail);
            return;
        };
        stage.is_open = true;
    }

    write_detail(world, player, activity, &detail);
    let _ = change_stage(world, player, Made::Nothing);
    send_info(world, player, activity);
}

/// Official `checkAndUpdate`; `quick_use` is the player's slotted quick-use widget.
pub fn update_target(
    world: &mut World,
    player: Entity,
    target_type: GachaTargetType,
    target_id: u32,
    quick_use: Option<ItemId>,
) {
    let Ok((activity, mut detail)) = opening(world, player) else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().gacha_activity;
    let Some(base) = tables.bases.get(activity.0) else {
        return;
    };
    let Some(stage) = tables.stages.get(detail.item_stage) else {
        return;
    };
    if quick_use != Some(base.material_id) || stage.target_type != target_type {
        return;
    }
    let Some(target) = tables.targets.get(target_id) else {
        return;
    };
    let Some(info) = tables.target_info(detail.item_stage, target_id) else {
        return;
    };
    let done = group_done(tables, &detail, info.group_id);
    let full = done >= info.need || kept_full(world, player, activity);
    if info.index != detail.sub_stage || full {
        return;
    }

    let elem_time = if target_type == GachaTargetType::Elem {
        base.elem_time
    } else {
        1
    };
    let added = elem_time.saturating_mul(target.scale).min(info.need - done);
    let item_stage = detail.item_stage;
    let stage_counts = stage_or_insert(&mut detail, item_stage);
    *stage_counts.target_nums.entry(target_id).or_default() += added;
    let group_finished = done + added >= info.need;
    if group_finished {
        detail.sub_stage = (detail.sub_stage + 1).min(info.group_count.saturating_sub(1));
    }
    write_detail(world, player, activity, &detail);

    if group_finished && info.task_content != 0 {
        update_quest_content(world, player, activity, info.task_content);
    }
    if stage.is_tech {
        let _ = change_stage(world, player, Made::Nothing);
    } else {
        let percent = sub_percent(tables, &detail);
        send_percent(world, player, &detail, percent);
    }
}

/// Official `calcWeightAndProduct`, `GachaActivityCreateRobotReq` (no 7.2 command id).
pub fn create_robot(world: &mut World, player: Entity) -> Result<u32, Retcode> {
    let (activity, mut detail) = opening(world, player)?;
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().gacha_activity;
    let stage = tables.stages.get(detail.item_stage).ok_or(Retcode::FAIL)?;
    let base = tables.bases.get(activity.0).ok_or(Retcode::FAIL)?;
    let tech_done = stage.is_tech && detail.robot_finish_num != 0;
    let full = kept_full(world, player, activity) || percent(tables, &detail) == FULL_PERCENT;
    if !stage.is_need_finish || tech_done || !full {
        return Err(Retcode::FAIL);
    }
    if room(base, &detail) == 0 {
        return Err(Retcode::GACHA_ACTIVITY_HAVE_ROBOT_LIMIT);
    }

    let robot = {
        let mut rng = world.resource_mut::<WorldRng>();
        pick_robot(tables, base, &mut detail, &mut rng)
    };
    let robot = robot.ok_or(Retcode::FAIL)?;
    *detail.robot_nums.entry(robot).or_default() += 1;
    detail.created_robots.push(robot);
    if let Err(at) = detail.got_robots.binary_search(&robot) {
        detail.got_robots.insert(at, robot);
    }
    let first = detail.robot_finish_num == 0;
    detail.robot_finish_num += 1;
    if first {
        detail.tech_robot_id = robot;
    } else {
        clear_weighed_stages(&mut detail);
        world.entity_mut(player).insert(KeptFull(activity));
    }
    write_detail(world, player, activity, &detail);

    if first {
        update_quest_content(world, player, activity, base.task_content_id);
        update_conds(world, player);
        send_info(world, player, activity);
    }
    watcher::report_with(
        world,
        player,
        WatcherTriggerType::GachaMakeRobotNum,
        &1,
        add,
    );
    watcher::report_with(world, player, WatcherTriggerType::GachaGetRobotNum, &1, add);
    let _ = change_stage(world, player, Made::Robot);
    Ok(robot)
}

/// Official `onTakeReward`, `GachaActivityTakeRewardReq` (base 621).
pub fn take_reward(
    world: &mut World,
    player: Entity,
    robots: &BTreeMap<u32, u32>,
) -> Result<(), Retcode> {
    let (activity, mut detail) = opening(world, player)?;
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().gacha_activity;
    let base = tables.bases.get(activity.0).ok_or(Retcode::FAIL)?;
    let converted: u32 = detail.rewarded_robot_nums.values().sum();
    if converted >= base.max_convert {
        return Err(Retcode::GACHA_ACTIVITY_HAVE_REWARD_LIMIT);
    }
    let mut furniture = Vec::with_capacity(robots.len());
    for (&robot, &count) in robots {
        let held = detail.robot_nums.get(&robot).copied();
        let row = tables.robots.get(robot);
        let (Some(held), Some(row)) = (held, row) else {
            return Err(Retcode::FAIL);
        };
        if count > held {
            return Err(Retcode::FAIL);
        }
        furniture.push(ItemCount {
            item: row.furniture_id,
            count,
        });
    }
    let reason = ActionReason::limited(
        ActionReasonType::GACHA_ACTIVITY_ROBOT_REWARD,
        ItemLimitType::ACTIVITY_GACHA,
    );
    item::check_grant(world, player, &furniture, reason).map_err(|code| Retcode(code.0))?;

    let mut total = 0_u32;
    for (&robot, &count) in robots {
        *detail.robot_nums.entry(robot).or_default() -= count;
        *detail.rewarded_robot_nums.entry(robot).or_default() += count;
        total = total.saturating_add(count);
    }
    write_detail(world, player, activity, &detail);
    item::grant(world, player, &furniture, reason);

    let kind = WatcherTriggerType::GachaConvertRobotNum;
    watcher::report_with(world, player, kind, &total, add);
    update_conds(world, player);
    send_info(world, player, activity);
    Ok(())
}

pub(crate) fn on_take_reward(
    world: &mut World,
    ctx: &HandlerCtx,
    req: GachaActivityTakeRewardReq,
) -> GachaActivityTakeRewardRsp {
    let robots: BTreeMap<u32, u32> = req.robot_num_map.into_iter().collect();
    let outcome = take_reward(world, ctx.player, &robots);

    match outcome {
        Ok(()) => GachaActivityTakeRewardRsp {
            robot_num_map: robots.into_iter().collect(),
            ..GachaActivityTakeRewardRsp::default()
        },
        Err(retcode) => GachaActivityTakeRewardRsp {
            retcode: retcode.0,
            ..GachaActivityTakeRewardRsp::default()
        },
    }
}

/// Official `resetStage`, `GachaActivityResetReq` (no 7.2 command id).
pub fn reset_stage(world: &mut World, player: Entity, stage_id: u32) -> Result<(), Retcode> {
    let (activity, mut detail) = opening(world, player)?;
    let tables = tables(world);
    let stage = tables.stages.get(stage_id).ok_or(Retcode::FAIL)?;
    if stage.is_tech || detail.item_stage < stage_id {
        return Err(Retcode::FAIL);
    }

    for stage in &mut detail.stages {
        if (stage_id..=detail.item_stage).contains(&stage.stage_id) {
            stage.target_nums.clear();
        }
    }
    detail.item_stage = stage_id;
    detail.sub_stage = 0;
    world.entity_mut(player).remove::<KeptFull>();
    write_detail(world, player, activity, &detail);

    send_percent(world, player, &detail, 0);
    send_info(world, player, activity);
    Ok(())
}

/// Official `itemStageChange(false)`, `GachaActivityNextStageReq` (no 7.2 command id).
pub fn next_stage(world: &mut World, player: Entity) -> Result<u32, Retcode> {
    change_stage(world, player, Made::Nothing)?;
    let (_, detail) = opening(world, player)?;

    Ok(detail.item_stage)
}

/// Whether the stage change follows a robot just made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Made {
    Nothing,
    Robot,
}

/// Official `itemStageChange`: at 100 percent into the open next stage, else a percent notify.
fn change_stage(world: &mut World, player: Entity, made: Made) -> Result<(), Retcode> {
    let (activity, mut detail) = opening(world, player)?;
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().gacha_activity;
    let stage = tables.stages.get(detail.item_stage).ok_or(Retcode::FAIL)?;
    if !kept_full(world, player, activity) && percent(tables, &detail) != FULL_PERCENT {
        let percent = sub_percent(tables, &detail);
        send_percent(world, player, &detail, percent);
        return Err(Retcode::FAIL);
    }
    let next = stage_mut(&mut detail, stage.next_stage_id).ok_or(Retcode::FAIL)?;
    let waits_for_robot = stage.is_need_finish && !stage.is_tech && made == Made::Nothing;
    if !next.is_open || waits_for_robot {
        send_percent(world, player, &detail, FULL_PERCENT);
        return Err(Retcode::FAIL);
    }

    let left = detail.item_stage;
    detail.item_stage = stage.next_stage_id;
    detail.sub_stage = 0;
    world.entity_mut(player).remove::<KeptFull>();
    write_detail(world, player, activity, &detail);

    let kind = WatcherTriggerType::GachaFinishStageId;
    watcher::report_with(world, player, kind, &left, finished_stage);
    send_percent(world, player, &detail, 0);
    update_conds(world, player);
    send_info(world, player, activity);
    Ok(())
}

/// Official `GachaFinishStageWatcher`: `param[0]` the stage left.
fn finished_stage(config: &WatcherConfig, stage_id: &u32) -> Option<Step> {
    (config.param(0) == Some(*stage_id)).then_some(Step::Add(1))
}

/// The robot watchers add the event's count, whatever their params.
fn add(_: &WatcherConfig, count: &u32) -> Option<Step> {
    Some(Step::Add(*count))
}

/// Official `guarProduct`, else `randWeightProduct`, then `finialProduct`.
fn pick_robot(
    tables: &GachaActivityTables,
    base: &GachaBaseRow,
    detail: &mut GachaActivityDetailBin,
    rng: &mut WorldRng,
) -> Option<u32> {
    let hidden = robots_of(tables, GachaRobotKind::Hidden);
    let robot = match guaranteed_hidden(base, detail, &hidden, rng) {
        Some(robot) => {
            detail.created_robots.clear();
            robot
        }
        None => streak_breaker(tables, base, detail, rng)
            .or_else(|| weighed_robot(tables, base, detail, rng))?,
    };
    if !hidden.contains(&robot) {
        return Some(robot);
    }

    detail.hidden_robot_finish_num += 1;
    match detail.hidden_robot_finish_num {
        1 => {
            detail.first_hidden_robot_id = robot;
            Some(robot)
        }
        // Official's second hidden robot is never the first one again.
        2 => pick_other(&hidden, detail.first_hidden_robot_id, rng),
        _ => Some(robot),
    }
}

/// Official `guarProduct`'s hidden half: none hidden among the newest few made.
fn guaranteed_hidden(
    base: &GachaBaseRow,
    detail: &GachaActivityDetailBin,
    hidden: &[u32],
    rng: &mut WorldRng,
) -> Option<u32> {
    let made = detail.created_robots.len();
    let first = usize::try_from(base.robot_hidden_first_guar_num).ok()?;
    let later = usize::try_from(base.robot_hidden_guar_num).ok()?;
    let checked = if made >= first && detail.hidden_robot_finish_num == 0 {
        first
    } else if made >= later {
        later
    } else {
        0
    };
    if checked == 0 {
        return None;
    }
    let mut newest = detail.created_robots.iter().rev().take(checked);
    if newest.any(|robot| hidden.contains(robot)) {
        return None;
    }

    pick_other(hidden, 0, rng)
}

/// Official `guarProduct`'s normal half: the newest few made all alike take another robot.
fn streak_breaker(
    tables: &GachaActivityTables,
    base: &GachaBaseRow,
    detail: &GachaActivityDetailBin,
    rng: &mut WorldRng,
) -> Option<u32> {
    let streak = usize::try_from(base.robot_guar_num).ok()?;
    if detail.created_robots.len() < streak {
        return None;
    }
    let mut newest = detail.created_robots.iter().rev().take(streak);
    // A streak of 0 is always met, as official's, so every robot is then a random normal one.
    let last = newest.next().copied().unwrap_or(0);
    if newest.any(|&robot| robot != last) {
        return None;
    }

    pick_other(&robots_of(tables, GachaRobotKind::Normal), last, rng)
}

/// Official `randWeightProduct` with its `robot_guar_rate` of 0, the only value 3.4 has.
fn weighed_robot(
    tables: &GachaActivityTables,
    base: &GachaBaseRow,
    detail: &GachaActivityDetailBin,
    rng: &mut WorldRng,
) -> Option<u32> {
    let mut traits = BTreeMap::new();
    for back in 0..WEIGHED_STAGES {
        let stage_id = detail.item_stage.wrapping_sub(back);
        if let Some((robot_trait, value)) = weigh_stage(tables, detail, stage_id, rng) {
            traits.insert(robot_trait, value);
        }
    }
    let value = |robot_trait| traits.get(&robot_trait).copied().unwrap_or(0);
    let shape = value(GachaRobotTrait::Shape);
    let roll = rng.below(FULL_PERCENT);
    let robot = if roll < base.robot_hidden_guar_rate {
        tables
            .robots
            .iter()
            .find(|row| row.kind == GachaRobotKind::Hidden && row.shape_list.contains(&shape))
    } else {
        let (color, action) = (
            value(GachaRobotTrait::Color),
            value(GachaRobotTrait::Action),
        );
        tables.robots.iter().find(|row| {
            row.kind != GachaRobotKind::Hidden
                && row.shape_list.contains(&shape)
                && row.color_list.contains(&color)
                && row.action_list.contains(&action)
        })
    };

    robot.map(|row| row.robot_id)
}

/// Official `randWeightProduct`'s lambda: the first target's trait, a value by count and weight.
fn weigh_stage(
    tables: &GachaActivityTables,
    detail: &GachaActivityDetailBin,
    stage_id: u32,
    rng: &mut WorldRng,
) -> Option<(GachaRobotTrait, u32)> {
    let stage = detail
        .stages
        .iter()
        .find(|stage| stage.stage_id == stage_id)?;
    let mut robot_trait = None;
    let mut weights = BTreeMap::<u32, u32>::new();
    for (&target_id, &count) in &stage.target_nums {
        let Some(target) = tables.targets.get(target_id) else {
            continue;
        };
        robot_trait.get_or_insert(target.robot_trait);
        let weight = weights.entry(target.robot_num).or_default();
        *weight = weight.saturating_add(target.weight.saturating_mul(count));
    }
    let weights: Vec<(u32, u32)> = weights.into_iter().collect();
    let value = rng.pick_weighted(&weights).copied().unwrap_or(0);

    Some((robot_trait?, value))
}

/// A uniform pick among `ids` other than `except`, as official's pick of two then the other.
fn pick_other(ids: &[u32], except: u32, rng: &mut WorldRng) -> Option<u32> {
    let others: Vec<u32> = ids.iter().copied().filter(|&id| id != except).collect();
    let count = u32::try_from(others.len()).ok()?;
    if count == 0 {
        return None;
    }

    others.get(usize::try_from(rng.below(count)).ok()?).copied()
}

fn robots_of(tables: &GachaActivityTables, kind: GachaRobotKind) -> Vec<u32> {
    let rows = tables.robots.iter().filter(|row| row.kind == kind);
    rows.map(|row| row.robot_id).collect()
}

/// A later robot clears the counts of the stage and the two before it.
fn clear_weighed_stages(detail: &mut GachaActivityDetailBin) {
    let current = detail.item_stage;
    for stage in &mut detail.stages {
        if current.wrapping_sub(stage.stage_id) < WEIGHED_STAGES {
            stage.target_nums.clear();
        }
    }
}

/// Official `getCanRecvRobotNum`: room under `robot_limit`.
fn room(base: &GachaBaseRow, detail: &GachaActivityDetailBin) -> u32 {
    let held = detail
        .robot_nums
        .values()
        .fold(0_u32, |sum, &count| sum.saturating_add(count));
    base.robot_limit.saturating_sub(held)
}

fn kept_full(world: &World, player: Entity, activity: ActivityId) -> bool {
    world.get::<KeptFull>(player) == Some(&KeptFull(activity))
}

/// Official's unsaved `group_num_map_`: the current stage's counts of the group's targets.
fn group_done(tables: &GachaActivityTables, detail: &GachaActivityDetailBin, group_id: u32) -> u32 {
    let item_stage = detail.item_stage;
    let Some(stage) = detail
        .stages
        .iter()
        .find(|stage| stage.stage_id == item_stage)
    else {
        return 0;
    };
    let in_group = stage.target_nums.iter().filter(|&(&target_id, _)| {
        let info = tables.target_info(item_stage, target_id);
        info.is_some_and(|info| info.group_id == group_id)
    });

    in_group.fold(0_u32, |sum, (_, &count)| sum.saturating_add(count))
}

/// Official `calcPercent`: every group of the current stage.
fn percent(tables: &GachaActivityTables, detail: &GachaActivityDetailBin) -> u32 {
    let Some(stage) = tables.stages.get(detail.item_stage) else {
        return 0;
    };
    if stage.group_num_list.len() < stage.group_id_list.len() {
        return 0;
    }
    let done = stage.group_id_list.iter().fold(0_u32, |sum, &group| {
        sum.saturating_add(group_done(tables, detail, group))
    });
    let need = stage.group_num_list[..stage.group_id_list.len()]
        .iter()
        .fold(0_u32, |sum, &need| sum.saturating_add(need));

    ratio(done, need)
}

/// Official `calcSubPercent`: the sub stage's group.
fn sub_percent(tables: &GachaActivityTables, detail: &GachaActivityDetailBin) -> u32 {
    let Some(stage) = tables.stages.get(detail.item_stage) else {
        return 0;
    };
    let Ok(index) = usize::try_from(detail.sub_stage) else {
        return 0;
    };
    let (Some(&group), Some(&need)) = (
        stage.group_id_list.get(index),
        stage.group_num_list.get(index),
    ) else {
        return 0;
    };

    ratio(group_done(tables, detail, group), need)
}

fn ratio(done: u32, need: u32) -> u32 {
    if need == 0 {
        return 0;
    }
    if done >= need {
        return FULL_PERCENT;
    }

    u32::try_from(u64::from(done) * u64::from(FULL_PERCENT) / u64::from(need)).unwrap_or(0)
}

/// Official `sendNotifyToClient`: a tech stage lists only the sub stage's targets.
fn send_percent(world: &mut World, player: Entity, detail: &GachaActivityDetailBin, percent: u32) {
    let tables = tables(world);
    let Some(stage) = tables.stages.get(detail.item_stage) else {
        return;
    };
    let current = detail
        .stages
        .iter()
        .find(|entry| entry.stage_id == detail.item_stage);
    let counts = current
        .map(|entry| entry.target_nums.clone())
        .unwrap_or_default();
    let listed = counts.into_iter().filter(|&(target_id, _)| {
        let info = tables.target_info(detail.item_stage, target_id);
        !stage.is_tech || info.is_some_and(|info| info.index == detail.sub_stage)
    });
    let notify = GachaActivityPercentNotify {
        target_num_map: listed.collect(),
        percent,
        sub_item_stage: detail.sub_stage,
        item_stage: detail.item_stage,
        ..GachaActivityPercentNotify::default()
    };

    crate::send_to(world, player, notify);
}

/// Official `checkCondIsMeet`'s `GACHA_CAN_CREATE_ROBOT`: room to convert and a robot held.
fn cond(
    world: &World,
    player: Entity,
    activity: ActivityId,
    item: &ActivityCondItem,
) -> Option<bool> {
    if item.cond_type != TypeName::Known(NewActivityCondType::GachaCanCreateRobot) {
        return None;
    }
    let detail = read_detail::<GachaActivityDetailBin>(world, player, activity)?;
    let Some(base) = tables(world).bases.get(activity.0) else {
        return Some(false);
    };
    let converted: u32 = detail.rewarded_robot_nums.values().sum();
    let held = detail.robot_nums.values().any(|&count| count != 0);

    Some(converted < base.max_convert && held)
}

/// Official `toClient`.
fn detail(world: &World, player: Entity, activity: ActivityId) -> Option<Detail> {
    let saved = read_detail::<GachaActivityDetailBin>(world, player, activity)?;
    let stages = saved.stages.iter().map(|stage| GachaStageData {
        stage_id: stage.stage_id,
        is_open: stage.is_open,
        target_num_map: stage.target_nums.clone(),
        ..GachaStageData::default()
    });

    Some(Detail::GachaInfo(GachaActivityDetailInfo {
        robot_num_map: saved.robot_nums.clone(),
        gacha_stage_data_list: stages.collect(),
        have_reward_robot_num_map: saved.rewarded_robot_nums.clone(),
        have_get_robot_list: saved.got_robots.clone(),
        robot_finish_num: saved.robot_finish_num,
        tech_create_robot_id: saved.tech_robot_id,
        ..GachaActivityDetailInfo::default()
    }))
}

/// Official's handlers answer `ACTIVITY_CLOSE` (860) when no gacha activity is opening.
fn opening(world: &World, player: Entity) -> Result<(ActivityId, GachaActivityDetailBin), Retcode> {
    let opening = opening_of_type(world, player, NewActivityType::Gacha);
    let (activity, _) = opening.ok_or(Retcode::ACTIVITY_CLOSE)?;
    let detail = read_detail(world, player, activity).unwrap_or_default();
    Ok((activity, detail))
}

fn stage_mut(detail: &mut GachaActivityDetailBin, stage_id: u32) -> Option<&mut GachaStageBin> {
    let stages = detail.stages.iter_mut();
    stages.into_iter().find(|stage| stage.stage_id == stage_id)
}

/// Official's `stage_data_map_[item_stage_]` makes the entry it lacks.
fn stage_or_insert(detail: &mut GachaActivityDetailBin, stage_id: u32) -> &mut GachaStageBin {
    let stages = &mut detail.stages;
    let at = match stages.binary_search_by_key(&stage_id, |stage| stage.stage_id) {
        Ok(at) => at,
        Err(at) => {
            let fresh = GachaStageBin {
                stage_id,
                ..GachaStageBin::default()
            };
            stages.insert(at, fresh);
            at
        }
    };
    &mut stages[at]
}

fn tables(world: &World) -> &GachaActivityTables {
    &world.resource::<GameData>().0.activity().gacha_activity
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{
        ActivityCondExec, ActivityCondRow, NewActivityActionType, NewActivityRow, ResourcePack,
        Table,
    };
    use open_shen_types::UnixMillis;

    use super::*;
    use crate::record::{Activities, CondState};
    use crate::testing::{
        COND_GACHA_ROBOT, DAY_MS, GACHA, GACHA_CONVERT_WATCHER, GACHA_ELEM, GACHA_FURNITURE,
        GACHA_GATHER, GACHA_GATHER_B, GACHA_GET_WATCHER, GACHA_HIDDEN_ROBOTS, GACHA_MAKE_WATCHER,
        GACHA_MONSTER, GACHA_NORMAL_ROBOT, GACHA_OTHER_ROBOT, GACHA_STAGE_TASKS,
        GACHA_STAGE_WATCHER, GACHA_TASK, GACHA_WIDGET, Harness, NOW, activity_tables, test_pack,
    };

    const ACTIVITY: ActivityId = ActivityId(GACHA);
    const COND_STAGE_LEFT: u32 = 5_080_040;

    fn saved(harness: &Harness) -> GachaActivityDetailBin {
        read_detail(&harness.world, harness.player, ACTIVITY).unwrap()
    }

    fn save(harness: &mut Harness, detail: &GachaActivityDetailBin) {
        let player = harness.player;
        write_detail(&mut harness.world, player, ACTIVITY, detail);
    }

    fn hit_with(harness: &mut Harness, target: (GachaTargetType, u32), quick_use: Option<ItemId>) {
        let player = harness.player;
        let (target_type, target_id) = target;
        update_target(
            &mut harness.world,
            player,
            target_type,
            target_id,
            quick_use,
        );
        harness.settle();
    }

    fn hit(harness: &mut Harness, target_type: GachaTargetType, target_id: u32) {
        hit_with(harness, (target_type, target_id), Some(GACHA_WIDGET));
    }

    fn make(harness: &mut Harness) -> Result<u32, Retcode> {
        let player = harness.player;
        let made = create_robot(&mut harness.world, player);
        harness.settle();
        made
    }

    fn next(harness: &mut Harness) -> Result<u32, Retcode> {
        let player = harness.player;
        let moved = next_stage(&mut harness.world, player);
        harness.settle();
        moved
    }

    fn reset(harness: &mut Harness, stage_id: u32) -> Result<(), Retcode> {
        let player = harness.player;
        let reset = reset_stage(&mut harness.world, player, stage_id);
        harness.settle();
        reset
    }

    /// Stage 1 and 2's targets, leaving the player on stage 3.
    fn reach_stage_three(harness: &mut Harness) {
        hit(harness, GachaTargetType::Gather, GACHA_GATHER);
        hit(harness, GachaTargetType::Gather, GACHA_GATHER);
        hit(harness, GachaTargetType::Gather, GACHA_GATHER_B);
        hit(harness, GachaTargetType::Elem, GACHA_ELEM);
        hit(harness, GachaTargetType::Elem, GACHA_ELEM);
    }

    /// Every tech stage done, stage 3 full and waiting for the first robot.
    fn finish_tech_stages(harness: &mut Harness) {
        reach_stage_three(harness);
        hit(harness, GachaTargetType::Monster, GACHA_MONSTER);
    }

    fn day_three(harness: &mut Harness) {
        harness.advance_to(UnixMillis(NOW.0 + 2 * DAY_MS));
    }

    fn opened(detail: &GachaActivityDetailBin) -> Vec<u32> {
        let open = detail.stages.iter().filter(|stage| stage.is_open);
        open.map(|stage| stage.stage_id).collect()
    }

    fn counts(detail: &GachaActivityDetailBin, stage_id: u32) -> BTreeMap<u32, u32> {
        let stage = detail
            .stages
            .iter()
            .find(|stage| stage.stage_id == stage_id);
        stage
            .map(|stage| stage.target_nums.clone())
            .unwrap_or_default()
    }

    fn last_percent(harness: &mut Harness) -> GachaActivityPercentNotify {
        let sent = harness.sent_of::<GachaActivityPercentNotify>();
        sent.last().cloned().expect("a percent notify")
    }

    /// The saved detail on stage 6 with every stage open and `robots` held.
    fn on_loop_stage(harness: &mut Harness, robots: &[(u32, u32)]) -> GachaActivityDetailBin {
        let mut detail = saved(harness);
        for stage in &mut detail.stages {
            stage.is_open = true;
        }
        detail.robot_nums.extend(robots.iter().copied());
        detail.item_stage = 6;
        detail.robot_finish_num = 1;
        for (stage_id, target_id, count) in [(4, GACHA_GATHER, 1), (5, GACHA_ELEM, 2)] {
            stage_or_insert(&mut detail, stage_id)
                .target_nums
                .insert(target_id, count);
        }
        stage_or_insert(&mut detail, 6)
            .target_nums
            .insert(GACHA_MONSTER, 2);
        save(harness, &detail);
        detail
    }

    /// The fixture with a cond opening stage 4 once stage 1's watcher finishes.
    fn stage_watcher_pack() -> ResourcePack {
        let mut tables = activity_tables();
        let mut conds: Vec<ActivityCondRow> = tables.conds.iter().cloned().collect();
        conds.push(ActivityCondRow {
            cond_id: COND_STAGE_LEFT,
            items: vec![ActivityCondItem {
                cond_type: TypeName::Known(NewActivityCondType::FinishWatcher),
                params: vec![GACHA_STAGE_WATCHER.to_string().into()],
            }],
            meet_exec: vec![ActivityCondExec {
                exec_type: TypeName::Known(NewActivityActionType::OpenGachaStage),
                param: vec!["4".into()],
            }],
            ..ActivityCondRow::default()
        });
        tables.conds = Table::from_rows("conds", conds).unwrap();

        let mut activities: Vec<NewActivityRow> = tables.activities.iter().cloned().collect();
        let gacha = activities.iter_mut().find(|row| row.activity_id == GACHA);
        gacha.unwrap().cond_group.push(COND_STAGE_LEFT);
        tables.activities = Table::from_rows("activities", activities).unwrap();

        let mut pack = test_pack();
        pack.set_activity(tables);
        pack
    }

    fn quest_count(harness: &Harness, key: u32) -> u32 {
        let contents = harness.record(GACHA).quest_contents;
        contents.get(&key).copied().unwrap_or(0)
    }

    #[test]
    fn a_started_record_holds_every_robot_and_stage_at_stage_one() {
        let harness = Harness::open(GACHA);

        let detail = saved(&harness);
        let robots: Vec<(u32, u32)> = detail.robot_nums.into_iter().collect();
        let [first_hidden, second_hidden] = GACHA_HIDDEN_ROBOTS;
        let zeroes = [
            GACHA_NORMAL_ROBOT,
            GACHA_OTHER_ROBOT,
            first_hidden,
            second_hidden,
        ];
        assert_eq!(robots, zeroes.map(|robot| (robot, 0)));
        let stage_ids: Vec<u32> = detail.stages.iter().map(|stage| stage.stage_id).collect();
        assert_eq!(stage_ids, [1, 2, 3, 4, 5, 6]);
        assert_eq!((detail.item_stage, detail.sub_stage), (1, 0));
    }

    #[test]
    fn a_record_the_base_kind_opened_gets_the_start_setup_and_its_met_opens_on_login() {
        let mut harness = Harness::open(GACHA);
        let mut activities = harness.world.get_mut::<Activities>(harness.player).unwrap();
        activities
            .records
            .get_mut(&ACTIVITY)
            .unwrap()
            .detail
            .clear();

        harness.relog();

        let detail = saved(&harness);
        assert_eq!((detail.item_stage, detail.robot_nums.len()), (1, 4));
        assert_eq!(opened(&detail), [1, 2, 3]);
        hit(&mut harness, GachaTargetType::Gather, GACHA_GATHER);
        harness.relog();
        assert_eq!(
            counts(&saved(&harness), 1),
            BTreeMap::from([(GACHA_GATHER, 1)])
        );
    }

    #[test]
    fn the_open_stage_exec_opens_its_stages_and_moves_a_finished_stage() {
        let mut harness = Harness::open(GACHA);
        assert_eq!(opened(&saved(&harness)), [1, 2, 3]);
        finish_tech_stages(&mut harness);
        assert_eq!(make(&mut harness), Ok(GACHA_NORMAL_ROBOT));
        assert_eq!(saved(&harness).item_stage, 3);

        day_three(&mut harness);

        let detail = saved(&harness);
        assert_eq!(opened(&detail), [1, 2, 3, 4, 5, 6]);
        assert_eq!(detail.item_stage, 4);
    }

    #[test]
    fn an_open_exec_stops_at_a_stage_without_an_entry() {
        let mut harness = Harness::open(GACHA);
        let player = harness.player;

        open_stages(&mut harness.world, player, ACTIVITY, &[4, 99, 5]);

        assert_eq!(opened(&saved(&harness)), [1, 2, 3, 4]);
    }

    #[test]
    fn a_target_counts_only_with_the_widget_slotted_in_its_stage_and_sub_stage() {
        let mut harness = Harness::open(GACHA);
        let gather = (GachaTargetType::Gather, GACHA_GATHER);
        hit_with(&mut harness, gather, None);
        hit_with(&mut harness, gather, Some(ItemId(GACHA_WIDGET.0 + 1)));
        hit(&mut harness, GachaTargetType::Elem, GACHA_ELEM);
        hit(&mut harness, GachaTargetType::Gather, GACHA_GATHER_B);
        hit(&mut harness, GachaTargetType::Gather, 999);
        assert!(counts(&saved(&harness), 1).is_empty());

        hit(&mut harness, GachaTargetType::Gather, GACHA_GATHER);

        assert_eq!(
            counts(&saved(&harness), 1),
            BTreeMap::from([(GACHA_GATHER, 1)])
        );
        let percent = last_percent(&mut harness);
        assert_eq!((percent.item_stage, percent.sub_item_stage), (1, 0));
        assert_eq!(percent.percent, 50);
        assert_eq!(percent.target_num_map, BTreeMap::from([(GACHA_GATHER, 1)]));
    }

    #[test]
    fn a_finished_group_steps_the_sub_stage_and_counts_its_task_content() {
        let mut harness = Harness::open(GACHA);

        hit(&mut harness, GachaTargetType::Gather, GACHA_GATHER);
        hit(&mut harness, GachaTargetType::Gather, GACHA_GATHER);
        hit(&mut harness, GachaTargetType::Gather, GACHA_GATHER);

        let detail = saved(&harness);
        assert_eq!(detail.sub_stage, 1);
        assert_eq!(counts(&detail, 1), BTreeMap::from([(GACHA_GATHER, 2)]));
        assert_eq!(quest_count(&harness, GACHA_STAGE_TASKS[0]), 1);
        let percent = last_percent(&mut harness);
        assert_eq!((percent.sub_item_stage, percent.percent), (1, 0));
        assert!(percent.target_num_map.is_empty());
    }

    #[test]
    fn a_finished_tech_stage_moves_to_the_next_open_stage_and_reports_it() {
        let mut harness = Harness::open(GACHA);
        hit(&mut harness, GachaTargetType::Gather, GACHA_GATHER);
        hit(&mut harness, GachaTargetType::Gather, GACHA_GATHER);

        hit(&mut harness, GachaTargetType::Gather, GACHA_GATHER_B);

        let detail = saved(&harness);
        assert_eq!((detail.item_stage, detail.sub_stage), (2, 0));
        assert_eq!(quest_count(&harness, GACHA_STAGE_TASKS[1]), 1);
        assert_eq!(harness.watcher_cur(GACHA_STAGE_WATCHER), 1);
        let percent = last_percent(&mut harness);
        assert_eq!((percent.item_stage, percent.percent), (2, 0));

        hit(&mut harness, GachaTargetType::Elem, GACHA_ELEM);
        assert_eq!(
            counts(&saved(&harness), 2),
            BTreeMap::from([(GACHA_ELEM, 2)])
        );
        hit(&mut harness, GachaTargetType::Elem, GACHA_ELEM);
        hit(&mut harness, GachaTargetType::Monster, GACHA_MONSTER);

        let detail = saved(&harness);
        assert_eq!(detail.item_stage, 3);
        assert_eq!(counts(&detail, 3), BTreeMap::from([(GACHA_MONSTER, 2)]));
        assert_eq!(quest_count(&harness, GACHA_STAGE_TASKS[3]), 1);
        assert_eq!(last_percent(&mut harness).percent, FULL_PERCENT);
    }

    #[test]
    fn the_first_robot_counts_the_task_content_and_is_the_tech_robot() {
        let mut harness = Harness::open(GACHA);
        finish_tech_stages(&mut harness);

        assert_eq!(make(&mut harness), Ok(GACHA_NORMAL_ROBOT));

        let detail = saved(&harness);
        assert_eq!(detail.robot_nums[&GACHA_NORMAL_ROBOT], 1);
        assert_eq!(detail.got_robots, [GACHA_NORMAL_ROBOT]);
        assert_eq!(detail.created_robots, [GACHA_NORMAL_ROBOT]);
        assert_eq!(
            (detail.robot_finish_num, detail.tech_robot_id),
            (1, GACHA_NORMAL_ROBOT)
        );
        assert_eq!(counts(&detail, 3), BTreeMap::from([(GACHA_MONSTER, 2)]));
        assert_eq!(quest_count(&harness, GACHA_TASK), 1);
        assert_eq!(harness.watcher_cur(GACHA_MAKE_WATCHER), 1);
        assert_eq!(harness.watcher_cur(GACHA_GET_WATCHER), 1);
        let met = harness.record(GACHA).conds_in(CondState::Met);
        assert!(met.contains(&COND_GACHA_ROBOT));
        assert_eq!(make(&mut harness), Err(Retcode::FAIL));
    }

    #[test]
    fn a_robot_is_refused_by_officials_checks() {
        let mut closed = Harness::new();
        assert_eq!(make(&mut closed), Err(Retcode::ACTIVITY_CLOSE));
        let mut harness = Harness::open(GACHA);
        assert_eq!(make(&mut harness), Err(Retcode::FAIL));
        reach_stage_three(&mut harness);
        assert_eq!(make(&mut harness), Err(Retcode::FAIL));

        on_loop_stage(&mut harness, &[(GACHA_NORMAL_ROBOT, 4)]);

        let limit = Retcode::GACHA_ACTIVITY_HAVE_ROBOT_LIMIT;
        assert_eq!(make(&mut harness), Err(limit));
    }

    #[test]
    fn the_guarantees_pick_a_hidden_robot_and_break_a_normal_streak() {
        let harness = Harness::open(GACHA);
        let data = harness.world.resource::<GameData>().0.clone();
        let tables = &data.activity().gacha_activity;
        let base = tables.bases.get(GACHA).unwrap();
        let mut rng = WorldRng::from_seed(7);
        let mut pick = |created: &[u32], hidden_made: u32, first_hidden: u32| {
            let mut detail = GachaActivityDetailBin {
                created_robots: created.to_vec(),
                hidden_robot_finish_num: hidden_made,
                first_hidden_robot_id: first_hidden,
                ..GachaActivityDetailBin::default()
            };
            let robot = pick_robot(tables, base, &mut detail, &mut rng);
            (robot, detail)
        };
        let [first_hidden, second_hidden] = GACHA_HIDDEN_ROBOTS;
        let normal = GACHA_NORMAL_ROBOT;

        let (robot, detail) = pick(&[normal, normal], 0, 0);
        let robot = robot.unwrap();
        assert!(GACHA_HIDDEN_ROBOTS.contains(&robot));
        assert!(detail.created_robots.is_empty());
        assert_eq!(
            (detail.hidden_robot_finish_num, detail.first_hidden_robot_id),
            (1, robot)
        );

        let (robot, _) = pick(&[normal, normal, normal], 1, first_hidden);
        assert_eq!(robot, Some(second_hidden));

        let (robot, _) = pick(&[normal, normal], 1, first_hidden);
        assert_eq!(robot, Some(GACHA_OTHER_ROBOT));

        let (robot, _) = pick(&[GACHA_OTHER_ROBOT, normal], 1, first_hidden);
        assert_eq!(robot, None);
    }

    #[test]
    fn a_later_robot_clears_the_last_three_stages_counts() {
        let mut harness = Harness::open(GACHA);
        finish_tech_stages(&mut harness);
        assert_eq!(make(&mut harness), Ok(GACHA_NORMAL_ROBOT));
        day_three(&mut harness);
        hit(&mut harness, GachaTargetType::Gather, GACHA_GATHER);
        assert_eq!(last_percent(&mut harness).percent, FULL_PERCENT);
        assert_eq!(next(&mut harness), Ok(5));
        hit(&mut harness, GachaTargetType::Elem, GACHA_ELEM);
        assert_eq!(next(&mut harness), Ok(6));
        hit(&mut harness, GachaTargetType::Monster, GACHA_MONSTER);
        assert_eq!(next(&mut harness), Err(Retcode::FAIL));

        assert_eq!(make(&mut harness), Ok(GACHA_NORMAL_ROBOT));

        let detail = saved(&harness);
        assert_eq!(detail.item_stage, 4);
        assert_eq!(detail.robot_nums[&GACHA_NORMAL_ROBOT], 2);
        for stage_id in [4, 5, 6] {
            assert!(counts(&detail, stage_id).is_empty(), "stage {stage_id}");
        }
        assert_eq!(counts(&detail, 3), BTreeMap::from([(GACHA_MONSTER, 2)]));
        assert_eq!(quest_count(&harness, GACHA_TASK), 1);
        assert_eq!(harness.watcher_cur(GACHA_MAKE_WATCHER), 2);
    }

    #[test]
    fn a_stage_its_finish_watcher_opens_stays_open_past_the_stage_change() {
        let mut harness = Harness::open_in(GACHA, stage_watcher_pack());
        assert_eq!(opened(&saved(&harness)), [1, 2, 3]);

        hit(&mut harness, GachaTargetType::Gather, GACHA_GATHER);
        hit(&mut harness, GachaTargetType::Gather, GACHA_GATHER);
        hit(&mut harness, GachaTargetType::Gather, GACHA_GATHER_B);

        let detail = saved(&harness);
        assert_eq!(detail.item_stage, 2);
        assert_eq!(opened(&detail), [1, 2, 3, 4]);
        let met = harness.record(GACHA).conds_in(CondState::Met);
        assert!(met.contains(&COND_STAGE_LEFT));
    }

    #[test]
    fn a_later_robot_before_a_closed_stage_leaves_the_stage_full_until_logout() {
        let mut harness = Harness::open(GACHA);
        let mut detail = on_loop_stage(&mut harness, &[]);
        detail.stages[3].is_open = false;
        detail.created_robots = vec![GACHA_NORMAL_ROBOT];
        save(&mut harness, &detail);
        assert_eq!(make(&mut harness), Ok(GACHA_NORMAL_ROBOT));
        hit(&mut harness, GachaTargetType::Monster, GACHA_MONSTER);
        assert!(counts(&saved(&harness), 6).is_empty());

        let robot = make(&mut harness);

        assert!(robot.is_ok_and(|robot| GACHA_HIDDEN_ROBOTS.contains(&robot)));
        let detail = saved(&harness);
        assert_eq!((detail.item_stage, detail.robot_finish_num), (6, 3));
        assert_eq!(last_percent(&mut harness).percent, FULL_PERCENT);
        harness.relog();
        assert_eq!(make(&mut harness), Err(Retcode::FAIL));
    }

    #[test]
    fn taking_rewards_converts_robots_to_furniture_up_to_the_limit() {
        let mut harness = Harness::open(GACHA);
        on_loop_stage(
            &mut harness,
            &[(GACHA_NORMAL_ROBOT, 3), (GACHA_OTHER_ROBOT, 1)],
        );
        let mut take = |robots: &[(u32, u32)]| {
            let req = GachaActivityTakeRewardReq {
                robot_num_map: robots.iter().copied().collect(),
                ..GachaActivityTakeRewardReq::default()
            };
            harness.request::<GachaActivityTakeRewardRsp>(req.into())
        };

        assert_eq!(take(&[(GACHA_NORMAL_ROBOT, 5)]).retcode, Retcode::FAIL.0);
        assert_eq!(take(&[(99, 1)]).retcode, Retcode::FAIL.0);
        let taken = take(&[(GACHA_NORMAL_ROBOT, 2)]);
        assert_eq!(taken.retcode, 0);
        assert_eq!(
            taken.robot_num_map,
            BTreeMap::from([(GACHA_NORMAL_ROBOT, 2)])
        );
        let limit = Retcode::GACHA_ACTIVITY_HAVE_REWARD_LIMIT;
        assert_eq!(take(&[(GACHA_OTHER_ROBOT, 1)]).retcode, limit.0);

        let furniture = ItemId(GACHA_FURNITURE + GACHA_NORMAL_ROBOT);
        assert_eq!(harness.count(furniture), 2);
        let detail = saved(&harness);
        assert_eq!(detail.robot_nums[&GACHA_NORMAL_ROBOT], 1);
        let rewarded = BTreeMap::from([(GACHA_NORMAL_ROBOT, 2)]);
        assert_eq!(detail.rewarded_robot_nums, rewarded);
        assert_eq!(harness.watcher_cur(GACHA_CONVERT_WATCHER), 2);
    }

    #[test]
    fn the_reset_clears_the_stages_from_it_to_the_current_one() {
        let mut harness = Harness::open(GACHA);
        let mut detail = on_loop_stage(&mut harness, &[]);
        detail.sub_stage = 1;
        save(&mut harness, &detail);

        assert_eq!(reset(&mut harness, 3), Err(Retcode::FAIL));
        assert_eq!(reset(&mut harness, 7), Err(Retcode::FAIL));
        assert_eq!(reset(&mut harness, 5), Ok(()));

        let detail = saved(&harness);
        assert_eq!((detail.item_stage, detail.sub_stage), (5, 0));
        assert_eq!(counts(&detail, 4), BTreeMap::from([(GACHA_GATHER, 1)]));
        assert!(counts(&detail, 5).is_empty() && counts(&detail, 6).is_empty());
        assert_eq!(reset(&mut harness, 6), Err(Retcode::FAIL));
    }

    #[test]
    fn the_next_stage_request_needs_a_full_stage_and_an_open_next_one() {
        let mut harness = Harness::open(GACHA);
        let mut detail = on_loop_stage(&mut harness, &[]);
        detail.item_stage = 4;
        save(&mut harness, &detail);
        assert_eq!(next(&mut harness), Ok(5));

        detail.item_stage = 4;
        detail.stages[4].is_open = false;
        save(&mut harness, &detail);
        assert_eq!(next(&mut harness), Err(Retcode::FAIL));

        detail.stages[4].is_open = true;
        detail.stages[3].target_nums.clear();
        save(&mut harness, &detail);

        assert_eq!(next(&mut harness), Err(Retcode::FAIL));
    }

    #[test]
    fn the_can_create_robot_cond_needs_a_robot_and_room_to_convert() {
        let mut harness = Harness::open(GACHA);
        let item = ActivityCondItem {
            cond_type: TypeName::Known(NewActivityCondType::GachaCanCreateRobot),
            params: Vec::new(),
        };
        let other = ActivityCondItem {
            cond_type: TypeName::Known(NewActivityCondType::DaysGreatEqual),
            params: vec!["1".into()],
        };
        let met = |harness: &Harness, item| cond(&harness.world, harness.player, ACTIVITY, item);
        assert_eq!(met(&harness, &item), Some(false));
        assert_eq!(met(&harness, &other), None);

        let mut detail = on_loop_stage(&mut harness, &[(GACHA_NORMAL_ROBOT, 1)]);
        assert_eq!(met(&harness, &item), Some(true));

        detail.rewarded_robot_nums.insert(GACHA_OTHER_ROBOT, 2);
        save(&mut harness, &detail);

        assert_eq!(met(&harness, &item), Some(false));
    }

    #[test]
    fn the_detail_lists_robots_stages_and_conversions() {
        let mut harness = Harness::open(GACHA);
        let mut detail = on_loop_stage(&mut harness, &[(GACHA_NORMAL_ROBOT, 1)]);
        detail.rewarded_robot_nums.insert(GACHA_NORMAL_ROBOT, 1);
        detail.got_robots = vec![GACHA_NORMAL_ROBOT];
        detail.tech_robot_id = GACHA_NORMAL_ROBOT;
        save(&mut harness, &detail);

        let Some(Detail::GachaInfo(info)) = super::detail(&harness.world, harness.player, ACTIVITY)
        else {
            panic!("no gacha detail");
        };

        assert_eq!(info.robot_num_map[&GACHA_NORMAL_ROBOT], 1);
        assert_eq!(info.have_reward_robot_num_map, detail.rewarded_robot_nums);
        assert_eq!(info.have_get_robot_list, [GACHA_NORMAL_ROBOT]);
        assert_eq!(
            (info.robot_finish_num, info.tech_create_robot_id),
            (1, GACHA_NORMAL_ROBOT)
        );
        assert_eq!(info.gacha_stage_data_list.len(), 6);
        let last = &info.gacha_stage_data_list[5];
        assert_eq!((last.stage_id, last.is_open), (6, true));
        assert_eq!(last.target_num_map, BTreeMap::from([(GACHA_MONSTER, 2)]));
    }
}
