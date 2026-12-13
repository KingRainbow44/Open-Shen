//! The battle pass requests and notifies.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::DailyRules;
use open_shen_player_core::intent::RequestSave;
use open_shen_player_core::item::{
    self, ActionReason, Cost, Currency, ItemEffect, ItemStacks, UseTargets, check_cost, check_grant,
};
use open_shen_player_watcher::{self as watcher, WatcherId, WatcherKind};
use open_shen_proto::game::battle_pass_mission::MissionStatus as ProtoMissionStatus;
use open_shen_proto::game::{
    ActionReasonType, BattlePassAllDataNotify, BattlePassBuySuccNotify,
    BattlePassCurScheduleUpdateNotify, BattlePassCycle, BattlePassMission,
    BattlePassMissionDelNotify, BattlePassMissionUpdateNotify, BattlePassProduct,
    BattlePassRewardPlanOption, BattlePassRewardTag, BattlePassRewardTakeOption,
    BattlePassSchedule, BattlePassSetRewardPlanReq, BattlePassSetRewardPlanRsp,
    BattlePassUnlockStatus, BuyBattlePassLevelReq, BuyBattlePassLevelRsp, GetBattlePassProductReq,
    GetBattlePassProductRsp, ItemParam, SetBattlePassViewedReq, SetBattlePassViewedRsp,
    TakeBattlePassMissionPointReq, TakeBattlePassMissionPointRsp, TakeBattlePassRewardReq,
    TakeBattlePassRewardRsp, TakeBeyondBattlePassMissionPointReq,
    TakeBeyondBattlePassMissionPointRsp, TakeBeyondBattlePassRewardReq,
    TakeBeyondBattlePassRewardRsp,
};
use open_shen_resources::{
    BattlePassMissionRefresh, BattlePassMissionRow, BattlePassRewardRow, BattlePassScheduleRow,
    MaterialType, MultiTable, ProductPlayType, ResourcePack, RewardPlanOption, ShopTables, reward,
};
use open_shen_types::{ItemCount, ItemId, ItemLimitType, Retcode, RewardId, UnixMillis};
use tracing::warn;

use super::points::add_points;
use super::purchase;
use super::schedule::{BattlePassWindows, Season, cycle_at};
use super::{BattlePass, MissionStatus, RewardTag, Track, refresh_code};
use crate::send_to;

/// Tiers the plan lists: the 7.2 client draws no level track without an option per tier.
const REWARD_PLAN_TIERS: u32 = 5;

/// Rank 3000 of the login burst: the running season, if any, and every live mission.
pub(crate) fn notify_all(world: &mut World, player: Entity) {
    let mission_list = mission_protos(world, player, None);
    let cur_schedule = schedule_proto(world, player);
    let notify = BattlePassAllDataNotify {
        have_cur_schedule: cur_schedule.is_some(),
        is_viewed: season_viewed(cur_schedule.as_ref()),
        cur_schedule,
        mission_list,
        battle_pass_plan: notify_plan(world, player),
        ..BattlePassAllDataNotify::default()
    };
    send_to(world, player, notify);
}

pub(crate) fn send_cur_schedule(world: &mut World, player: Entity) {
    let cur_schedule = schedule_proto(world, player);
    let notify = BattlePassCurScheduleUpdateNotify {
        have_cur_schedule: cur_schedule.is_some(),
        is_viewed: season_viewed(cur_schedule.as_ref()),
        cur_schedule,
        battle_pass_plan: notify_plan(world, player),
        ..BattlePassCurScheduleUpdateNotify::default()
    };
    send_to(world, player, notify);
}

/// The 7.2 client plays the season cutscene on every open while the notify's own flag is false.
fn season_viewed(schedule: Option<&BattlePassSchedule>) -> bool {
    schedule.is_some_and(|schedule| schedule.is_viewed)
}

/// Nothing when `ids` is empty.
pub(crate) fn send_missions(world: &mut World, player: Entity, ids: &[u32]) {
    if ids.is_empty() {
        return;
    }

    let mission_list = mission_protos(world, player, Some(ids));
    let notify = BattlePassMissionUpdateNotify {
        mission_list,
        ..BattlePassMissionUpdateNotify::default()
    };

    send_to(world, player, notify);
}

pub(crate) fn send_mission_del(world: &mut World, player: Entity, ids: &[u32]) {
    if ids.is_empty() {
        return;
    }
    let notify = BattlePassMissionDelNotify {
        del_mission_id_list: ids.to_vec(),
        ..BattlePassMissionDelNotify::default()
    };
    send_to(world, player, notify);
}

/// The player's season and its row, when one runs.
pub(crate) fn current(world: &World, player: Entity) -> Option<(BattlePass, Season)> {
    let pass = world.get::<BattlePass>(player)?.clone();
    let now = world.resource::<WallClock>().now();
    let (season_id, season) = world.resource::<BattlePassWindows>().current(now)?;

    (pass.season_id == Some(season_id)).then_some((pass, season))
}

/// The pass as the client's schedule message, `None` without a season.
fn schedule_proto(world: &World, player: Entity) -> Option<BattlePassSchedule> {
    let (pass, season) = current(world, player)?;
    let data = world.resource::<GameData>().0.clone();
    let row = data.shop().battle_pass_schedules.get(season.schedule_id)?;
    let now = world.resource::<WallClock>().now();
    let rules = *world.resource::<DailyRules>();
    let cycle = cycle_at(season, &row.cycle_list, now, rules);
    let taken = taken_tags(&pass.taken, &data.shop().battle_pass_rewards);
    let reward_taken_list = taken.into_iter().map(tag_proto).collect();

    Some(BattlePassSchedule {
        schedule_id: season.schedule_id,
        level: pass.level,
        point: pass.point,
        unlock_status: unlock_status(pass.track),
        is_extra_paid_reward_taken: pass.extra_taken,
        paid_platform_flags: paid_platform_flags(pass.track),
        reward_taken_list,
        is_viewed: pass.viewed,
        cur_cycle_points: pass.cycle_points,
        begin_time: secs(season.begin),
        end_time: secs(season.end),
        cur_cycle: Some(BattlePassCycle {
            cycle_idx: cycle.idx,
            begin_time: secs(cycle.begin),
            end_time: secs(cycle.end),
            ..BattlePassCycle::default()
        }),
        reward_plan_option_list: reward_plan_options(&pass, row),
        product_info: Some(product_info(data.shop())),
        ..BattlePassSchedule::default()
    })
}

/// The platform flag bit the 7.2 client tests for a pass bought here.
const PC_PLATFORM_FLAG: u32 = 1 << 1;

/// No platform is kept per player, so a paid track counts as bought on the PC client's platform.
fn paid_platform_flags(track: Track) -> u32 {
    match track {
        Track::Free => 0,
        Track::Paid => PC_PLATFORM_FLAG,
    }
}

/// The first product id of each play type, 7.2's discounts included.
fn product_info(tables: &ShopTables) -> BattlePassProduct {
    let product = |play_type| {
        let found = tables.play_product(play_type);
        found.map_or_else(String::new, |(product_id, _)| product_id.to_owned())
    };
    BattlePassProduct {
        normal_product_id: product(ProductPlayType::BattlePassNormal),
        extra_product_id: product(ProductPlayType::BattlePassExtra),
        upgrade_product_id: product(ProductPlayType::BattlePassUpgrade),
        normal_discount_product_id: product(ProductPlayType::BattlePassNormalDiscount),
        extra_discount_product_id: product(ProductPlayType::BattlePassExtraDiscount),
        ..BattlePassProduct::default()
    }
}

/// The schedule's default options, each on the plan chosen for its tier.
fn reward_plan_options(
    pass: &BattlePass,
    schedule: &BattlePassScheduleRow,
) -> Vec<BattlePassRewardPlanOption> {
    let option = |(tier, default): (u32, RewardPlanOption)| BattlePassRewardPlanOption {
        option_value: default.option_value,
        option_flag: default.option_flag,
        battle_pass_plan: pass
            .reward_plans
            .get(&tier)
            .copied()
            .unwrap_or(default.battle_pass_plan),
        ..BattlePassRewardPlanOption::default()
    };

    tiers(schedule).map(option).collect()
}

