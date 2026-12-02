//! Official `SalesmanMpActivity`: a delivery a day for a drawn reward, and its special reward.

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic;
use open_shen_player_core::item::{self, ActionReason, Cost};
use open_shen_player_quest::event::TalkFinished;
use open_shen_player_watcher::{self as watcher, Step, WatcherConfig};
use open_shen_proto::game::activity_info::Detail;
use open_shen_proto::game::{
    ActionReasonType, GetAuthSalesmanInfoReq, GetAuthSalesmanInfoRsp, SalesmanActivityDetailInfo,
    SalesmanDeliverItemReq, SalesmanDeliverItemRsp, SalesmanStatusType,
    SalesmanTakeSpecialRewardReq, SalesmanTakeSpecialRewardRsp,
};
use open_shen_resources::{
    ActivityCondItem, NewActivityCondType, NewActivityType, ResourcePack, SalesmanObtainMethod,
    SalesmanRewardType, TypeName, WatcherTriggerType, reward,
};
use open_shen_types::{DropId, ItemCount, ItemId, Retcode, RewardId};
use tracing::{debug, warn};

use crate::calendar::schedule_day_index;
use crate::cond::{Notify, update_record_conds};
use crate::ids::{ActivityId, ActivityScheduleId};
use crate::info::send_info;
use crate::kind::ActivityKind;
use crate::proto::SalesmanMpDetailBin;
use crate::record::{Activities, OpenAnim, read_detail, write_detail};
use crate::score::reward_item_limit;

pub(crate) const KIND: ActivityKind = ActivityKind {
    on_start: refresh_day,
    on_login: refresh_day,
    on_daily_refresh: refresh_day_and_send,
    cond,
    detail,
    ..ActivityKind::base(NewActivityType::SalesmanMp)
};

/// Official `recordSalesmanTalkOnTalkFinish`'s cap.
const MAX_FINISHED_TALKS: usize = 100;

/// Official `getDayIndexByCurrentTime`: 0 before the begin and past the row's last day.
fn day_index_now(world: &World, schedule: ActivityScheduleId) -> u32 {
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.activity().salesman.salesmen.get(schedule.0) else {
        return 0;
    };
    let day = schedule_day_index(world, schedule).unwrap_or(0);
    let days = u32::try_from(row.daily_config_id_list.len()).unwrap_or(u32::MAX);

    if day > days { 0 } else { day }
}

fn refresh_day(world: &mut World, player: Entity, activity: ActivityId) {
    advance_day(world, player, activity);
}

/// Official `onRefresh`: the day moves, then the conds and the info.
fn refresh_day_and_send(world: &mut World, player: Entity, activity: ActivityId) {
    advance_day(world, player, activity);
    update_record_conds(world, player, activity, Notify::Send);
    send_info(world, player, activity);
}

/// Official `refreshDayIndexByCurrentTime`; true when a later day began.
fn advance_day(world: &mut World, player: Entity, activity: ActivityId) -> bool {
    let Some(schedule) = schedule_of(world, player, activity) else {
        return false;
    };
    let day = day_index_now(world, schedule);
    let mut detail =
        read_detail::<SalesmanMpDetailBin>(world, player, activity).unwrap_or_default();
    if day == 0 || day <= detail.day_index {
        return false;
    }

    detail.day_index = day;
    detail.status = SalesmanStatusType::UNSTARTED.0;
    if let Some(mut activities) = world.get_mut::<Activities>(player)
        && let Some(record) = activities.records.get_mut(&activity)
    {
        record.open_anim = OpenAnim::Pending;
    }
    draw_normal_reward(world, schedule, &mut detail);
    write_detail(world, player, activity, &detail);

    true
}

fn schedule_of(world: &World, player: Entity, activity: ActivityId) -> Option<ActivityScheduleId> {
    let record = world.get::<Activities>(player)?.get(activity)?;
    Some(record.schedule_id)
}

/// Official `updateNormalReward`; a row with every reward drawn draws nothing.
fn draw_normal_reward(
    world: &mut World,
    schedule: ActivityScheduleId,
    detail: &mut SalesmanMpDetailBin,
) {
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.activity().salesman.salesmen.get(schedule.0) else {
        return;
    };
    let mut rng = world.resource_mut::<WorldRng>();
    let picked = pick_normal_reward(
        &row.normal_reward_id_list,
        &detail.normal_rewards,
        &mut |bound| rng.below(bound),
    );
    let Some(reward) = picked else {
        return debug!("salesman schedule {schedule:?} has no normal reward left to draw");
    };

    detail.normal_rewards.push(reward);
}

/// Official `randNewNormalReward`: one of `listed` not in `drawn`, at random.
fn pick_normal_reward(
    listed: &[u32],
    drawn: &[u32],
    below: &mut dyn FnMut(u32) -> u32,
) -> Option<u32> {
    let candidates: Vec<u32> = listed
        .iter()
        .copied()
        .filter(|reward| !drawn.contains(reward))
        .collect();
    if candidates.is_empty() {
        return None;
    }
    let bound = u32::try_from(candidates.len()).unwrap_or(u32::MAX);

    candidates.get(below(bound) as usize).copied()
}

/// Official `getActivityIdByScheduleId`, `findActivity<SalesmanMpActivity>` and `isOpening`.
fn opening_by_schedule(
    world: &World,
    player: Entity,
    schedule_id: u32,
) -> Result<ActivityId, Retcode> {
    let activities = world
        .get::<Activities>(player)
        .ok_or(Retcode::NOT_FOUND_CONFIG)?;
    let data = world.resource::<GameData>().0.clone();
    let rows = &data.activity().activities;
    let salesman = TypeName::Known(NewActivityType::SalesmanMp);
    let mut held = activities.iter().filter(|(id, record)| {
        let of_kind = rows
            .get(id.0)
            .is_some_and(|row| row.activity_type == salesman);
        of_kind && record.schedule_id.0 == schedule_id
    });
    let Some((&activity, record)) = held.next() else {
        return Err(Retcode::NOT_FOUND_CONFIG);
    };
    let now = world.resource::<WallClock>().now();

    if record.is_opening(now) {
        Ok(activity)
    } else {
        Err(Retcode::ACTIVITY_CLOSE)
    }
}

/// The world's owner when the player is a guest; `FAIL` when the owner is not in the world.
fn guest_of(world: &World, player: Entity) -> Result<Option<Entity>, Retcode> {
    let owner_uid = world.resource::<WorldOwner>().uid;
    if world
        .get::<PlayerUid>(player)
        .is_some_and(|uid| uid.0 == owner_uid)
    {
        return Ok(None);
    }
    let owner = world.resource::<PlayerIndex>().get(owner_uid);
    let owner = owner.ok_or_else(|| {
        warn!("salesman: world owner {owner_uid:?} is not in the world");
        Retcode::FAIL
    })?;

    Ok(Some(owner))
}

fn is_opening(world: &World, player: Entity, activity: ActivityId) -> bool {
    let now = world.resource::<WallClock>().now();
    let record = world
        .get::<Activities>(player)
        .and_then(|all| all.get(activity));
    record.is_some_and(|record| record.is_opening(now))
}

/// Official `getOwnerCurRewardId`: the owner's day reward, else the player's own; 0 for none.
fn owner_reward(world: &mut World, player: Entity, activity: ActivityId) -> Result<u32, Retcode> {
    let owner = guest_of(world, player)?;
    let owner = owner.filter(|&owner| is_opening(world, owner, activity));
    let reward = current_reward(world, owner.unwrap_or(player), activity);

    start_day(world, player, activity);
    Ok(reward)
}

/// Official `getCurRewardId`: the last drawn normal reward.
fn current_reward(world: &World, player: Entity, activity: ActivityId) -> u32 {
    let detail = read_detail::<SalesmanMpDetailBin>(world, player, activity).unwrap_or_default();
    detail.normal_rewards.last().copied().unwrap_or(0)
}

/// Official `tryUpdateStatus`.
fn start_day(world: &mut World, player: Entity, activity: ActivityId) {
    let mut detail =
        read_detail::<SalesmanMpDetailBin>(world, player, activity).unwrap_or_default();
    if detail.status > SalesmanStatusType::UNSTARTED.0 {
        return;
    }

    detail.status = SalesmanStatusType::STARTED.0;
    write_detail(world, player, activity, &detail);
    send_info(world, player, activity);
    update_record_conds(world, player, activity, Notify::Send);
}

/// Official `onSalesmanDeliverItemReq` then `deliverItemToSalesman`.
pub fn deliver_item(world: &mut World, player: Entity, schedule_id: u32) -> Result<(), Retcode> {
    let activity = opening_by_schedule(world, player, schedule_id)?;
    let detail = read_detail::<SalesmanMpDetailBin>(world, player, activity).unwrap_or_default();
    let day = detail.day_index;
    if day == 0 {
        return Err(Retcode::ACTIVITY_CLOSE);
    }
    if detail.last_deliver_day_index >= day {
        return Err(Retcode::SALESMAN_ALREADY_DELIVERED);
    }
    if deliver_count(&detail) >= day {
        return Err(Retcode::FAIL);
    }
    let reward_id = owner_reward(world, player, activity)?;
    if reward_id == 0 {
        return Err(Retcode::FAIL);
    }
    let data = world.resource::<GameData>().0.clone();
    let schedule = schedule_of(world, player, activity).ok_or(Retcode::FAIL)?;
    let Some(daily) = data.activity().salesman.daily(schedule.0, day) else {
        return Err(Retcode::NOT_FOUND_CONFIG);
    };
    let cost = Cost(daily.cost_item_list.clone());
    let token = item::check_cost(
        world,
        player,
        &cost,
        ActionReasonType::SALESMAN_DELIVER_ITEM,
    )
    .map_err(|code| Retcode(code.0))?;
    let items = reward::items(&data, RewardId(reward_id)).map_err(|error| {
        warn!("salesman reward {reward_id} does not resolve: {error}");
        Retcode::FAIL
    })?;
    let reason = grant_reason(&data, activity);
    item::check_grant(world, player, &items, reason).map_err(|code| Retcode(code.0))?;

    item::pay(world, token);
    if item::check_and_record_reward(world, player, RewardId(reward_id), reason.item_limit) {
        item::grant(world, player, &items, reason);
    }
    // Reread: the owner's reward lookup may have started the day.
    let mut detail =
        read_detail::<SalesmanMpDetailBin>(world, player, activity).unwrap_or_default();
    detail.deliver_day_indexes.push(day);
    detail.last_deliver_day_index = day;
    detail.status = SalesmanStatusType::DELIVERED.0;
    detail.obtained_normal_rewards.push(reward_id);
    write_detail(world, player, activity, &detail);
    send_info(world, player, activity);
    update_record_conds(world, player, activity, Notify::Send);
    watcher::report_with(
        world,
        player,
        WatcherTriggerType::DeliverItemToSalesman,
        &(),
        one_step,
    );

    Ok(())
}

/// Official `DeliverItemToSalesmanWatcher`: one per delivery, whatever its params.
fn one_step(_: &WatcherConfig, _: &()) -> Option<Step> {
    Some(Step::Add(1))
}

/// Official `deliver_count_`.
fn deliver_count(detail: &SalesmanMpDetailBin) -> u32 {
    u32::try_from(detail.deliver_day_indexes.len()).unwrap_or(u32::MAX)
}

/// Official `ACTION_REASON_SALESMAN_MP_REWARD` under the kind's reward item limit.
fn grant_reason(data: &ResourcePack, activity: ActivityId) -> ActionReason {
    let limit = reward_item_limit(data, activity);
    ActionReason::limited(ActionReasonType::SALESMAN_MP_REWARD, limit)
}