/// Default options by tier, their 1-based position, since server-only rows repeat values.
fn tiers(schedule: &BattlePassScheduleRow) -> impl Iterator<Item = (u32, RewardPlanOption)> {
    (1..).zip(default_options(schedule))
}

/// The plan row's options, else tiers 1 to 5 on the schedule's reward index.
fn default_options(schedule: &BattlePassScheduleRow) -> Vec<RewardPlanOption> {
    match &schedule.reward_plan {
        Some(plan) => plan.options.clone(),
        None => (1..=REWARD_PLAN_TIERS)
            .map(|tier| index_option(tier, schedule.level_reward_index_id))
            .collect(),
    }
}

/// Tier in `option_value` and the flag clear, a guess at what the 7.2 client expects.
fn index_option(tier: u32, schedule_index: u32) -> RewardPlanOption {
    RewardPlanOption {
        option_value: tier,
        option_flag: false,
        battle_pass_plan: schedule_index,
    }
}

/// The plan row's `plan`, a choice changing nothing (none is known), and unset without a row.
fn notify_plan(world: &World, player: Entity) -> u32 {
    let Some((_, season)) = current(world, player) else {
        return 0;
    };

    let data = world.resource::<GameData>().0.clone();
    let row = data.shop().battle_pass_schedules.get(season.schedule_id);

    row.and_then(|row| row.reward_plan.as_ref())
        .map_or(0, |plan| plan.plan)
}

/// The mission protos for `ids`, or every mission whose row is in use.
fn mission_protos(world: &World, player: Entity, ids: Option<&[u32]>) -> Vec<BattlePassMission> {
    let Some(pass) = world.get::<BattlePass>(player) else {
        return Vec::new();
    };

    let data = world.resource::<GameData>().0.clone();
    let rows = &data.shop().battle_pass_missions;
    let wanted = |id: &u32| ids.is_none_or(|ids| ids.contains(id));
    let live = pass.missions.iter().filter(|(id, _)| wanted(id));

    let with_rows = live.filter_map(|(&id, &status)| Some((rows.get(id)?, status)));

    with_rows
        .filter(|(row, _)| ids.is_some() || !row.is_disuse)
        .map(|(row, status)| mission_proto(world, player, row, status))
        .collect()
}

fn mission_proto(
    world: &World,
    player: Entity,
    row: &BattlePassMissionRow,
    status: MissionStatus,
) -> BattlePassMission {
    let id = WatcherId::new(WatcherKind::BattlePass, row.id);
    let cur_progress = match watcher::progress(world, player, id) {
        Some(progress) => progress.cur.min(row.progress),
        None if status == MissionStatus::Unfinished => 0,
        None => row.progress,
    };

    let mission_status = match status {
        MissionStatus::Unfinished => ProtoMissionStatus::UNFINISHED,
        MissionStatus::Finished => ProtoMissionStatus::FINISHED,
        MissionStatus::PointTaken => ProtoMissionStatus::POINT_TAKEN,
    };

    BattlePassMission {
        mission_id: row.id,
        cur_progress,
        total_progress: row.progress,
        reward_battle_pass_point: row.add_point,
        mission_type: refresh_code(row.refresh_type),
        mission_status,
        ..BattlePassMission::default()
    }
}

fn unlock_status(track: Track) -> BattlePassUnlockStatus {
    match track {
        Track::Free => BattlePassUnlockStatus::FREE,
        Track::Paid => BattlePassUnlockStatus::PAID,
    }
}

fn tag_proto(tag: RewardTag) -> BattlePassRewardTag {
    BattlePassRewardTag {
        level: tag.level,
        reward_id: tag.reward_id.0,
        unlock_status: unlock_status(tag.track),
        ..BattlePassRewardTag::default()
    }
}

fn secs(at: UnixMillis) -> u32 {
    u32::try_from(at.0 / 1000).unwrap_or(u32::MAX)
}

pub(super) fn save(world: &mut World, player: Entity) {
    if let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) {
        request(world, RequestSave { uid });
    }
}

/// Finished missions only, the schedule resent even for none.
pub(crate) fn on_take_mission_point(
    world: &mut World,
    ctx: &HandlerCtx,
    req: TakeBattlePassMissionPointReq,
) -> TakeBattlePassMissionPointRsp {
    let player = ctx.player;
    let failed = TakeBattlePassMissionPointRsp {
        retcode: Retcode::FAIL.0,
        ..TakeBattlePassMissionPointRsp::default()
    };

    if current(world, player).is_none() || req.mission_id_list.is_empty() {
        return failed;
    }

    let taken = take_mission_points(world, player, &req.mission_id_list);
    send_missions(world, player, &taken);
    send_cur_schedule(world, player);
    if taken.is_empty() {
        return failed;
    }

    save(world, player);

    TakeBattlePassMissionPointRsp {
        mission_id_list: taken,
        ..TakeBattlePassMissionPointRsp::default()
    }
}

/// The ids whose points were added.
///
/// All but schedule missions stop at the cycle cap.
fn take_mission_points(world: &mut World, player: Entity, ids: &[u32]) -> Vec<u32> {
    let Some((mut pass, season)) = current(world, player) else {
        return Vec::new();
    };

    let data = world.resource::<GameData>().0.clone();
    let tables = data.shop();
    let cap = tables
        .battle_pass_schedules
        .get(season.schedule_id)
        .map_or(0, |row| row.cycle_point_upper_limit);
    let need = |level| {
        tables
            .battle_pass_levels
            .get(level)
            .map(|row| row.level_up_need_point)
    };

    let mut taken = Vec::new();
    for &id in ids {
        let finished = pass.missions.get(&id) == Some(&MissionStatus::Finished);
        let Some(row) = tables
            .battle_pass_missions
            .get(id)
            .filter(|row| finished && !row.is_disuse)
        else {
            continue;
        };

        let mut add = row.add_point;
        if row.refresh_type != BattlePassMissionRefresh::Schedule {
            add = add.min(cap.saturating_sub(pass.cycle_points));
            pass.cycle_points += add;
        }

        (pass.level, pass.point) = add_points(pass.level, pass.point, add, need);
        pass.missions.insert(id, MissionStatus::PointTaken);
        taken.push(id);
    }

    world.entity_mut(player).insert(pass);

    taken
}

/// Each option on its own, and any taken answers success.
pub(crate) fn on_take_reward(
    world: &mut World,
    ctx: &HandlerCtx,
    req: TakeBattlePassRewardReq,
) -> TakeBattlePassRewardRsp {
    let player = ctx.player;
    let mut rsp = TakeBattlePassRewardRsp::default();
    let mut retcode = Retcode::FAIL;
    let mut granted: BTreeMap<u32, u32> = BTreeMap::new();
    for option in req.take_option_list {
        let (tag, items) = match check_reward(world, player, &option) {
            Ok(checked) => checked,
            Err(code) => {
                retcode = code;
                continue;
            }
        };

        let reason = match tag.track {
            Track::Free => ActionReasonType::BATTLE_PASS_LEVEL_REWARD,
            Track::Paid => ActionReasonType::BATTLE_PASS_PAID_REWARD,
        };

        let reason = ActionReason::limited(reason, ItemLimitType::BATTLE_PASS_LEVEL_REWARD);
        if item::check_and_record_reward(world, player, tag.reward_id, reason.item_limit) {
            item::grant(world, player, &items, reason);
            let shown = open_picked_chests(world, player, &items, option.option_idx);
            for line in shown {
                *granted.entry(line.item.0).or_default() += line.count;
            }
        }

        if let Some(mut pass) = world.get_mut::<BattlePass>(player) {
            pass.taken.insert(tag);
        }

        rsp.take_option_list.push(option);
    }

    if rsp.take_option_list.is_empty() {
        rsp.retcode = retcode.0;
        return rsp;
    }

    rsp.item_list = granted
        .into_iter()
        .map(|(item_id, count)| ItemParam { item_id, count, ..ItemParam::default() })
        .collect();
    send_cur_schedule(world, player);
    save(world, player);

    rsp
}