/// Official `onSalesmanTakeSpecialRewardReq` then `takeSpecialReward`.
pub fn take_special_reward(
    world: &mut World,
    player: Entity,
    schedule_id: u32,
) -> Result<(), Retcode> {
    let activity = opening_by_schedule(world, player, schedule_id)?;
    let data = world.resource::<GameData>().0.clone();
    let schedule = schedule_of(world, player, activity).ok_or(Retcode::FAIL)?;
    let Some(row) = data.activity().salesman.salesmen.get(schedule.0) else {
        // Official logs it and answers 0.
        debug!("salesman schedule {schedule:?} has no row, its special reward is skipped");
        return Ok(());
    };
    let mut detail =
        read_detail::<SalesmanMpDetailBin>(world, player, activity).unwrap_or_default();
    if detail.day_index == 0 {
        return Err(Retcode::ACTIVITY_CLOSE);
    }
    let special = &row.special_reward;
    let delivered = deliver_count(&detail);
    if delivered > detail.day_index
        || special.obtain_method != SalesmanObtainMethod::DayAccumulation
    {
        return Err(Retcode::FAIL);
    }
    let needed = special.day_count().ok_or(Retcode::FAIL)?;
    if delivered < needed || detail.is_has_taken_special_reward {
        return Err(Retcode::FAIL);
    }
    let owner = guest_of(world, player)?;
    if owner.is_some_and(|owner| !is_opening(world, owner, activity)) {
        return Err(Retcode::FAIL);
    }

    let reason = grant_reason(&data, activity);
    let obtained = match special.reward_type {
        // Official swaps the names: `Material` grants a reward, `Reward` adds an item.
        SalesmanRewardType::Material => {
            let reward_id = RewardId(special.id);
            let items = reward::items(&data, reward_id).map_err(|error| {
                warn!("salesman special reward {reward_id:?} does not resolve: {error}");
                Retcode::FAIL
            })?;
            item::check_grant(world, player, &items, reason).map_err(|code| Retcode(code.0))?;
            if item::check_and_record_reward(world, player, reward_id, reason.item_limit) {
                item::grant(world, player, &items, reason);
            }
            &mut detail.obtained_special_rewards
        }
        SalesmanRewardType::Reward => {
            let items = [ItemCount {
                item: ItemId(special.id),
                count: 1,
            }];
            item::check_grant(world, player, &items, reason).map_err(|code| Retcode(code.0))?;
            item::grant(world, player, &items, reason);
            &mut detail.obtained_special_materials
        }
        SalesmanRewardType::Drop => {
            let drop = DropId(special.id);
            item::check_drop_loose(world, player, drop, reason).map_err(|code| Retcode(code.0))?;
            let level = basic::level(world, player);
            let rolled = item::roll_drop(world, player, drop, 1, level, reason.item_limit)
                .map_err(|error| {
                    warn!("salesman special drop {} not rolled: {error}", special.id);
                    Retcode::FAIL
                })?;
            item::grant(world, player, &rolled, reason);
            &mut detail.obtained_special_drops
        }
    };
    obtained.push(special.id);
    detail.is_has_taken_special_reward = true;
    write_detail(world, player, activity, &detail);
    send_info(world, player, activity);

    Ok(())
}

pub(crate) fn on_deliver_item(
    world: &mut World,
    ctx: &HandlerCtx,
    req: SalesmanDeliverItemReq,
) -> SalesmanDeliverItemRsp {
    let delivered = deliver_item(world, ctx.player, req.schedule_id);

    SalesmanDeliverItemRsp {
        retcode: delivered.err().unwrap_or(Retcode::SUCC).0,
        schedule_id: req.schedule_id,
        ..SalesmanDeliverItemRsp::default()
    }
}

pub(crate) fn on_take_special_reward(
    world: &mut World,
    ctx: &HandlerCtx,
    req: SalesmanTakeSpecialRewardReq,
) -> SalesmanTakeSpecialRewardRsp {
    let taken = take_special_reward(world, ctx.player, req.schedule_id);

    SalesmanTakeSpecialRewardRsp {
        retcode: taken.err().unwrap_or(Retcode::SUCC).0,
        schedule_id: req.schedule_id,
        ..SalesmanTakeSpecialRewardRsp::default()
    }
}

pub(crate) fn on_get_auth_info(
    world: &mut World,
    ctx: &HandlerCtx,
    req: GetAuthSalesmanInfoReq,
) -> GetAuthSalesmanInfoRsp {
    let reward = auth_reward(world, ctx.player, req.schedule_id);

    GetAuthSalesmanInfoRsp {
        retcode: reward.err().unwrap_or(Retcode::SUCC).0,
        schedule_id: req.schedule_id,
        day_reward_id: reward.unwrap_or(0),
        ..GetAuthSalesmanInfoRsp::default()
    }
}

/// Official `onGetAuthSalesmanInfoReq`: the world owner's day reward, else the player's own.
pub fn auth_reward(world: &mut World, player: Entity, schedule_id: u32) -> Result<u32, Retcode> {
    let activity = opening_by_schedule(world, player, schedule_id)?;
    owner_reward(world, player, activity)
}

/// Official `onCompleteTalkEvent`'s salesman MP half.
pub(crate) fn on_talk_finished(world: &mut World, event: &TalkFinished) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    for activity in opening_salesmen(world, player) {
        record_talk(world, player, activity, event.talk_id.0);
    }
}

fn opening_salesmen(world: &World, player: Entity) -> Vec<ActivityId> {
    let Some(activities) = world.get::<Activities>(player) else {
        return Vec::new();
    };
    let data = world.resource::<GameData>().0.clone();
    let rows = &data.activity().activities;
    let salesman = TypeName::Known(NewActivityType::SalesmanMp);
    let now = world.resource::<WallClock>().now();
    let opening = activities.iter().filter(|(id, record)| {
        let of_kind = rows
            .get(id.0)
            .is_some_and(|row| row.activity_type == salesman);
        of_kind && record.is_opening(now)
    });

    opening.map(|(&id, _)| id).collect()
}