/// Refuses each claim, as the take requests do with no season running.
pub(crate) fn on_take_beyond_mission_point(
    _: &mut World,
    _: &HandlerCtx,
    _: TakeBeyondBattlePassMissionPointReq,
) -> TakeBeyondBattlePassMissionPointRsp {
    TakeBeyondBattlePassMissionPointRsp {
        retcode: Retcode::FAIL.0,
        ..TakeBeyondBattlePassMissionPointRsp::default()
    }
}

/// Refuses each claim, as the take requests do with no season running.
pub(crate) fn on_take_beyond_reward(
    _: &mut World,
    _: &HandlerCtx,
    _: TakeBeyondBattlePassRewardReq,
) -> TakeBeyondBattlePassRewardRsp {
    TakeBeyondBattlePassRewardRsp {
        retcode: Retcode::FAIL.0,
        ..TakeBeyondBattlePassRewardRsp::default()
    }
}

/// A granted selector chest with a pick is used at once.
fn open_picked_chests(
    world: &mut World,
    player: Entity,
    items: &[ItemCount],
    option_idx: u32,
) -> Vec<ItemCount> {
    let data = world.resource::<GameData>().0.clone();

    let mut shown = Vec::new();
    for line in items {
        if option_idx == 0 || !is_selectable_chest(&data, line.item) {
            shown.push(*line);
            continue;
        }

        let stacks = world.get::<ItemStacks>(player);
        let Some(stack) = stacks.and_then(|stacks| stacks.stack(line.item)) else {
            warn!(
                "battle pass chest {:?} is not in the bag to open",
                line.item
            );
            continue;
        };

        let count = line.count.min(stack.count);
        let targets = UseTargets::default();
        match item::check_use(
            world,
            player,
            stack.guid,
            count,
            option_idx,
            &targets,
            Ok(()),
        ) {
            Ok(plan) => shown.extend(picked_items(item::consume(world, plan))),
            Err(code) => {
                warn!(
                    "battle pass chest {:?} pick {option_idx} refused: {code:?}",
                    line.item
                );
                shown.push(*line);
            }
        }
    }

    shown
}

fn picked_items(effects: Vec<ItemEffect>) -> impl Iterator<Item = ItemCount> {
    let picks = effects.into_iter().filter_map(|effect| match effect {
        ItemEffect::Picked { items } => Some(items),
        _ => None,
    });
    picks.flatten()
}

fn is_selectable_chest(data: &ResourcePack, item: ItemId) -> bool {
    let row = data.item().materials.get(item);
    row.is_some_and(|row| row.material_type == MaterialType::SelectableChest)
}

/// Room for each chest's pick, then for all of it at once.
fn check_picks(
    world: &mut World,
    player: Entity,
    items: &[ItemCount],
    option_idx: u32,
) -> Result<(), Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let mut picks = Vec::new();
    for line in items
        .iter()
        .filter(|line| is_selectable_chest(&data, line.item))
    {
        let lines = item::selected_items(&data, line.item, option_idx);
        picks.extend(lines.map_err(|code| Retcode(code.0))?);
    }

    for limit in [ItemLimitType::USE_ITEM_REWARD, ItemLimitType::USE_ITEM] {
        let lines: Vec<ItemCount> = picks
            .iter()
            .filter(|(pick_limit, _)| *pick_limit == limit)
            .map(|&(_, line)| line)
            .collect();
        if !lines.is_empty() {
            check_under(world, player, &lines, limit)?;
        }
    }

    let mut all = items.to_vec();
    all.extend(picks.iter().map(|&(_, line)| line));

    check_under(world, player, &all, ItemLimitType::UNLIMITED)
}

fn check_under(
    world: &mut World,
    player: Entity,
    items: &[ItemCount],
    limit: ItemLimitType,
) -> Result<(), Retcode> {
    let reason = ActionReason::limited(ActionReasonType::BATTLE_PASS_LEVEL_REWARD, limit);
    check_grant(world, player, items, reason).map_err(|code| Retcode(code.0))
}

/// Every refusal is `FAIL` but a full bag's own code.
fn check_reward(
    world: &mut World,
    player: Entity,
    option: &BattlePassRewardTakeOption,
) -> Result<(RewardTag, Vec<ItemCount>), Retcode> {
    let (pass, season) = current(world, player).ok_or(Retcode::FAIL)?;
    let proto = option.tag.clone().unwrap_or_default();
    let track = u32::try_from(proto.unlock_status.0)
        .ok()
        .and_then(Track::of);
    let tag = RewardTag {
        level: proto.level,
        track: track.ok_or(Retcode::FAIL)?,
        reward_id: RewardId(proto.reward_id),
    };

    let data = world.resource::<GameData>().0.clone();
    let tables = data.shop();
    let schedule = tables
        .battle_pass_schedules
        .get(season.schedule_id)
        .ok_or(Retcode::FAIL)?;
    let options = reward_plan_options(&pass, schedule);
    let plans: BTreeSet<u32> = options.iter().map(|o| o.battle_pass_plan).collect();
    let rows = tables.battle_pass_rewards.get(tag.level);
    let mut held = rows.iter().filter(|row| plans.contains(&row.index_id));
    let on_held_plan = held.any(|row| track_list(row, tag.track).contains(&tag.reward_id));
    let open = pass.track >= tag.track && pass.level >= tag.level;
    let one_plan = within_one_plan(rows, &pass.taken, tag);
    if !open || !on_held_plan || !one_plan || pass.taken.contains(&tag) {
        return Err(Retcode::FAIL);
    }

    let items = reward::items(&data, tag.reward_id).map_err(|_| Retcode::FAIL)?;
    let reason = ActionReason::limited(
        ActionReasonType::BATTLE_PASS_LEVEL_REWARD,
        ItemLimitType::BATTLE_PASS_LEVEL_REWARD,
    );
    check_grant(world, player, &items, reason).map_err(|code| Retcode(code.0))?;
    if option.option_idx != 0 {
        check_picks(world, player, &items, option.option_idx)?;
    }

    Ok((tag, items))
}

/// Agent pick: a level's track never pays past one plan's list, so a switch pays nothing twice.
fn within_one_plan(
    rows: &[BattlePassRewardRow],
    taken: &BTreeSet<RewardTag>,
    tag: RewardTag,
) -> bool {
    let same_slot = taken
        .iter()
        .filter(|other| (other.level, other.track) == (tag.level, tag.track));
    let claimed: Vec<RewardId> = same_slot
        .map(|other| other.reward_id)
        .chain([tag.reward_id])
        .collect();

    rows.iter().any(|row| {
        let list = track_list(row, tag.track);
        claimed.iter().all(|id| list.contains(id))
    })
}

/// The taken tags plus every plan's reward of a taken level's track the one-plan rule refuses.
fn taken_tags(
    taken: &BTreeSet<RewardTag>,
    rewards: &MultiTable<BattlePassRewardRow>,
) -> BTreeSet<RewardTag> {
    let mut tags = taken.clone();
    for tag in taken {
        let rows = rewards.get(tag.level);
        let listed = rows.iter().flat_map(|row| track_list(row, tag.track));
        let refused = listed
            .map(|&reward_id| RewardTag { reward_id, ..*tag })
            .filter(|other| !within_one_plan(rows, taken, *other));
        tags.extend(refused);
    }

    tags
}

fn track_list(row: &BattlePassRewardRow, track: Track) -> &[RewardId] {
    match track {
        Track::Free => &row.free_reward_id_list,
        Track::Paid => &row.paid_reward_id_list,
    }
}

pub(crate) fn on_set_viewed(
    world: &mut World,
    ctx: &HandlerCtx,
    req: SetBattlePassViewedReq,
) -> SetBattlePassViewedRsp {
    let running =
        current(world, ctx.player).filter(|(pass, _)| pass.schedule_id == Some(req.schedule_id));
    let retcode = match running {
        Some(_) => {
            if let Some(mut pass) = world.get_mut::<BattlePass>(ctx.player) {
                pass.viewed = true;
            }
            save(world, ctx.player);
            0
        }
        None => Retcode::FAIL.0,
    };

    SetBattlePassViewedRsp {
        schedule_id: req.schedule_id,
        retcode,
        ..SetBattlePassViewedRsp::default()
    }
}

/// Replies, then sends the schedule notify.
///
/// The request names no tier, so every tier takes it.
pub(crate) fn on_set_reward_plan(
    world: &mut World,
    ctx: &HandlerCtx,
    req: BattlePassSetRewardPlanReq,
) {
    let player = ctx.player;
    let plan = req.battle_pass_plan;
    let tiers = match set_reward_plan(world, player, plan) {
        Ok(tiers) => tiers,
        Err(code) => {
            let rsp = BattlePassSetRewardPlanRsp {
                retcode: code.0,
                ..BattlePassSetRewardPlanRsp::default()
            };
            world.resource_mut::<Outbox>().respond(ctx, rsp);
            return;
        }
    };

    let rsp = BattlePassSetRewardPlanRsp {
        affected_tier_id_list: tiers,
        battle_pass_plan: plan,
        ..BattlePassSetRewardPlanRsp::default()
    };

    world.resource_mut::<Outbox>().respond(ctx, rsp);

    send_cur_schedule(world, player);
    save(world, player);
}

/// Each tier offered takes the plan, one a reward row is indexed by (7.2: 1 to 4).
fn set_reward_plan(world: &mut World, player: Entity, plan: u32) -> Result<Vec<u32>, Retcode> {
    let (mut pass, season) = current(world, player).ok_or(Retcode::BATTLE_PASS_NO_SCHEDULE)?;
    let data = world.resource::<GameData>().0.clone();
    let tables = data.shop();
    let schedule = tables
        .battle_pass_schedules
        .get(season.schedule_id)
        .ok_or(Retcode::FAIL)?;
    let mut rows = tables.battle_pass_rewards.iter();
    if !rows.any(|row| row.index_id == plan) {
        return Err(Retcode::FAIL);
    }

    pass.reward_plans = tiers(schedule).map(|(tier, _)| (tier, plan)).collect();
    let affected = pass.reward_plans.keys().copied().collect();
    world.entity_mut(player).insert(pass);

    Ok(affected)
}

/// A refused purchase check names no product.
pub(crate) fn on_get_product(
    world: &mut World,
    ctx: &HandlerCtx,
    req: GetBattlePassProductReq,
) -> GetBattlePassProductRsp {
    let mut rsp = GetBattlePassProductRsp {
        battle_pass_product_play_type: req.battle_pass_product_play_type,
        ..GetBattlePassProductRsp::default()
    };

    let Some((_, season)) = current(world, ctx.player) else {
        rsp.retcode = Retcode::BATTLE_PASS_NO_SCHEDULE.0;
        return rsp;
    };

    let play_type = ProductPlayType::from_code(req.battle_pass_product_play_type);
    let checked = play_type.ok_or(Retcode::FAIL).and_then(|kind| {
        purchase::check_purchase(world, ctx.player, season.schedule_id, kind).map(|()| kind)
    });

    let kind = match checked {
        Ok(kind) => kind,
        Err(code) => {
            rsp.retcode = code.0;
            return rsp;
        }
    };

    rsp.cur_schedule_id = season.schedule_id;
    let data = world.resource::<GameData>().0.clone();
    if let Some((product_id, price_tier)) = data.shop().play_product(kind) {
        rsp.product_id = product_id.to_owned();
        rsp.price_tier = price_tier.to_owned();
    }

    rsp
}

/// The reply carries only the retcode.
pub(crate) fn on_buy_level(
    world: &mut World,
    ctx: &HandlerCtx,
    req: BuyBattlePassLevelReq,
) -> BuyBattlePassLevelRsp {
    let retcode = match buy_levels(world, ctx.player, req.buy_level) {
        Ok(()) => 0,
        Err(code) => code.0,
    };

    BuyBattlePassLevelRsp { retcode, ..BuyBattlePassLevelRsp::default() }
}

/// Buys `levels` levels of the running season.
pub fn buy_levels(world: &mut World, player: Entity, levels: u32) -> Result<(), Retcode> {
    let (mut pass, season) = current(world, player).ok_or(Retcode::BATTLE_PASS_NO_SCHEDULE)?;
    let data = world.resource::<GameData>().0.clone();
    let tables = data.shop();
    let row = tables
        .battle_pass_schedules
        .get(season.schedule_id)
        .ok_or(Retcode::BATTLE_PASS_NO_SCHEDULE)?;
    if levels == 0 {
        return Err(Retcode::FAIL);
    }

    let max_level = tables
        .battle_pass_levels
        .iter()
        .map(|row| row.level)
        .max()
        .unwrap_or(0);
    // Saturating, so a count past `u32` misses the level row like any other.
    let target = pass.level.saturating_add(levels);
    if target > max_level {
        return Err(Retcode::BATTLE_PASS_LEVEL_OVERFLOW);
    }

    let price = row.buy_level_cost_coin_num.saturating_mul(levels);
    let line = ItemCount { item: Currency::Primogem.item_id(), count: price };
    let reason = ActionReasonType::BUY_BATTLE_PASS_LEVEL;
    let cost =
        check_cost(world, player, &Cost(vec![line]), reason).map_err(|code| Retcode(code.0))?;
    item::pay(world, cost);
    pass.level = target;
    world.entity_mut(player).insert(pass);
    send_cur_schedule(world, player);
    save(world, player);

    Ok(())
}