/// Official `recordSalesmanTalkOnTalkFinish`.
fn record_talk(world: &mut World, player: Entity, activity: ActivityId, talk_id: u32) {
    let mut detail =
        read_detail::<SalesmanMpDetailBin>(world, player, activity).unwrap_or_default();
    if detail.finished_talks.len() >= MAX_FINISHED_TALKS {
        return warn!("salesman activity {activity:?}: finished talks full, {talk_id} dropped");
    }
    if detail.finished_talks.contains(&talk_id) {
        return;
    }

    detail.finished_talks.push(talk_id);
    write_detail(world, player, activity, &detail);
    update_record_conds(world, player, activity, Notify::Send);
}

/// Official `checkCondIsMeet`'s salesman MP types.
fn cond(
    world: &World,
    player: Entity,
    activity: ActivityId,
    item: &ActivityCondItem,
) -> Option<bool> {
    let TypeName::Known(cond_type) = &item.cond_type else {
        return None;
    };
    let detail = read_detail::<SalesmanMpDetailBin>(world, player, activity).unwrap_or_default();
    let finished = |talk: Option<i64>| {
        let talk = talk.and_then(|talk| u32::try_from(talk).ok());
        talk.map(|talk| detail.finished_talks.contains(&talk))
    };

    match cond_type {
        NewActivityCondType::SalesmanCanDeliver => {
            Some(detail.last_deliver_day_index < detail.day_index)
        }
        NewActivityCondType::SalesmanCanGetReward => {
            let rewarded = u32::try_from(detail.obtained_normal_rewards.len()).unwrap_or(u32::MAX);
            Some(rewarded < deliver_count(&detail))
        }
        NewActivityCondType::FinishTalk => Some(finished(item.param(0)) == Some(true)),
        NewActivityCondType::NotFinishTalk => Some(finished(item.param(0)) == Some(false)),
        _ => None,
    }
}