/// Unlocks the paid track, for the admin grant and the Gnostic Hymn order.
pub fn unlock_paid(world: &mut World, player: Entity) -> Result<(), Retcode> {
    let (mut pass, season) = current(world, player).ok_or(Retcode::BATTLE_PASS_NO_SCHEDULE)?;
    if pass.track != Track::Free {
        return Err(Retcode::FAIL);
    }

    pass.track = Track::Paid;
    world.entity_mut(player).insert(pass);
    send_cur_schedule(world, player);
    let notify = BattlePassBuySuccNotify {
        schedule_id: season.schedule_id,
        product_play_type: ProductPlayType::BattlePassNormal.code(),
        ..BattlePassBuySuccNotify::default()
    };

    send_to(world, player, notify);
    save(world, player);

    Ok(())
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::item::BagLimits;
    use open_shen_proto::Packet;

    use super::*;
    use crate::testing::*;

    fn option(level: u32, track: Track, reward_id: RewardId) -> BattlePassRewardTakeOption {
        BattlePassRewardTakeOption {
            tag: Some(tag_proto(RewardTag { level, track, reward_id })),
            ..BattlePassRewardTakeOption::default()
        }
    }

    fn take(
        harness: &mut Harness,
        options: Vec<BattlePassRewardTakeOption>,
    ) -> TakeBattlePassRewardRsp {
        let ctx = harness.ctx();
        let req = TakeBattlePassRewardReq {
            take_option_list: options,
            ..TakeBattlePassRewardReq::default()
        };

        on_take_reward(&mut harness.world, &ctx, req)
    }

    fn take_points(harness: &mut Harness, ids: &[u32]) -> TakeBattlePassMissionPointRsp {
        let ctx = harness.ctx();
        let req = TakeBattlePassMissionPointReq {
            mission_id_list: ids.to_vec(),
            ..TakeBattlePassMissionPointReq::default()
        };

        let rsp = on_take_mission_point(&mut harness.world, &ctx, req);
        harness.settle();

        rsp
    }

    fn choose_plan(harness: &mut Harness, plan: u32) -> Vec<Packet> {
        let ctx = harness.ctx();
        let req = BattlePassSetRewardPlanReq {
            battle_pass_plan: plan,
            ..BattlePassSetRewardPlanReq::default()
        };

        on_set_reward_plan(&mut harness.world, &ctx, req);
        harness.settle();

        harness.sent()
    }

    fn plan_reply(sent: &[Packet]) -> BattlePassSetRewardPlanRsp {
        let mut replies = sent
            .iter()
            .cloned()
            .filter_map(|packet| packet.try_into().ok());
        replies.next().expect("a reward plan reply")
    }

    fn at_level(level: u32) -> Harness {
        let mut harness = Harness::new();
        harness.open_season(SEASON, SCHEDULE);
        harness.pass_mut().level = level;
        harness.sent();

        harness
    }

    #[test]
    fn finished_missions_give_their_points_once() {
        let mut harness = Harness::new();
        harness.open_season(SEASON, SCHEDULE);
        harness.progress_missions();
        harness.sent();

        let rsp = take_points(&mut harness, &[SCHEDULE_MISSION, DAILY_MISSION]);
        let again = take_points(&mut harness, &[SCHEDULE_MISSION]);

        assert_eq!(rsp.retcode, 0);
        assert_eq!(again.retcode, Retcode::FAIL.0);
        let pass = harness.pass();
        assert_eq!((pass.level, pass.point), (2, 0));
        assert_eq!(pass.missions[&SCHEDULE_MISSION], MissionStatus::PointTaken);
        assert_eq!(pass.cycle_points, 500);
    }

    #[test]
    fn daily_points_stop_at_the_cycle_cap_but_schedule_points_do_not() {
        let mut harness = Harness::new();
        harness.open_season(SEASON, SCHEDULE);
        harness.progress_missions();
        harness.pass_mut().cycle_points = CYCLE_POINT_CAP - 300;

        let rsp = take_points(&mut harness, &[DAILY_MISSION, SCHEDULE_MISSION]);

        assert_eq!(rsp.mission_id_list, [DAILY_MISSION, SCHEDULE_MISSION]);
        let pass = harness.pass();
        assert_eq!(pass.cycle_points, CYCLE_POINT_CAP);
        assert_eq!((pass.level, pass.point), (1, 800));
    }

    #[test]
    fn a_mission_past_its_target_is_sent_at_its_target() {
        let mut harness = Harness::new();
        harness.open_season(SEASON, SCHEDULE);
        harness.progress_missions();
        harness.progress_missions();

        let protos = mission_protos(&harness.world, harness.player, Some(&[SCHEDULE_MISSION]));

        assert_eq!((protos[0].cur_progress, protos[0].total_progress), (1, 1));
    }

    #[test]
    fn an_unfinished_mission_gives_no_points() {
        let mut harness = Harness::new();
        harness.open_season(SEASON, SCHEDULE);

        let rsp = take_points(&mut harness, &[SCHEDULE_MISSION]);

        assert_eq!(rsp.retcode, Retcode::FAIL.0);
        assert_eq!(harness.pass().point, 0);
    }

    #[test]
    fn a_mission_point_claim_taking_nothing_still_resends_the_schedule() {
        let mut harness = Harness::new();
        harness.open_season(SEASON, SCHEDULE);
        harness.sent();

        let rsp = take_points(&mut harness, &[SCHEDULE_MISSION]);

        assert_eq!(rsp.retcode, Retcode::FAIL.0);
        let sent = harness.sent();
        let [Packet::BattlePassCurScheduleUpdateNotify(_)] = &sent[..] else {
            panic!("one schedule notify expected: {sent:?}");
        };
    }

    #[test]
    fn a_mission_point_claim_notifies_the_missions_then_the_schedule() {
        let mut harness = Harness::new();
        harness.open_season(SEASON, SCHEDULE);
        harness.progress_missions();
        harness.sent();

        take_points(&mut harness, &[SCHEDULE_MISSION]);

        let missions = harness.sent_of::<BattlePassMissionUpdateNotify>();
        assert_eq!(missions[0].mission_list[0].mission_id, SCHEDULE_MISSION);
        take_points(&mut harness, &[DAILY_MISSION]);
        let schedules = harness.sent_of::<BattlePassCurScheduleUpdateNotify>();
        assert_eq!(schedules[0].cur_schedule.as_ref().unwrap().level, 2);
    }

    #[test]
    fn a_free_reward_is_taken_once() {
        let mut harness = at_level(1);

        let first = take(&mut harness, vec![option(1, Track::Free, FREE_REWARD)]);
        let again = take(&mut harness, vec![option(1, Track::Free, FREE_REWARD)]);

        assert_eq!(first.retcode, 0);
        assert_eq!(first.take_option_list.len(), 1);
        assert_eq!(harness.count(GEM), 10);
        assert_eq!(again.retcode, Retcode::FAIL.0);
    }

    #[test]
    fn a_picked_selector_chest_is_used_at_once_and_its_pick_shown() {
        let mut harness = at_level(2);
        harness.pass_mut().track = Track::Paid;
        let picked = BattlePassRewardTakeOption {
            option_idx: 2,
            ..option(2, Track::Paid, CHEST_REWARD)
        };

        let rsp = take(&mut harness, vec![picked]);

        assert_eq!(rsp.retcode, 0);
        assert_eq!(harness.count(SELECT_REWARD_CHEST), 0);
        assert_eq!(harness.count(SELECT_ITEM_CHEST), 0);
        assert_eq!(harness.count(CARD_A_ITEM), 0);
        assert_eq!(harness.count(CARD_B_ITEM), 3);
        let shown: Vec<(u32, u32)> = rsp
            .item_list
            .iter()
            .map(|item| (item.item_id, item.count))
            .collect();
        assert_eq!(shown, [(CARD_B_ITEM.0, 3)]);
    }

    #[test]
    fn a_pick_the_bag_cannot_hold_refuses_the_whole_claim() {
        let mut harness = at_level(2);
        harness.pass_mut().track = Track::Paid;
        harness.world.resource_mut::<BagLimits>().weapons.soft = 0;
        let picked = BattlePassRewardTakeOption {
            option_idx: 3,
            ..option(2, Track::Paid, CHEST_REWARD)
        };

        let rsp = take(&mut harness, vec![picked]);

        assert_eq!(rsp.retcode, Retcode::ITEM_EXCEED_LIMIT.0);
        assert!(rsp.take_option_list.is_empty());
        assert!(harness.pass().taken.is_empty());
        assert_eq!(harness.count(SELECT_ITEM_CHEST), 0);
        assert_eq!(harness.count(SELECT_REWARD_CHEST), 0);
    }

    #[test]
    fn a_pick_past_an_item_chests_list_refuses_the_claim() {
        let mut harness = at_level(2);
        harness.pass_mut().track = Track::Paid;
        let picked = BattlePassRewardTakeOption {
            option_idx: 4,
            ..option(2, Track::Paid, CHEST_REWARD)
        };

        let rsp = take(&mut harness, vec![picked]);

        assert_eq!(rsp.retcode, Retcode::FAIL.0);
        assert!(harness.pass().taken.is_empty());
        assert_eq!(harness.count(SELECT_ITEM_CHEST), 0);
    }

    #[test]
    fn a_reward_chest_its_pick_cannot_open_stays_whole_and_shown() {
        let mut harness = at_level(2);
        harness.pass_mut().track = Track::Paid;
        let picked = BattlePassRewardTakeOption {
            option_idx: 3,
            ..option(2, Track::Paid, CHEST_REWARD)
        };

        let rsp = take(&mut harness, vec![picked]);

        assert_eq!(rsp.retcode, 0);
        assert_eq!(harness.count(SELECT_REWARD_CHEST), 1);
        assert_eq!(harness.count(SELECT_ITEM_CHEST), 0);
        let shown: Vec<(u32, u32)> = rsp
            .item_list
            .iter()
            .map(|item| (item.item_id, item.count))
            .collect();
        assert_eq!(shown, [(SELECT_REWARD_CHEST.0, 1), (PICK_WEAPON.0, 1)]);
    }

    #[test]
    fn a_selector_chest_taken_without_a_pick_arrives_whole() {
        let mut harness = at_level(2);
        harness.pass_mut().track = Track::Paid;

        let rsp = take(&mut harness, vec![option(2, Track::Paid, CHEST_REWARD)]);

        assert_eq!(rsp.retcode, 0);
        assert_eq!(harness.count(SELECT_REWARD_CHEST), 1);
        assert_eq!(harness.count(SELECT_ITEM_CHEST), 1);
        assert_eq!(harness.count(CARD_B_ITEM), 0);
    }

    #[test]
    fn a_paid_reward_needs_the_paid_track() {
        let mut harness = at_level(1);

        let free = take(&mut harness, vec![option(1, Track::Paid, PAID_REWARD)]);
        harness.pass_mut().track = Track::Paid;
        let paid = take(&mut harness, vec![option(1, Track::Paid, PAID_REWARD)]);

        assert_eq!(free.retcode, Retcode::FAIL.0);
        assert_eq!(paid.retcode, 0);
        assert_eq!(harness.count(LIMITED_ITEM), 1);
    }

    #[test]
    fn a_reward_above_the_current_level_or_off_its_row_is_refused() {
        let mut harness = at_level(1);

        let high = take(&mut harness, vec![option(2, Track::Free, LEVEL_2_REWARD)]);
        let wrong = take(&mut harness, vec![option(1, Track::Free, LEVEL_2_REWARD)]);

        assert_eq!(high.retcode, Retcode::FAIL.0);
        assert_eq!(wrong.retcode, Retcode::FAIL.0);
        assert_eq!(harness.count(GEM), 0);
    }

    #[test]
    fn a_bad_option_does_not_stop_the_good_ones() {
        let mut harness = at_level(1);

        let rsp = take(
            &mut harness,
            vec![
                option(2, Track::Free, LEVEL_2_REWARD),
                option(1, Track::Free, FREE_REWARD),
            ],
        );

        assert_eq!(rsp.retcode, 0);
        assert_eq!(rsp.take_option_list.len(), 1);
        assert_eq!(rsp.item_list.len(), 1);
    }

    #[test]
    fn buying_levels_costs_primogems_per_level() {
        let mut harness = at_level(1);
        harness.give(Currency::Primogem.item_id(), 2 * LEVEL_COST);
        let player = harness.player;

        buy_levels(&mut harness.world, player, 2).unwrap();

        assert_eq!(harness.pass().level, 3);
        assert_eq!(harness.count(Currency::Primogem.item_id()), 0);
    }

    #[test]
    fn buying_past_the_last_level_or_without_a_season_is_refused() {
        let mut harness = at_level(MAX_LEVEL - 1);
        harness.give(Currency::Primogem.item_id(), 10 * LEVEL_COST);
        let player = harness.player;

        let overflow = buy_levels(&mut harness.world, player, 2);
        let mut idle = Harness::new();
        let idle_player = idle.player;
        let none = buy_levels(&mut idle.world, idle_player, 1);

        assert_eq!(overflow, Err(Retcode::BATTLE_PASS_LEVEL_OVERFLOW));
        assert_eq!(none, Err(Retcode::BATTLE_PASS_NO_SCHEDULE));
        assert_eq!(harness.count(Currency::Primogem.item_id()), 10 * LEVEL_COST);
    }

    #[test]
    fn a_level_count_past_u32_or_a_season_without_its_row_is_refused() {
        let mut harness = at_level(1);
        let player = harness.player;
        let mut unlisted = Harness::new();
        unlisted.open_season(SEASON, SCHEDULE + 999);
        let unlisted_player = unlisted.player;

        let overflow = buy_levels(&mut harness.world, player, u32::MAX);
        let none = buy_levels(&mut harness.world, player, 0);
        let no_row = buy_levels(&mut unlisted.world, unlisted_player, 1);

        assert_eq!(overflow, Err(Retcode::BATTLE_PASS_LEVEL_OVERFLOW));
        assert_eq!(none, Err(Retcode::FAIL));
        assert_eq!(no_row, Err(Retcode::BATTLE_PASS_NO_SCHEDULE));
        assert_eq!(harness.pass().level, 1);
    }

    #[test]
    fn unlocking_the_paid_track_notifies_the_purchase() {
        let mut harness = at_level(0);
        let player = harness.player;

        unlock_paid(&mut harness.world, player).unwrap();
        harness.settle();

        assert_eq!(harness.pass().track, Track::Paid);
        let sent = harness.sent();
        let schedule = sent
            .iter()
            .position(|packet| matches!(packet, Packet::BattlePassCurScheduleUpdateNotify(_)));
        let bought = sent
            .iter()
            .position(|packet| matches!(packet, Packet::BattlePassBuySuccNotify(_)));
        assert!(schedule.is_some() && schedule < bought);
        let Some(Packet::BattlePassBuySuccNotify(bought)) = bought.map(|at| &sent[at]) else {
            panic!("a battle pass purchase notify expected");
        };

        assert_eq!(
            bought.product_play_type,
            ProductPlayType::BattlePassNormal.code()
        );
        assert_eq!(unlock_paid(&mut harness.world, player), Err(Retcode::FAIL));
    }

    #[test]
    fn the_viewed_flag_is_set_for_the_running_schedule_only() {
        let mut harness = at_level(0);
        let ctx = harness.ctx();
        let viewed = |schedule_id| SetBattlePassViewedReq {
            schedule_id,
            ..SetBattlePassViewedReq::default()
        };

        let wrong = on_set_viewed(&mut harness.world, &ctx, viewed(OLD_SCHEDULE));
        let right = on_set_viewed(&mut harness.world, &ctx, viewed(SCHEDULE));

        assert_eq!(wrong.retcode, Retcode::FAIL.0);
        assert_eq!((right.retcode, right.schedule_id), (0, SCHEDULE));
        assert!(harness.pass().viewed);
    }

    #[test]
    fn the_product_request_names_the_running_schedule() {
        let mut idle = Harness::new();
        let ctx = idle.ctx();
        let hymn = GetBattlePassProductReq {
            battle_pass_product_play_type: ProductPlayType::BattlePassNormal.code(),
            ..GetBattlePassProductReq::default()
        };

        let none = on_get_product(&mut idle.world, &ctx, hymn.clone());
        let mut harness = at_level(0);
        let some = on_get_product(&mut harness.world, &ctx, hymn);

        assert_eq!(none.retcode, Retcode::BATTLE_PASS_NO_SCHEDULE.0);
        assert_eq!((some.retcode, some.cur_schedule_id), (0, SCHEDULE));
    }

    #[test]
    fn the_product_request_answers_the_play_types_product_and_tier() {
        let mut harness = at_level(0);
        let ctx = harness.ctx();
        let ask = |battle_pass_product_play_type| GetBattlePassProductReq {
            battle_pass_product_play_type,
            ..GetBattlePassProductReq::default()
        };

        let normal = on_get_product(&mut harness.world, &ctx, ask(1));
        let extra = on_get_product(&mut harness.world, &ctx, ask(2));
        let upgrade = on_get_product(&mut harness.world, &ctx, ask(3));
        let unknown = on_get_product(&mut harness.world, &ctx, ask(4));

        assert_eq!(
            (normal.product_id.as_str(), normal.price_tier.as_str()),
            (BP_NORMAL_PRODUCT, "Tier_10")
        );
        assert_eq!(
            (extra.product_id.as_str(), extra.price_tier.as_str()),
            (BP_EXTRA_PRODUCT, "Tier_20")
        );
        assert_eq!(
            (upgrade.retcode, upgrade.product_id.as_str()),
            (Retcode::FAIL.0, "")
        );
        assert_eq!(
            (
                unknown.retcode,
                unknown.cur_schedule_id,
                unknown.product_id.as_str()
            ),
            (Retcode::FAIL.0, 0, "")
        );
    }

    #[test]
    fn the_product_request_refuses_a_pass_already_bought() {
        let mut harness = at_level(0);
        let ctx = harness.ctx();
        let ask = |battle_pass_product_play_type| GetBattlePassProductReq {
            battle_pass_product_play_type,
            ..GetBattlePassProductReq::default()
        };

        harness.pass_mut().track = Track::Paid;

        let normal = on_get_product(&mut harness.world, &ctx, ask(1));
        let upgrade = on_get_product(&mut harness.world, &ctx, ask(3));

        assert_eq!(
            (
                normal.retcode,
                normal.cur_schedule_id,
                normal.product_id.as_str()
            ),
            (Retcode::BATTLE_PASS_HAS_BUYED.0, 0, "")
        );
        assert_eq!(normal.battle_pass_product_play_type, 1);
        assert_eq!(
            (upgrade.retcode, upgrade.product_id.as_str()),
            (0, BP_UPGRADE_PRODUCT)
        );
    }

    #[test]
    fn the_schedule_names_all_five_battle_pass_products() {
        let harness = at_level(1);

        let schedule = schedule_proto(&harness.world, harness.player).unwrap();
        let product = schedule.product_info.unwrap();

        assert_eq!(product.normal_product_id, BP_NORMAL_PRODUCT);
        assert_eq!(product.extra_product_id, BP_EXTRA_PRODUCT);
        assert_eq!(product.upgrade_product_id, BP_UPGRADE_PRODUCT);
        assert_eq!(
            product.normal_discount_product_id,
            BP_NORMAL_DISCOUNT_PRODUCT
        );
        assert_eq!(product.extra_discount_product_id, BP_EXTRA_DISCOUNT_PRODUCT);
    }

    #[test]
    fn a_paid_track_is_flagged_bought_on_the_pc_platform() {
        let mut harness = at_level(1);

        let free = schedule_proto(&harness.world, harness.player).unwrap();
        harness.pass_mut().track = Track::Paid;
        let paid = schedule_proto(&harness.world, harness.player).unwrap();

        assert_eq!((free.paid_platform_flags, paid.paid_platform_flags), (0, 2));
    }

    #[test]
    fn the_login_notify_carries_the_season_and_its_missions() {
        let mut harness = at_level(1);
        let player = harness.player;

        notify_all(&mut harness.world, player);

        let [notify] = &harness.sent_of::<BattlePassAllDataNotify>()[..] else {
            panic!("one notify expected");
        };

        assert!(notify.have_cur_schedule);
        let schedule = notify.cur_schedule.as_ref().unwrap();
        assert_eq!((schedule.schedule_id, schedule.level), (SCHEDULE, 1));
        assert_eq!(schedule.cur_cycle.as_ref().unwrap().cycle_idx, 1);
        assert_eq!(notify.mission_list.len(), 4);
    }

    #[test]
    fn both_notifies_carry_the_seasons_viewed_flag_beside_the_schedule() {
        for viewed in [false, true] {
            let mut harness = at_level(0);
            let player = harness.player;
            harness.pass_mut().viewed = viewed;

            notify_all(&mut harness.world, player);
            let [all] = &harness.sent_of::<BattlePassAllDataNotify>()[..] else {
                panic!("one login notify expected");
            };

            send_cur_schedule(&mut harness.world, player);
            let [update] = &harness.sent_of::<BattlePassCurScheduleUpdateNotify>()[..] else {
                panic!("one schedule notify expected");
            };

            assert_eq!((all.is_viewed, update.is_viewed), (viewed, viewed));
        }
    }

    #[test]
    fn the_schedule_offers_plan_one_on_every_tier() {
        let mut harness = at_level(0);
        let player = harness.player;

        notify_all(&mut harness.world, player);

        let [notify] = &harness.sent_of::<BattlePassAllDataNotify>()[..] else {
            panic!("one notify expected");
        };

        let schedule = notify.cur_schedule.as_ref().unwrap();
        let plan_one = |tier| BattlePassRewardPlanOption {
            option_value: tier,
            battle_pass_plan: 1,
            ..BattlePassRewardPlanOption::default()
        };

        let expected: Vec<_> = (1..=5).map(plan_one).collect();
        assert_eq!(schedule.reward_plan_option_list, expected);
        assert_eq!(notify.battle_pass_plan, 0);
    }

    fn planned_at_level(level: u32) -> Harness {
        let mut harness = Harness::new();
        harness.open_season(SEASON, PLANNED_SCHEDULE);
        harness.pass_mut().level = level;
        harness.sent();

        harness
    }

    fn drawn_plans(schedule: &BattlePassSchedule) -> Vec<(u32, bool, u32)> {
        let options = schedule.reward_plan_option_list.iter();
        let drawn = |option: &BattlePassRewardPlanOption| {
            (
                option.option_value,
                option.option_flag,
                option.battle_pass_plan,
            )
        };

        options.map(drawn).collect()
    }

    fn planned_on(plan: u32) -> Vec<(u32, bool, u32)> {
        let on_plan = |(value, flag): (u32, bool)| (value, flag, plan);
        PLANNED_OPTIONS.map(on_plan).to_vec()
    }

    #[test]
    fn a_plan_row_sends_its_options_and_its_plan() {
        let mut harness = planned_at_level(0);
        let player = harness.player;

        notify_all(&mut harness.world, player);
        let [all] = &harness.sent_of::<BattlePassAllDataNotify>()[..] else {
            panic!("one login notify expected");
        };

        send_cur_schedule(&mut harness.world, player);

        let schedule = all.cur_schedule.as_ref().unwrap();
        assert_eq!(drawn_plans(schedule), planned_on(PLAN_2));
        assert_eq!(all.battle_pass_plan, PLAN_2);
        let [update] = &harness.sent_of::<BattlePassCurScheduleUpdateNotify>()[..] else {
            panic!("one schedule notify expected");
        };

        assert_eq!(update.battle_pass_plan, PLAN_2);
    }

    #[test]
    fn a_chosen_plan_lands_on_each_option_of_the_plan_row_by_position() {
        let mut harness = planned_at_level(1);

        let sent = choose_plan(&mut harness, 1);
        let claim = take(&mut harness, vec![option(1, Track::Free, FREE_REWARD)]);

        let [
            Packet::BattlePassSetRewardPlanRsp(rsp),
            Packet::BattlePassCurScheduleUpdateNotify(notify),
        ] = &sent[..]
        else {
            panic!("the reply then the schedule notify expected: {sent:?}");
        };

        assert_eq!(rsp.affected_tier_id_list, [1, 2, 3]);
        let every_tier = BTreeMap::from([(1, 1), (2, 1), (3, 1)]);
        assert_eq!(harness.pass().reward_plans, every_tier);
        let schedule = notify.cur_schedule.as_ref().unwrap();
        assert_eq!(drawn_plans(schedule), planned_on(1));
        assert_eq!(notify.battle_pass_plan, PLAN_2);
        assert_eq!(claim.retcode, 0);
    }

    #[test]
    fn a_choice_saved_on_tiers_one_to_five_draws_on_every_option_of_a_plan_row() {
        let mut harness = planned_at_level(0);
        harness.pass_mut().reward_plans = (1..=5).map(|tier| (tier, 1)).collect();
        let player = harness.player;

        send_cur_schedule(&mut harness.world, player);

        let [notify] = &harness.sent_of::<BattlePassCurScheduleUpdateNotify>()[..] else {
            panic!("one schedule notify expected");
        };

        let schedule = notify.cur_schedule.as_ref().unwrap();
        assert_eq!(drawn_plans(schedule), planned_on(1));
    }

    #[test]
    fn a_reward_follows_the_plan_rows_plan_until_one_is_chosen() {
        let mut harness = planned_at_level(1);

        let row_plan = take(&mut harness, vec![option(1, Track::Free, PLAN_2_REWARD)]);
        let index_plan = take(&mut harness, vec![option(1, Track::Free, FREE_REWARD)]);

        assert_eq!(row_plan.retcode, 0);
        assert_eq!(index_plan.retcode, Retcode::FAIL.0);
        assert_eq!(harness.count(GEM), 20);
    }

    #[test]
    fn choosing_a_plan_answers_then_redraws_the_schedule_on_every_tier() {
        let mut harness = at_level(0);

        let sent = choose_plan(&mut harness, PLAN_2);

        let [
            Packet::BattlePassSetRewardPlanRsp(rsp),
            Packet::BattlePassCurScheduleUpdateNotify(notify),
        ] = &sent[..]
        else {
            panic!("the reply then the schedule notify expected: {sent:?}");
        };

        assert_eq!(rsp.retcode, 0);
        assert_eq!(rsp.battle_pass_plan, PLAN_2);
        assert_eq!(rsp.affected_tier_id_list, [1, 2, 3, 4, 5]);
        let every_tier: BTreeMap<u32, u32> = (1..=5).map(|tier| (tier, PLAN_2)).collect();
        assert_eq!(harness.pass().reward_plans, every_tier);
        let schedule = notify.cur_schedule.clone().unwrap();
        let options = schedule.reward_plan_option_list.iter();
        let plans: Vec<_> = options.map(|option| option.battle_pass_plan).collect();
        assert_eq!(plans, [PLAN_2; 5]);
    }

    #[test]
    fn a_plan_the_pack_lacks_or_a_choice_without_a_season_is_refused() {
        let mut harness = at_level(0);
        let mut idle = Harness::new();

        let unknown = choose_plan(&mut harness, 9);
        let no_season = choose_plan(&mut idle, PLAN_2);

        assert_eq!(unknown.len(), 1);
        assert_eq!(plan_reply(&unknown).retcode, Retcode::FAIL.0);
        assert!(harness.pass().reward_plans.is_empty());
        let no_season = plan_reply(&no_season).retcode;
        assert_eq!(no_season, Retcode::BATTLE_PASS_NO_SCHEDULE.0);
    }

    #[test]
    fn a_reward_follows_the_chosen_plan() {
        let mut harness = at_level(1);

        let before = take(&mut harness, vec![option(1, Track::Free, PLAN_2_REWARD)]);
        choose_plan(&mut harness, PLAN_2);
        let old_plan = take(&mut harness, vec![option(1, Track::Free, FREE_REWARD)]);
        let new_plan = take(&mut harness, vec![option(1, Track::Free, PLAN_2_REWARD)]);

        assert_eq!(before.retcode, Retcode::FAIL.0);
        assert_eq!(old_plan.retcode, Retcode::FAIL.0);
        assert_eq!(new_plan.retcode, 0);
        assert_eq!(harness.count(GEM), 20);
    }

    fn taken_rewards(harness: &mut Harness) -> Vec<(u32, Track, RewardId)> {
        let player = harness.player;
        send_cur_schedule(&mut harness.world, player);

        let schedules = harness.sent_of::<BattlePassCurScheduleUpdateNotify>();
        let schedule = schedules.last().unwrap().cur_schedule.clone().unwrap();
        let tags = schedule.reward_taken_list.iter();
        let track = |tag: &BattlePassRewardTag| {
            let code = u32::try_from(tag.unlock_status.0).unwrap();
            Track::of(code).unwrap()
        };

        tags.map(|tag| (tag.level, track(tag), RewardId(tag.reward_id)))
            .collect()
    }

    #[test]
    fn a_level_taken_under_one_plan_is_not_paid_again_after_a_switch() {
        let mut harness = at_level(1);

        take(&mut harness, vec![option(1, Track::Free, FREE_REWARD)]);
        choose_plan(&mut harness, PLAN_2);
        let switched = take(&mut harness, vec![option(1, Track::Free, PLAN_2_REWARD)]);

        assert_eq!(switched.retcode, Retcode::FAIL.0);
        assert_eq!(harness.count(GEM), 10);
    }

    #[test]
    fn the_taken_list_marks_a_claimed_levels_track_taken_on_every_plan() {
        let mut harness = at_level(1);
        harness.pass_mut().track = Track::Paid;

        take(&mut harness, vec![option(1, Track::Free, FREE_REWARD)]);
        choose_plan(&mut harness, PLAN_2);

        let taken = taken_rewards(&mut harness);
        let free = [
            (1, Track::Free, FREE_REWARD),
            (1, Track::Free, PLAN_2_REWARD),
        ];
        assert_eq!(taken, free);
    }

    #[test]
    fn a_claimed_levels_other_plans_stay_taken_after_a_relog() {
        let mut harness = at_level(1);
        take(&mut harness, vec![option(1, Track::Free, FREE_REWARD)]);
        choose_plan(&mut harness, PLAN_2);

        harness.relog();
        let switched = take(&mut harness, vec![option(1, Track::Free, PLAN_2_REWARD)]);

        assert_eq!(switched.retcode, Retcode::FAIL.0);
        let taken = taken_rewards(&mut harness);
        let free = [
            (1, Track::Free, FREE_REWARD),
            (1, Track::Free, PLAN_2_REWARD),
        ];
        assert_eq!(taken, free);
    }

    #[test]
    fn a_switched_plan_pays_no_paid_reward_of_a_level_the_old_plan_paid() {
        let mut harness = at_level(1);
        harness.pass_mut().track = Track::Paid;

        let first_list = take(
            &mut harness,
            vec![
                option(1, Track::Paid, PAID_REWARD),
                option(1, Track::Paid, SHARED_PAID_REWARD),
            ],
        );
        choose_plan(&mut harness, PLAN_2);
        let shared = take(
            &mut harness,
            vec![option(1, Track::Paid, SHARED_PAID_REWARD)],
        );
        let second_list = take(
            &mut harness,
            vec![option(1, Track::Paid, PLAN_2_PAID_REWARD)],
        );

        assert_eq!(first_list.take_option_list.len(), 2);
        assert_eq!(shared.retcode, Retcode::FAIL.0);
        assert_eq!(second_list.retcode, Retcode::FAIL.0);
        let paid: Vec<_> = taken_rewards(&mut harness)
            .into_iter()
            .map(|(_, _, reward_id)| reward_id)
            .collect();
        assert_eq!(paid, [PAID_REWARD, PLAN_2_PAID_REWARD, SHARED_PAID_REWARD]);
    }

    #[test]
    fn a_shared_paid_reward_taken_alone_leaves_the_switched_plans_list_open() {
        let mut harness = at_level(1);
        harness.pass_mut().track = Track::Paid;
        take(
            &mut harness,
            vec![option(1, Track::Paid, SHARED_PAID_REWARD)],
        );

        choose_plan(&mut harness, PLAN_2);
        let switched = take(
            &mut harness,
            vec![option(1, Track::Paid, PLAN_2_PAID_REWARD)],
        );

        assert_eq!(switched.retcode, 0);
        assert_eq!(harness.count(GEM), 3);
    }

    #[test]
    fn a_plan_row_on_two_plans_pays_a_level_from_one_of_them() {
        let mut harness = Harness::new();
        harness.open_season(SEASON, TWO_PLAN_SCHEDULE);
        harness.pass_mut().level = 1;
        harness.sent();

        let both = take(
            &mut harness,
            vec![
                option(1, Track::Free, FREE_REWARD),
                option(1, Track::Free, PLAN_2_REWARD),
            ],
        );

        assert_eq!(both.take_option_list, [option(1, Track::Free, FREE_REWARD)]);
        assert_eq!(harness.count(GEM), 10);
        let taken = taken_rewards(&mut harness);
        let free = [
            (1, Track::Free, FREE_REWARD),
            (1, Track::Free, PLAN_2_REWARD),
        ];
        assert_eq!(taken, free);
    }

    #[test]
    fn a_schedule_on_another_reward_index_offers_and_pays_that_plan() {
        let mut harness = Harness::new();
        harness.open_season(SEASON, PLAN_2_SCHEDULE);
        harness.pass_mut().level = 1;
        harness.sent();
        let player = harness.player;

        notify_all(&mut harness.world, player);
        let [notify] = &harness.sent_of::<BattlePassAllDataNotify>()[..] else {
            panic!("one notify expected");
        };

        let plan_one = take(&mut harness, vec![option(1, Track::Free, FREE_REWARD)]);
        let plan_two = take(&mut harness, vec![option(1, Track::Free, PLAN_2_REWARD)]);

        let schedule = notify.cur_schedule.as_ref().unwrap();
        let options = schedule.reward_plan_option_list.iter();
        let plans: Vec<_> = options.map(|option| option.battle_pass_plan).collect();
        assert_eq!(plans, [PLAN_2; 5]);
        assert_eq!(plan_one.retcode, Retcode::FAIL.0);
        assert_eq!(plan_two.retcode, 0);
    }
}