/// Official `toClient`; no row, an unreadable day count or no drawn reward leaves it out.
fn detail(world: &World, player: Entity, activity: ActivityId) -> Option<Detail> {
    let schedule = schedule_of(world, player, activity)?;
    let data = world.resource::<GameData>().0.clone();
    let row = data.activity().salesman.salesmen.get(schedule.0)?;
    let special = &row.special_reward;
    let cond_day_count = special.day_count()?;
    let stored = read_detail::<SalesmanMpDetailBin>(world, player, activity).unwrap_or_default();
    let day_reward_id = *stored.normal_rewards.last()?;
    let delivered_today = stored
        .deliver_day_indexes
        .last()
        .is_some_and(|&day| day >= stored.day_index);

    Some(Detail::SalesmanInfo(SalesmanActivityDetailInfo {
        status: SalesmanStatusType(stored.status),
        day_index: stored.day_index,
        deliver_count: deliver_count(&stored),
        day_reward_id,
        special_reward_preview_id: special.preview_id,
        cond_day_count,
        is_has_taken_special_reward: stored.is_has_taken_special_reward,
        is_today_has_delivered: delivered_today,
        ..SalesmanActivityDetailInfo::default()
    }))
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ActivityInfoNotify;
    use open_shen_resources::{
        ActivityCondRow, ActivityWatcherRow, ConstValueRow, ConstValues, CountRange,
        DropCountLimits, DropEntry, DropRow, DropTables, ItemTables, MaterialRow, NewActivityRow,
        ResourcePack, RewardRow, SalesmanDailyRow, SalesmanRow, SalesmanSpecialReward,
        SalesmanTables, Table, TriggerConfig,
    };
    use open_shen_types::{ItemType, TalkId, Uid, UnixMillis};

    use super::*;
    use crate::record::CondState;
    use crate::testing::*;

    const SALESMAN: u32 = 5012;
    const SCHEDULE: u32 = 1;
    const HERB: ItemId = ItemId(100_001);
    /// Day 3's daily id has no daily row.
    const DAILY_IDS: [u32; 3] = [8, 9, 99];
    const NORMAL_REWARDS: [RewardId; 3] = [WATCHER_REWARD, FIVE_GEMS, LOOP_FIRST_PASS_REWARD];
    const SPECIAL_DROP: u32 = 200_010_001;
    const SPECIAL_DROP_GEMS: u32 = 7;
    const PREVIEW: u32 = 30_400;
    const UNGRANTABLE: RewardId = RewardId(5_012_901);
    const CAN_DELIVER: u32 = 5_012_001;
    const CAN_GET_REWARD: u32 = 5_012_002;
    const NOT_TALKED: u32 = 5_012_004;
    const TALK: u32 = 4_122_001;
    const DELIVER_WATCHER: u32 = 15_012_001;
    const GUEST: Uid = Uid(10_002);

    fn special(reward_type: SalesmanRewardType, id: u32) -> SalesmanSpecialReward {
        SalesmanSpecialReward {
            id,
            obtain_method: SalesmanObtainMethod::DayAccumulation,
            obtain_param: "2".into(),
            preview_id: PREVIEW,
            reward_type,
        }
    }

    fn cond_row(cond_id: u32, cond: NewActivityCondType, params: &[&str]) -> ActivityCondRow {
        ActivityCondRow {
            cond_id,
            items: vec![ActivityCondItem {
                cond_type: TypeName::Known(cond),
                params: params.iter().map(|&param| param.into()).collect(),
            }],
            ..ActivityCondRow::default()
        }
    }

    /// Schedule 1's row of three days, each costing two `HERB`, its drop once ever; `None`: no row.
    fn pack(special_reward: Option<SalesmanSpecialReward>) -> ResourcePack {
        let mut tables = activity_tables();
        let mut activities: Vec<NewActivityRow> = tables.activities.iter().cloned().collect();
        activities.push(NewActivityRow {
            activity_id: SALESMAN,
            activity_type: TypeName::Known(NewActivityType::SalesmanMp),
            watchers: vec![DELIVER_WATCHER],
            cond_group: vec![CAN_DELIVER, CAN_GET_REWARD, NOT_TALKED],
            ..NewActivityRow::default()
        });
        tables.activities = Table::from_rows("activities", activities).unwrap();
        let mut conds: Vec<ActivityCondRow> = tables.conds.iter().cloned().collect();
        conds.push(cond_row(
            CAN_DELIVER,
            NewActivityCondType::SalesmanCanDeliver,
            &[],
        ));
        conds.push(cond_row(
            CAN_GET_REWARD,
            NewActivityCondType::SalesmanCanGetReward,
            &[],
        ));
        let talk = TALK.to_string();
        conds.push(cond_row(
            NOT_TALKED,
            NewActivityCondType::NotFinishTalk,
            &[&talk],
        ));
        tables.conds = Table::from_rows("conds", conds).unwrap();
        let mut watchers: Vec<ActivityWatcherRow> = tables.watchers.iter().cloned().collect();
        watchers.push(ActivityWatcherRow {
            id: DELIVER_WATCHER,
            trigger_config: TriggerConfig {
                trigger: TypeName::Known(WatcherTriggerType::DeliverItemToSalesman),
                params: Default::default(),
            },
            progress: 10,
            ..ActivityWatcherRow::default()
        });
        tables.watchers = Table::from_rows("watchers", watchers).unwrap();
        let salesmen = special_reward.map(|special_reward| SalesmanRow {
            schedule_id: SCHEDULE,
            daily_config_id_list: DAILY_IDS.to_vec(),
            normal_reward_id_list: NORMAL_REWARDS.iter().map(|reward| reward.0).collect(),
            special_reward,
        });
        let daily = |daily_config_id| SalesmanDailyRow {
            daily_config_id,
            cost_item_list: vec![ItemCount {
                item: HERB,
                count: 2,
            }],
        };
        tables.salesman = SalesmanTables {
            salesmen: Table::from_rows("salesmen", salesmen.into_iter().collect()).unwrap(),
            dailies: Table::from_rows("dailies", vec![daily(8), daily(9)]).unwrap(),
        };

        let mut pack = test_pack();
        let reward = |reward_id, count| RewardRow {
            reward_id,
            reward_item_list: vec![ItemCount { item: GEM, count }],
        };
        let rewards = vec![
            reward(WATCHER_REWARD, 10),
            reward(FIVE_GEMS, 5),
            reward(LOOP_FIRST_PASS_REWARD, 10),
            RewardRow {
                reward_id: UNGRANTABLE,
                reward_item_list: vec![ItemCount {
                    item: NOT_MATERIAL,
                    count: 1,
                }],
            },
        ];
        let drop = DropRow {
            id: DropId(SPECIAL_DROP),
            random_type: 1,
            entries: vec![DropEntry {
                id: GEM.0,
                count: CountRange::Fixed(SPECIAL_DROP_GEMS),
                weight: 10_000,
            }],
            count_limits: DropCountLimits {
                history: Some(1),
                ..DropCountLimits::default()
            },
            ..DropRow::default()
        };
        pack.set_drops(DropTables {
            rewards: Table::from_rows("rewards", rewards).unwrap(),
            drops: Table::from_rows("drops", vec![drop]).unwrap(),
            ..DropTables::default()
        });
        let material = |id| MaterialRow {
            id,
            item_type: ItemType::Material,
            stack_limit: 9999,
            ..MaterialRow::default()
        };
        let output_control = ConstValueRow {
            name: "CONST_VALUE_OUTPUT_CONTROL_SWITCH".into(),
            value: vec!["1".into()],
        };
        pack.set_item(ItemTables {
            materials: Table::from_rows("materials", vec![material(GEM), material(HERB)]).unwrap(),
            const_values: ConstValues::from_rows("const", vec![output_control]).unwrap(),
            ..item_tables()
        });
        pack.set_activity(tables);
        pack
    }

    fn opened(special_reward: SalesmanSpecialReward) -> Harness {
        Harness::open_in(SALESMAN, pack(Some(special_reward)))
    }

    fn drop_special() -> SalesmanSpecialReward {
        special(SalesmanRewardType::Drop, SPECIAL_DROP)
    }

    fn give_herbs(harness: &mut Harness, count: u32) {
        let herbs = [ItemCount { item: HERB, count }];
        let reason = ActionReason::new(ActionReasonType::GM);
        item::grant(&mut harness.world, harness.player, &herbs, reason);
    }

    fn on_day(harness: &mut Harness, day: u64) {
        harness.advance_to(UnixMillis(BEGIN.0 + (day - 1) * DAY_MS + 1));
    }

    fn deliver(harness: &mut Harness) -> i32 {
        let req = SalesmanDeliverItemReq {
            schedule_id: SCHEDULE,
            ..SalesmanDeliverItemReq::default()
        };
        let rsp: SalesmanDeliverItemRsp = harness.request(req.into());
        assert_eq!(rsp.schedule_id, SCHEDULE);
        rsp.retcode
    }

    fn take_special(harness: &mut Harness) -> i32 {
        let req = SalesmanTakeSpecialRewardReq {
            schedule_id: SCHEDULE,
            ..SalesmanTakeSpecialRewardReq::default()
        };
        let rsp: SalesmanTakeSpecialRewardRsp = harness.request(req.into());
        assert_eq!(rsp.schedule_id, SCHEDULE);
        rsp.retcode
    }

    fn stored(harness: &Harness, player: Entity) -> SalesmanMpDetailBin {
        let activity = ActivityId(SALESMAN);
        read_detail(&harness.world, player, activity).expect("a salesman record")
    }

    fn store(harness: &mut Harness, player: Entity, detail: &SalesmanMpDetailBin) {
        write_detail(&mut harness.world, player, ActivityId(SALESMAN), detail);
    }

    fn day_reward(harness: &Harness) -> u32 {
        let stored = stored(harness, harness.player);
        *stored.normal_rewards.last().expect("a drawn reward")
    }

    fn gems_of(reward_id: u32) -> u32 {
        if reward_id == FIVE_GEMS.0 { 5 } else { 10 }
    }

    fn current_detail(harness: &Harness) -> Option<SalesmanActivityDetailInfo> {
        match detail(&harness.world, harness.player, ActivityId(SALESMAN))? {
            Detail::SalesmanInfo(detail) => Some(detail),
            _ => None,
        }
    }

    fn met(harness: &Harness, cond: u32) -> bool {
        harness
            .record(SALESMAN)
            .conds_in(CondState::Met)
            .contains(&cond)
    }

    #[test]
    fn the_draw_takes_one_listed_reward_not_drawn_before() {
        let mut bounds = Vec::new();
        let mut first = |bound| {
            bounds.push(bound);
            0
        };
        let first = pick_normal_reward(&[1, 2, 3], &[1], &mut first);
        let last = pick_normal_reward(&[1, 2, 3], &[1], &mut |bound| bound - 1);
        let none_left = pick_normal_reward(&[1, 2], &[2, 1], &mut |_| 0);

        assert_eq!(first, Some(2));
        assert_eq!(bounds, [2]);
        assert_eq!(last, Some(3));
        assert_eq!(none_left, None);
    }

    #[test]
    fn each_new_day_draws_a_reward_resets_the_status_and_replays_the_opening() {
        let mut harness = opened(drop_special());
        let first = stored(&harness, harness.player);
        harness
            .world
            .get_mut::<Activities>(harness.player)
            .unwrap()
            .records
            .get_mut(&ActivityId(SALESMAN))
            .unwrap()
            .open_anim = OpenAnim::Played;
        let player = harness.player;
        store(
            &mut harness,
            player,
            &SalesmanMpDetailBin {
                status: SalesmanStatusType::DELIVERED.0,
                ..first.clone()
            },
        );

        on_day(&mut harness, 2);
        let second = stored(&harness, harness.player);
        let sent = harness.sent_of::<ActivityInfoNotify>();
        on_day(&mut harness, 3);
        let last_day = stored(&harness, harness.player);
        on_day(&mut harness, 5);
        let past_the_rows = stored(&harness, harness.player);

        assert_eq!(first.day_index, 1);
        assert_eq!(first.status, SalesmanStatusType::UNSTARTED.0);
        assert_eq!(first.normal_rewards.len(), 1);
        assert_eq!(second.day_index, 2);
        assert_eq!(second.status, SalesmanStatusType::UNSTARTED.0);
        assert_eq!(second.normal_rewards.len(), 2);
        assert_ne!(second.normal_rewards[0], second.normal_rewards[1]);
        assert_eq!(harness.record(SALESMAN).open_anim, OpenAnim::Pending);
        assert!(!sent.is_empty());
        assert_eq!(last_day.day_index, 3);
        assert_eq!(last_day.normal_rewards.len(), 3);
        assert_eq!(past_the_rows, last_day);
    }

    #[test]
    fn a_delivery_pays_the_day_grants_its_reward_and_moves_the_watcher() {
        let mut harness = opened(drop_special());
        // Official checks the conds before `onStart` draws the day; they hold from the next check.
        harness.relog();
        give_herbs(&mut harness, 3);
        let reward = day_reward(&harness);
        let could_deliver = met(&harness, CAN_DELIVER);

        let delivered = deliver(&mut harness);

        let stored = stored(&harness, harness.player);
        let detail = current_detail(&harness).unwrap();
        assert_eq!(delivered, 0);
        assert_eq!(harness.count(HERB), 1);
        assert_eq!(harness.count(GEM), gems_of(reward));
        assert_eq!(stored.deliver_day_indexes, [1]);
        assert_eq!(stored.last_deliver_day_index, 1);
        assert_eq!(stored.status, SalesmanStatusType::DELIVERED.0);
        assert_eq!(stored.obtained_normal_rewards, [reward]);
        assert_eq!(harness.watcher_cur(DELIVER_WATCHER), 1);
        assert!(could_deliver);
        assert!(!met(&harness, CAN_DELIVER));
        assert!(!met(&harness, CAN_GET_REWARD));
        assert!(detail.is_today_has_delivered);
        assert_eq!((detail.deliver_count, detail.day_reward_id), (1, reward));
    }

    #[test]
    fn the_daily_refresh_sends_the_new_days_info_with_its_conds_updated() {
        let mut harness = opened(drop_special());
        give_herbs(&mut harness, 2);
        deliver(&mut harness);
        harness.sent();

        on_day(&mut harness, 2);

        let infos = harness.sent_of::<ActivityInfoNotify>();
        let salesman = infos
            .into_iter()
            .filter_map(|notify| notify.activity_info)
            .rfind(|info| info.activity_id == SALESMAN)
            .expect("the new day's info");
        assert!(salesman.meet_cond_list.contains(&CAN_DELIVER));
    }

    #[test]
    fn a_day_delivers_once_and_the_next_day_again() {
        let mut harness = opened(drop_special());
        give_herbs(&mut harness, 6);

        let first = deliver(&mut harness);
        let again = deliver(&mut harness);
        on_day(&mut harness, 2);
        let next_day = deliver(&mut harness);

        assert_eq!(first, 0);
        assert_eq!(again, Retcode::SALESMAN_ALREADY_DELIVERED.0);
        assert_eq!(next_day, 0);
        assert_eq!(stored(&harness, harness.player).deliver_day_indexes, [1, 2]);
        assert_eq!(harness.count(HERB), 2);
        assert_eq!(harness.watcher_cur(DELIVER_WATCHER), 2);
    }

    #[test]
    fn a_delivery_refuses_in_officials_order_and_pays_nothing() {
        let mut harness = opened(drop_special());
        let player = harness.player;
        let fresh = stored(&harness, player);
        let mut refused = |detail: SalesmanMpDetailBin, herbs: u32| {
            give_herbs(&mut harness, herbs);
            store(&mut harness, player, &detail);
            deliver(&mut harness)
        };

        let short = refused(fresh.clone(), 1);
        let day_zero = refused(
            SalesmanMpDetailBin {
                day_index: 0,
                ..fresh.clone()
            },
            1,
        );
        let as_many_as_days = refused(
            SalesmanMpDetailBin {
                day_index: 2,
                last_deliver_day_index: 1,
                deliver_day_indexes: vec![1, 1],
                ..fresh.clone()
            },
            0,
        );
        let no_reward = refused(
            SalesmanMpDetailBin {
                normal_rewards: Vec::new(),
                ..fresh.clone()
            },
            0,
        );
        let no_daily_row = refused(
            SalesmanMpDetailBin {
                day_index: 3,
                ..fresh.clone()
            },
            0,
        );
        let ungrantable = refused(
            SalesmanMpDetailBin {
                normal_rewards: vec![UNGRANTABLE.0],
                ..fresh.clone()
            },
            0,
        );

        assert_eq!(short, Retcode::ITEM_COUNT_NOT_ENOUGH.0);
        assert_eq!(day_zero, Retcode::ACTIVITY_CLOSE.0);
        assert_eq!(as_many_as_days, Retcode::FAIL.0);
        assert_eq!(no_reward, Retcode::FAIL.0);
        assert_eq!(no_daily_row, Retcode::NOT_FOUND_CONFIG.0);
        assert_eq!(ungrantable, Retcode::FAIL.0);
        assert_eq!(harness.count(HERB), 2);
        assert_eq!(harness.watcher_cur(DELIVER_WATCHER), 0);
    }

    #[test]
    fn a_schedule_without_an_opening_salesman_record_is_refused() {
        let mut other = Harness::open_in(BANNER, pack(Some(drop_special())));
        let mut closed = opened(drop_special());
        give_herbs(&mut closed, 2);
        closed.apply_next(Vec::new());

        let unheld = deliver(&mut other);
        let shut = deliver(&mut closed);
        let shut_special = take_special(&mut closed);

        assert_eq!(unheld, Retcode::NOT_FOUND_CONFIG.0);
        assert_eq!(shut, Retcode::ACTIVITY_CLOSE.0);
        assert_eq!(shut_special, Retcode::ACTIVITY_CLOSE.0);
        assert_eq!(closed.count(HERB), 2);
    }

    #[test]
    fn the_special_reward_needs_its_delivered_days_and_pays_its_drop_once() {
        let mut harness = opened(drop_special());
        give_herbs(&mut harness, 4);

        deliver(&mut harness);
        let one_day = take_special(&mut harness);
        on_day(&mut harness, 2);
        deliver(&mut harness);
        let gems_before = harness.count(GEM);
        let taken = take_special(&mut harness);
        let again = take_special(&mut harness);

        let stored = stored(&harness, harness.player);
        assert_eq!(one_day, Retcode::FAIL.0);
        assert_eq!((taken, again), (0, Retcode::FAIL.0));
        assert_eq!(harness.count(GEM), gems_before + SPECIAL_DROP_GEMS);
        assert!(stored.is_has_taken_special_reward);
        assert_eq!(stored.obtained_special_drops, [SPECIAL_DROP]);
        assert!(
            current_detail(&harness)
                .unwrap()
                .is_has_taken_special_reward
        );
    }

    #[test]
    fn a_full_store_refuses_the_special_drop_without_spending_its_count() {
        let mut harness = opened(drop_special());
        let player = harness.player;
        let mut detail = stored(&harness, player);
        detail.deliver_day_indexes = vec![1, 1];
        detail.day_index = 2;
        store(&mut harness, player, &detail);
        let stack = Cost(vec![ItemCount {
            item: GEM,
            count: 9999,
        }]);
        let reason = ActionReason::new(ActionReasonType::GM);
        item::grant(&mut harness.world, player, &stack.0, reason);

        let full = take_special(&mut harness);
        let token = item::check_cost(&harness.world, player, &stack, ActionReasonType::GM).unwrap();
        item::pay(&mut harness.world, token);
        let freed = take_special(&mut harness);
        let again = take_special(&mut harness);

        let stored = stored(&harness, player);
        assert_eq!(full, Retcode::ITEM_EXCEED_LIMIT.0);
        assert_eq!((freed, again), (0, Retcode::FAIL.0));
        assert_eq!(harness.count(GEM), SPECIAL_DROP_GEMS);
        assert_eq!(stored.obtained_special_drops, [SPECIAL_DROP]);
    }

    #[test]
    fn official_material_grants_the_id_as_a_reward_and_reward_adds_one_item_of_it() {
        let mut material = opened(special(SalesmanRewardType::Material, FIVE_GEMS.0));
        let mut item = opened(special(SalesmanRewardType::Reward, GEM.0));
        let enough = |harness: &mut Harness| {
            let mut detail = stored(harness, harness.player);
            detail.deliver_day_indexes = vec![1, 1];
            detail.day_index = 2;
            store(harness, harness.player, &detail);
        };
        enough(&mut material);
        enough(&mut item);

        let material_taken = take_special(&mut material);
        let item_taken = take_special(&mut item);

        assert_eq!((material_taken, item_taken), (0, 0));
        assert_eq!((material.count(GEM), item.count(GEM)), (5, 1));
        let material = stored(&material, material.player);
        let item = stored(&item, item.player);
        assert_eq!(material.obtained_special_rewards, [FIVE_GEMS.0]);
        assert_eq!(item.obtained_special_materials, [GEM.0]);
    }

    #[test]
    fn the_special_reward_refusals_follow_official() {
        let mut rowless = Harness::open_in(SALESMAN, pack(None));
        let mut harness = opened(drop_special());
        let mut probability = opened(SalesmanSpecialReward {
            obtain_method: SalesmanObtainMethod::DayProbability,
            ..drop_special()
        });
        let player = harness.player;
        let fresh = stored(&harness, player);
        let refused = |harness: &mut Harness, detail: SalesmanMpDetailBin| {
            let player = harness.player;
            store(harness, player, &detail);
            take_special(harness)
        };
        let enough = SalesmanMpDetailBin {
            day_index: 2,
            deliver_day_indexes: vec![1, 2],
            ..fresh.clone()
        };

        let no_row = take_special(&mut rowless);
        let day_zero = refused(
            &mut harness,
            SalesmanMpDetailBin {
                day_index: 0,
                ..enough.clone()
            },
        );
        let past_the_days = refused(
            &mut harness,
            SalesmanMpDetailBin {
                day_index: 1,
                ..enough.clone()
            },
        );
        let by_probability = refused(&mut probability, enough.clone());
        let taken = refused(
            &mut harness,
            SalesmanMpDetailBin {
                is_has_taken_special_reward: true,
                ..enough.clone()
            },
        );

        assert_eq!(no_row, 0);
        assert_eq!(day_zero, Retcode::ACTIVITY_CLOSE.0);
        assert_eq!(past_the_days, Retcode::FAIL.0);
        assert_eq!(by_probability, Retcode::FAIL.0);
        assert_eq!(taken, Retcode::FAIL.0);
        assert_eq!(
            rowless.count(GEM) + harness.count(GEM) + probability.count(GEM),
            0
        );
    }

    #[test]
    fn the_auth_reward_is_the_world_owners_else_the_players_own() {
        let mut harness = opened(drop_special());
        let owner = harness.player;
        let guest = harness.add_guest(GUEST);
        let unstarted = |reward: RewardId| SalesmanMpDetailBin {
            status: SalesmanStatusType::UNSTARTED.0,
            day_index: 1,
            normal_rewards: vec![reward.0],
            ..SalesmanMpDetailBin::default()
        };
        store(&mut harness, owner, &unstarted(FIVE_GEMS));
        store(&mut harness, guest, &unstarted(WATCHER_REWARD));

        let owners = auth_reward(&mut harness.world, guest, SCHEDULE);
        let guest_status = stored(&harness, guest).status;
        let own = auth_reward(&mut harness.world, owner, SCHEDULE);
        harness
            .world
            .get_mut::<Activities>(owner)
            .unwrap()
            .records
            .remove(&ActivityId(SALESMAN));
        let without_the_owners = auth_reward(&mut harness.world, guest, SCHEDULE);
        harness.world.despawn(owner);
        let owner_gone = auth_reward(&mut harness.world, guest, SCHEDULE);

        assert_eq!(owners, Ok(FIVE_GEMS.0));
        assert_eq!(guest_status, SalesmanStatusType::STARTED.0);
        assert_eq!(own, Ok(FIVE_GEMS.0));
        assert_eq!(without_the_owners, Ok(WATCHER_REWARD.0));
        assert_eq!(owner_gone, Err(Retcode::FAIL));
    }

    #[test]
    fn the_auth_request_answers_the_reward_and_starts_the_day() {
        let mut harness = opened(drop_special());
        let reward = day_reward(&harness);
        let req = GetAuthSalesmanInfoReq {
            schedule_id: SCHEDULE,
            ..GetAuthSalesmanInfoReq::default()
        };

        let rsp: GetAuthSalesmanInfoRsp = harness.request(req.into());

        assert_eq!(
            (rsp.retcode, rsp.schedule_id, rsp.day_reward_id),
            (0, SCHEDULE, reward)
        );
        let status = stored(&harness, harness.player).status;
        assert_eq!(status, SalesmanStatusType::STARTED.0);
        assert_eq!(
            current_detail(&harness).unwrap().status,
            SalesmanStatusType::STARTED
        );
    }

    #[test]
    fn a_guest_takes_the_special_reward_only_while_the_owner_holds_the_activity() {
        let mut harness = opened(drop_special());
        let owner = harness.player;
        let guest = harness.add_guest(GUEST);
        let mut enough = stored(&harness, guest);
        enough.day_index = 2;
        enough.deliver_day_indexes = vec![1, 2];
        store(&mut harness, guest, &enough);
        harness
            .world
            .get_mut::<Activities>(owner)
            .unwrap()
            .records
            .remove(&ActivityId(SALESMAN));

        let refused = take_special_reward(&mut harness.world, guest, SCHEDULE);

        assert_eq!(refused, Err(Retcode::FAIL));
        assert!(!stored(&harness, guest).is_has_taken_special_reward);
    }

    #[test]
    fn the_conds_follow_the_deliveries_and_the_finished_talks() {
        let mut harness = opened(drop_special());
        give_herbs(&mut harness, 2);
        let not_talked = met(&harness, NOT_TALKED);

        let event = TalkFinished {
            uid: UID,
            talk_id: TalkId(TALK),
        };
        on_talk_finished(&mut harness.world, &event);
        harness.settle();
        on_talk_finished(&mut harness.world, &event);
        harness.settle();

        assert!(not_talked);
        assert!(!met(&harness, NOT_TALKED));
        assert_eq!(stored(&harness, harness.player).finished_talks, [TALK]);
        let talked = ActivityCondItem {
            cond_type: TypeName::Known(NewActivityCondType::FinishTalk),
            params: vec![TALK.to_string().into()],
        };
        let empty = ActivityCondItem {
            cond_type: TypeName::Known(NewActivityCondType::FinishTalk),
            params: Vec::new(),
        };
        let activity = ActivityId(SALESMAN);
        assert_eq!(
            cond(&harness.world, harness.player, activity, &talked),
            Some(true)
        );
        assert_eq!(
            cond(&harness.world, harness.player, activity, &empty),
            Some(false)
        );
    }

    #[test]
    fn the_detail_shows_the_day_its_reward_and_the_special_reward_terms() {
        let mut harness = opened(drop_special());
        let reward = day_reward(&harness);

        let detail = current_detail(&harness).unwrap();
        let player = harness.player;
        store(
            &mut harness,
            player,
            &SalesmanMpDetailBin {
                day_index: 1,
                ..SalesmanMpDetailBin::default()
            },
        );
        let undrawn = current_detail(&harness);

        assert_eq!(detail.status, SalesmanStatusType::UNSTARTED);
        assert_eq!(
            (detail.day_index, detail.deliver_count, detail.day_reward_id),
            (1, 0, reward)
        );
        assert_eq!(
            (detail.special_reward_preview_id, detail.cond_day_count),
            (PREVIEW, 2)
        );
        assert!(!detail.is_today_has_delivered);
        assert!(!detail.is_has_taken_special_reward);
        assert!(undrawn.is_none());
    }
}
