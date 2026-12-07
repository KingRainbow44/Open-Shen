//! The cooking pot's compound queues.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic;
use open_shen_player_core::item::{self, ActionReason, Cost};
use open_shen_proto::game::{
    ActionReasonType, CompoundBoostTakeStatusType, CompoundDataNotify, CompoundQueueData,
    CompoundUnlockNotify, GetCompoundDataReq, GetCompoundDataRsp, PlayerCompoundMaterialBoostReq,
    PlayerCompoundMaterialBoostRsp, PlayerCompoundMaterialReq, PlayerCompoundMaterialRsp, Retcode,
    TakeCompoundOutputReq, TakeCompoundOutputRsp,
};
use open_shen_resources::{CompoundRow, CompoundType, ResourcePack};
use open_shen_types::{DropId, ItemCount, ItemId, ItemLimitType};
use tracing::{debug, warn};

use crate::cook::item_params;
use crate::{roll, watchers};

const QUEUE_MAX_COUNT: &str = "CONST_VALUE_COMPOUND_QUEUE_MAX_COUNT";
const BOOST_ITEM_ID: &str = "CONST_VALUE_COMPOUND_BOOST_ITEM_ID";
const BOOST_TIME_TOLERANCE: &str = "CONST_VALUE_COMPOUND_BOOST_TIME_TOLERANCE";

/// Output times in unix seconds per compound id, one item each, oldest first.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct CompoundQueues {
    pub unlocked: BTreeSet<u32>,
    pub queues: BTreeMap<u32, VecDeque<u32>>,
}

#[derive(Debug, PartialEq)]
pub struct Boosted {
    pub status: CompoundBoostTakeStatusType,
    pub taken: Vec<ItemCount>,
    pub queues: Vec<CompoundQueueData>,
}

/// What the claim all took, and one retcode per ready compound it could not take.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct CompoundTakeAll {
    pub taken: Vec<ItemCount>,
    pub failed: Vec<Retcode>,
}

pub(crate) fn now_secs(world: &World) -> u32 {
    u32::try_from(world.resource::<WallClock>().now().0 / 1000).unwrap_or(u32::MAX)
}

pub fn is_unlocked(world: &World, player: Entity, row: &CompoundRow) -> bool {
    row.is_default_unlocked
        || world
            .get::<CompoundQueues>(player)
            .is_some_and(|queues| queues.unlocked.contains(&row.id))
}

/// Items done when they reach the head in order: an item is ready only behind ready ones.
pub fn ready(queue: &VecDeque<u32>, now: u32) -> u32 {
    queue.iter().take_while(|&&time| now >= time).count() as u32
}

/// `output_time` is the next unready item's unix time.
pub fn queue_data(compound_id: u32, queue: &VecDeque<u32>, now: u32) -> CompoundQueueData {
    let output_count = ready(queue, now);
    CompoundQueueData {
        compound_id,
        output_count,
        wait_count: queue.len() as u32 - output_count,
        output_time: queue.get(output_count as usize).copied().unwrap_or(0),
        ..CompoundQueueData::default()
    }
}

/// Queues `req.count` compounds of one row.
pub fn enqueue(
    world: &mut World,
    player: Entity,
    req: &PlayerCompoundMaterialReq,
) -> Result<CompoundQueueData, Retcode> {
    if req.count == 0 {
        return Err(Retcode::FAIL);
    }

    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.craft().compounds.get(req.compound_id) else {
        return Err(Retcode::FAIL);
    };

    if !is_unlocked(world, player, row) {
        return Err(Retcode::RECIPE_LOCKED);
    }

    let cost = price_and_check_output(world, player, row, req.count)?;
    check_queue_room(world, player, row, req.count)?;

    item::pay(world, cost);
    let now = now_secs(world);
    let mut entity = world.entity_mut(player);
    let mut queues = entity.entry::<CompoundQueues>().or_default().into_mut();
    let queue = queues.queues.entry(row.id).or_default();
    let mut last = queue.back().copied().unwrap_or(now).max(now);
    for _ in 0..req.count {
        last = last.saturating_add(row.cost_time_secs);
        queue.push_back(last);
    }

    let shown = queue_data(row.id, queue, now);

    watchers::compounded(world, player);

    Ok(shown)
}

/// Prices the input, then checks the output (or the random cook's drop) can be granted.
fn price_and_check_output(
    world: &mut World,
    player: Entity,
    row: &CompoundRow,
    count: u32,
) -> Result<item::CostToken, Retcode> {
    let input = scaled(&row.input_vec, count).ok_or(Retcode::FAIL)?;
    let cost = item::check_cost(world, player, &Cost(input), ActionReasonType::COMPOUND)
        .map_err(|_| Retcode::ITEM_COUNT_NOT_ENOUGH)?;
    if row.compound_type == CompoundType::RandomCook {
        item::check_drop_loose(world, player, row.drop_id, reason())?;
    } else {
        let output = scaled(&row.output_vec, count).ok_or(Retcode::FAIL)?;
        if output.is_empty() {
            warn!("compound {} has no output", row.id);
            return Err(Retcode::FAIL);
        }

        item::check_grant(world, player, &output, reason())?;
    }

    Ok(cost)
}

/// Fails when every queue slot is busy or this row's queue cannot hold `count` more.
fn check_queue_room(
    world: &World,
    player: Entity,
    row: &CompoundRow,
    count: u32,
) -> Result<(), Retcode> {
    let max_busy = world
        .resource::<GameData>()
        .0
        .item()
        .const_values
        .u32(QUEUE_MAX_COUNT)
        .unwrap_or(u32::MAX);
    let queues = world
        .get::<CompoundQueues>(player)
        .cloned()
        .unwrap_or_default();
    let busy = queues
        .queues
        .values()
        .filter(|queue| !queue.is_empty())
        .count();
    if busy as u64 >= u64::from(max_busy) {
        return Err(Retcode::COMPOUND_BUSY_QUEUE);
    }

    let held = queues.queues.get(&row.id).map_or(0, VecDeque::len);
    if held as u64 + u64::from(count) > u64::from(row.queue_size) {
        return Err(Retcode::COMPOUND_QUEUE_FULL);
    }

    Ok(())
}

/// Takes what finished in every compound of the group, or in `compound_id` when the group is 0.
pub fn take(
    world: &mut World,
    player: Entity,
    group_id: u32,
    compound_id: u32,
) -> Result<Vec<ItemCount>, Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let compounds = &data.craft().compounds;
    let (ids, random) = compounds_to_take(&data, group_id, compound_id)?;

    // Collect what each queue has finished.
    let now = now_secs(world);
    let queues = world
        .get::<CompoundQueues>(player)
        .cloned()
        .unwrap_or_default();
    let mut finished = BTreeMap::new();
    let mut output = BTreeMap::new();
    let mut drop_roll = None;
    for &id in &ids {
        let count = queues.queues.get(&id).map_or(0, |queue| ready(queue, now));
        if count == 0 {
            continue;
        }

        finished.insert(id, count);
        let row = compounds.get(id).ok_or(Retcode::FAIL)?;
        if random {
            drop_roll = Some((row.drop_id, count));
            continue;
        }

        for line in &row.output_vec {
            let total = line.count.checked_mul(count).ok_or(Retcode::FAIL)?;
            roll::add(&mut output, line.item, total);
        }
    }

    if finished.is_empty() {
        return Err(Retcode::COMPOUND_NOT_FINISH);
    }

    let granted = roll_output(world, player, drop_roll, &output)?;
    drain_finished(world, player, finished)?;
    item::grant(world, player, &granted, reason());

    Ok(granted)
}

/// The compound ids to take, and whether they are a random cook.
fn compounds_to_take(
    data: &ResourcePack,
    group_id: u32,
    compound_id: u32,
) -> Result<(BTreeSet<u32>, bool), Retcode> {
    let compounds = &data.craft().compounds;
    let ids: BTreeSet<u32> = if group_id != 0 {
        let ids: BTreeSet<u32> = group_ids(data, group_id).collect();
        if ids.is_empty() {
            return Err(Retcode::NOT_FOUND_CONFIG);
        }

        ids
    } else {
        BTreeSet::from([compound_id])
    };

    let random = match ids.iter().next() {
        Some(&only) if ids.len() == 1 => {
            let row = compounds.get(only).ok_or(Retcode::FAIL)?;
            row.compound_type == CompoundType::RandomCook
        }
        _ => false,
    };

    Ok((ids, random))
}

/// A random cook rolls its drop, any other compound sums its output lines.
fn roll_output(
    world: &mut World,
    player: Entity,
    drop_roll: Option<(DropId, u32)>,
    output: &BTreeMap<ItemId, u32>,
) -> Result<Vec<ItemCount>, Retcode> {
    let granted = match drop_roll {
        Some((drop_id, count)) => {
            item::check_drop_loose(world, player, drop_id, reason())?;
            let level = basic::level(world, player);
            let limit = reason().item_limit;

            item::roll_drop(world, player, drop_id, count, level, limit).map_err(|error| {
                warn!("compound drop not rolled: {error}");
                Retcode::FAIL
            })?
        }
        None => roll::lines(output),
    };

    if drop_roll.is_none() {
        item::check_grant(world, player, &granted, reason())?;
    }

    Ok(granted)
}

/// Removes the finished items from the front of each queue.
fn drain_finished(
    world: &mut World,
    player: Entity,
    finished: BTreeMap<u32, u32>,
) -> Result<(), Retcode> {
    let mut queues = world
        .get_mut::<CompoundQueues>(player)
        .ok_or(Retcode::FAIL)?;
    for (id, count) in finished {
        if let Some(queue) = queues.queues.get_mut(&id) {
            queue.drain(..count as usize);
        }
    }

    Ok(())
}

/// The 7.2 claim all (not in 3.4), taking each ready compound in id order and leaving the rest.
pub fn take_all(world: &mut World, player: Entity) -> Result<CompoundTakeAll, Retcode> {
    let now = now_secs(world);
    let ready_ids: Vec<u32> = world
        .get::<CompoundQueues>(player)
        .map(|queues| {
            let finished = queues
                .queues
                .iter()
                .filter(|(_, queue)| ready(queue, now) > 0);
            finished.map(|(&id, _)| id).collect()
        })
        .unwrap_or_default();
    if ready_ids.is_empty() {
        return Err(Retcode::COMPOUND_NOT_FINISH);
    }

    let mut taken = BTreeMap::new();
    let mut failed = Vec::new();
    for id in ready_ids {
        match take(world, player, 0, id) {
            Ok(lines) => {
                for line in lines {
                    roll::add(&mut taken, line.item, line.count);
                }
            }
            Err(retcode) => failed.push(retcode),
        }
    }

    Ok(CompoundTakeAll { taken: roll::lines(&taken), failed })
}

pub fn boost(
    world: &mut World,
    player: Entity,
    req: &PlayerCompoundMaterialBoostReq,
) -> Result<Boosted, Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let constants = &data.item().const_values;
    let key = ItemId(constants.u32(BOOST_ITEM_ID).unwrap_or(0));
    if item::count(world, player, key) == 0 {
        return Err(Retcode::COMPOUND_BOOST_ITEM_NOT_EXIST);
    }

    let boost_secs = data
        .craft()
        .compound_boosts
        .get(ItemId(req.consume_material_id))
        .map_or(0, |row| row.boost_time_secs);
    if boost_secs == 0 || req.consume_material_count == 0 {
        return Err(Retcode::FAIL);
    }

    let ids: Vec<u32> = group_ids(&data, req.target_compound_group_id).collect();
    if ids.is_empty() {
        return Err(Retcode::COMPOUND_BOOST_TARGET_NOT_EXIST);
    }

    // Step 1: Find the queues still waiting and their time.
    let now = now_secs(world);
    let queues = world
        .get::<CompoundQueues>(player)
        .cloned()
        .unwrap_or_default();
    let (waiting, need) = waiting_queues(&queues, &ids, now);

    // Step 2: Work out the material the boost uses.
    let can_boost = req.consume_material_count.saturating_mul(boost_secs);
    let tolerance = constants.u32(BOOST_TIME_TOLERANCE).unwrap_or(0);
    let mut fixed_now = now;
    let slack = (waiting.len() as u32).saturating_mul(tolerance);
    if req.is_boost_all && can_boost < need && can_boost.saturating_add(slack) >= need {
        fixed_now = now.saturating_add(tolerance);
    }

    let consumed = req.consume_material_count.min(need.div_ceil(boost_secs));
    if consumed == 0 {
        return Err(Retcode::FAIL);
    }

    // Step 3: Pay and shorten the queues.
    pay_boost_material(world, player, ItemId(req.consume_material_id), consumed)?;

    if let Some(mut queues) = world.get_mut::<CompoundQueues>(player) {
        let total = consumed.saturating_mul(boost_secs);
        shorten(&mut queues, &waiting, total, now, fixed_now);
    }

    // Step 4: Show the queues and take what finished.
    let shown = shown_queues(world, player, &ids, now);
    let (status, taken) = match take(world, player, req.target_compound_group_id, 0) {
        Ok(taken) => (CompoundBoostTakeStatusType::BOOST_AND_TAKE, taken),
        Err(Retcode::ITEM_EXCEED_LIMIT) => (CompoundBoostTakeStatusType::BAG_FULL, Vec::new()),
        Err(_) => (CompoundBoostTakeStatusType::BOOST_ONLY, Vec::new()),
    };

    Ok(Boosted { status, taken, queues: shown })
}

/// Takes the boost material from the bag.
fn pay_boost_material(
    world: &mut World,
    player: Entity,
    material: ItemId,
    count: u32,
) -> Result<(), Retcode> {
    let material = Cost(vec![ItemCount { item: material, count }]);
    let cost = item::check_cost(world, player, &material, ActionReasonType::COMPOUND_BOOST)
        .map_err(|_| Retcode::ITEM_COUNT_NOT_ENOUGH)?;
    item::pay(world, cost);

    Ok(())
}

/// The non-empty queues of `ids`, as the client lists them.
fn shown_queues(world: &World, player: Entity, ids: &[u32], now: u32) -> Vec<CompoundQueueData> {
    let queues = world
        .get::<CompoundQueues>(player)
        .cloned()
        .unwrap_or_default();

    ids.iter()
        .filter_map(|id| Some((id, queues.queues.get(id)?)))
        .filter(|(_, queue)| !queue.is_empty())
        .map(|(&id, queue)| queue_data(id, queue, now))
        .collect()
}

fn waiting_queues(queues: &CompoundQueues, ids: &[u32], now: u32) -> (Vec<u32>, u32) {
    let mut waiting = Vec::new();
    let mut need: u32 = 0;
    for &id in ids {
        let Some(&back) = queues.queues.get(&id).and_then(VecDeque::back) else {
            debug!("compound {id} has nothing queued to boost");
            continue;
        };

        if now < back {
            need = need.saturating_add(back - now);
            waiting.push(id);
        }
    }

    (waiting, need)
}

/// Each queue's leftover time carries into the next queue in group order.
fn shorten(queues: &mut CompoundQueues, waiting: &[u32], total: u32, now: u32, fixed_now: u32) {
    let mut past = total;
    let mut point = fixed_now.saturating_add(past);
    for id in waiting {
        let Some(queue) = queues.queues.get_mut(id) else {
            continue;
        };

        let Some(&back) = queue.back() else {
            continue;
        };

        let next_past = point.saturating_sub(back);
        for time in queue.iter_mut().filter(|time| now < **time) {
            if point < *time {
                *time -= past;
            } else {
                *time = now;
            }
        }

        if next_past == 0 {
            break;
        }

        past = next_past;
        point = fixed_now.saturating_add(next_past);
    }
}

fn group_ids(data: &ResourcePack, group_id: u32) -> impl Iterator<Item = u32> + '_ {
    data.craft()
        .compounds
        .iter()
        .filter(move |row| row.group_id == group_id)
        .map(|row| row.id)
}

fn scaled(lines: &[ItemCount], count: u32) -> Option<Vec<ItemCount>> {
    lines
        .iter()
        .map(|line| {
            Some(ItemCount {
                item: line.item,
                count: line.count.checked_mul(count)?,
            })
        })
        .collect()
}

fn reason() -> ActionReason {
    ActionReason::limited(ActionReasonType::COMPOUND, ItemLimitType::COMPOUND_DROP)
}

/// Unlocked ids, default ones too, and every non-empty queue.
fn compound_data(world: &World, player: Entity) -> (Vec<u32>, Vec<CompoundQueueData>) {
    let data = world.resource::<GameData>().0.clone();
    let queues = world
        .get::<CompoundQueues>(player)
        .cloned()
        .unwrap_or_default();
    let mut unlocked: Vec<u32> = queues.unlocked.iter().copied().collect();
    let defaults = data
        .craft()
        .compounds
        .iter()
        .filter(|row| row.is_default_unlocked && !queues.unlocked.contains(&row.id));
    unlocked.extend(defaults.map(|row| row.id));
    let now = now_secs(world);
    let queued = queues
        .queues
        .iter()
        .filter(|(_, queue)| !queue.is_empty())
        .map(|(&id, queue)| queue_data(id, queue, now))
        .collect();

    (unlocked, queued)
}

/// Unlocks a caught fish's `compoundId`, a default compound stays out.
pub fn unlock_compound(world: &mut World, player: Entity, compound_id: u32) {
    let held = world
        .get::<CompoundQueues>(player)
        .is_some_and(|queues| queues.unlocked.contains(&compound_id));
    if held {
        return;
    }

    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.craft().compounds.get(compound_id) else {
        return warn!("unlock of unknown compound {compound_id} skipped");
    };

    if row.is_default_unlocked {
        return debug!("compound {compound_id} is unlocked by default");
    }

    let mut entity = world.entity_mut(player);
    let mut queues = entity.entry::<CompoundQueues>().or_default().into_mut();
    queues.unlocked.insert(compound_id);

    let Some(&PlayerUid(uid)) = world.get::<PlayerUid>(player) else {
        return;
    };

    let notify = CompoundUnlockNotify { compound_id, ..CompoundUnlockNotify::default() };
    send(world, Recipient::Player(uid), notify);
}

/// Every queued item keeps the time it had left and the pot is told again.
pub(crate) fn on_clock_rewound(world: &mut World, rewound: &WallClockRewound) {
    let back = rewound.back_secs();
    let mut pots = world.query::<(Entity, &mut CompoundQueues)>();
    let mut moved = Vec::new();
    for (player, mut pot) in pots.iter_mut(world) {
        if pot.queues.values().all(VecDeque::is_empty) {
            continue;
        }

        for time in pot.queues.values_mut().flatten() {
            *time = time.saturating_sub(back);
        }

        moved.push(player);
    }

    for player in moved {
        notify_all(world, player);
    }
}

pub(crate) fn notify_all(world: &mut World, player: Entity) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };
    let (unlock_compound_list, compound_que_data_list) = compound_data(world, player);
    let notify = CompoundDataNotify {
        unlock_compound_list,
        compound_que_data_list,
        ..CompoundDataNotify::default()
    };
    send(world, Recipient::Player(uid), notify);
}

pub(crate) fn on_get_compound_data(
    world: &mut World,
    ctx: &HandlerCtx,
    _: GetCompoundDataReq,
) -> GetCompoundDataRsp {
    let (unlock_compound_list, compound_que_data_list) = compound_data(world, ctx.player);
    GetCompoundDataRsp {
        unlock_compound_list,
        compound_que_data_list,
        ..GetCompoundDataRsp::default()
    }
}

pub(crate) fn on_compound_material(
    world: &mut World,
    ctx: &HandlerCtx,
    req: PlayerCompoundMaterialReq,
) -> PlayerCompoundMaterialRsp {
    match enqueue(world, ctx.player, &req) {
        Ok(queue) => PlayerCompoundMaterialRsp {
            compound_que_data: Some(queue),
            ..PlayerCompoundMaterialRsp::default()
        },
        Err(retcode) => PlayerCompoundMaterialRsp {
            retcode: retcode.0,
            ..PlayerCompoundMaterialRsp::default()
        },
    }
}

pub(crate) fn on_take_compound_output(
    world: &mut World,
    ctx: &HandlerCtx,
    req: TakeCompoundOutputReq,
) -> TakeCompoundOutputRsp {
    let taken = if req.is_claim_all {
        take_all(world, ctx.player)
    } else {
        take(world, ctx.player, req.compound_group_id, req.compound_id)
            .map(|taken| CompoundTakeAll { taken, failed: Vec::new() })
    };
    match taken {
        Ok(all) => TakeCompoundOutputRsp {
            item_list: item_params(&all.taken),
            retcode_list: all.failed.iter().map(|retcode| retcode.0).collect(),
            ..TakeCompoundOutputRsp::default()
        },
        Err(retcode) => TakeCompoundOutputRsp {
            retcode: retcode.0,
            ..TakeCompoundOutputRsp::default()
        },
    }
}

pub(crate) fn on_compound_boost(
    world: &mut World,
    ctx: &HandlerCtx,
    req: PlayerCompoundMaterialBoostReq,
) -> PlayerCompoundMaterialBoostRsp {
    match boost(world, ctx.player, &req) {
        Ok(boosted) => PlayerCompoundMaterialBoostRsp {
            take_status: boosted.status,
            take_item_list: item_params(&boosted.taken),
            compound_que_data_list: boosted.queues,
            ..PlayerCompoundMaterialBoostRsp::default()
        },
        Err(retcode) => PlayerCompoundMaterialBoostRsp {
            retcode: retcode.0,
            ..PlayerCompoundMaterialBoostRsp::default()
        },
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use open_shen_player_core::item::{BagLimits, Limit};
    use open_shen_resources::WatcherTriggerType;
    use open_shen_types::UnixMillis;

    use super::*;
    use crate::testing::*;

    fn material(compound_id: u32, count: u32) -> PlayerCompoundMaterialReq {
        PlayerCompoundMaterialReq {
            compound_id,
            count,
            ..PlayerCompoundMaterialReq::default()
        }
    }

    fn boost_req(count: u32, is_boost_all: bool) -> PlayerCompoundMaterialBoostReq {
        PlayerCompoundMaterialBoostReq {
            target_compound_group_id: COMPOUND_GROUP,
            consume_material_id: BOOST_MATERIAL.0,
            consume_material_count: count,
            is_boost_all,
            ..PlayerCompoundMaterialBoostReq::default()
        }
    }

    fn now(harness: &Harness) -> u32 {
        now_secs(&harness.world)
    }

    #[test]
    fn queued_items_finish_one_after_another() {
        let mut harness = Harness::new();
        harness.give(RICE, 10);
        let start = now(&harness);

        let queue = enqueue(&mut harness.world, harness.player, &material(COMPOUND, 2)).unwrap();

        let queues = harness.world.get::<CompoundQueues>(harness.player).unwrap();
        let expected = [start + COMPOUND_SECS, start + 2 * COMPOUND_SECS];
        assert_eq!(queues.queues[&COMPOUND], expected);
        assert_eq!(queue.wait_count, 2);
        assert_eq!(queue.output_time, start + COMPOUND_SECS);
        assert_eq!(harness.count(RICE), 8);
    }

    #[test]
    fn a_clock_set_back_keeps_each_queue_its_time_left_and_resends_it() {
        let mut harness = Harness::new();
        harness.give(RICE, 10);
        let start = now(&harness);
        enqueue(&mut harness.world, harness.player, &material(COMPOUND, 2)).unwrap();
        harness.sent();

        let at = harness.world.resource::<WallClock>().now();
        rewind_wall_clock(
            &mut harness.world,
            at.saturating_sub(Duration::from_secs(3600)),
        );
        harness.settle();

        let moved = start - 3600;
        let queues = harness.world.get::<CompoundQueues>(harness.player).unwrap();
        let expected = [moved + COMPOUND_SECS, moved + 2 * COMPOUND_SECS];
        assert_eq!(queues.queues[&COMPOUND], expected);
        let [resent] = harness.sent_of::<CompoundDataNotify>().try_into().unwrap();
        let [queue] = resent.compound_que_data_list.try_into().unwrap();
        assert_eq!(queue.output_time, moved + COMPOUND_SECS);
    }

    #[test]
    fn enqueueing_past_the_queue_size_is_refused() {
        let mut harness = Harness::new();
        harness.give(RICE, 10);
        enqueue(&mut harness.world, harness.player, &material(COMPOUND, 2)).unwrap();

        let result = enqueue(&mut harness.world, harness.player, &material(COMPOUND, 2));

        assert_eq!(result, Err(Retcode::COMPOUND_QUEUE_FULL));
        assert_eq!(harness.count(RICE), 8);
    }

    #[test]
    fn a_locked_compound_is_refused() {
        let mut harness = Harness::new();
        harness.give(RICE, 10);

        let result = enqueue(
            &mut harness.world,
            harness.player,
            &material(LOCKED_COMPOUND, 1),
        );

        assert_eq!(result, Err(Retcode::RECIPE_LOCKED));
    }

    #[test]
    fn a_locked_compound_unlocks_once_and_notifies() {
        let mut harness = Harness::new();
        let player = harness.player;

        unlock_compound(&mut harness.world, player, LOCKED_COMPOUND);
        unlock_compound(&mut harness.world, player, LOCKED_COMPOUND);

        let queues = harness.world.get::<CompoundQueues>(player).unwrap();
        assert!(queues.unlocked.contains(&LOCKED_COMPOUND));
        let notify = CompoundUnlockNotify {
            compound_id: LOCKED_COMPOUND,
            ..CompoundUnlockNotify::default()
        };

        assert_eq!(harness.sent_of::<CompoundUnlockNotify>(), [notify]);
    }

    #[test]
    fn a_default_or_unknown_compound_is_not_stored() {
        let mut harness = Harness::new();
        let player = harness.player;

        unlock_compound(&mut harness.world, player, COMPOUND);
        unlock_compound(&mut harness.world, player, 999_999);

        let queues = harness.world.get::<CompoundQueues>(player);
        assert!(queues.is_none_or(|queues| queues.unlocked.is_empty()));
        assert!(harness.sent_of::<CompoundUnlockNotify>().is_empty());
    }

    fn unlock(harness: &mut Harness, compound_id: u32) {
        let mut entity = harness.world.entity_mut(harness.player);
        let mut queues = entity.entry::<CompoundQueues>().or_default().into_mut();
        queues.unlocked.insert(compound_id);
    }

    #[test]
    fn a_random_compound_is_refused_while_its_dish_is_at_the_stack_limit() {
        let mut harness = Harness::new();
        unlock(&mut harness, RANDOM_COMPOUND);
        harness.give(RICE, 10);
        harness.give(DROPPED_DISH, 9999);

        let result = enqueue(
            &mut harness.world,
            harness.player,
            &material(RANDOM_COMPOUND, 1),
        );

        assert_eq!(result, Err(Retcode::ITEM_EXCEED_LIMIT));
        assert_eq!(harness.count(RICE), 10);
    }

    #[test]
    fn taking_a_random_compound_into_a_full_bag_keeps_the_queue() {
        let mut harness = Harness::new();
        unlock(&mut harness, RANDOM_COMPOUND);
        harness.give(RICE, 10);
        enqueue(
            &mut harness.world,
            harness.player,
            &material(RANDOM_COMPOUND, 1),
        )
        .unwrap();
        harness.give(DROPPED_DISH, 9999);
        harness.advance_secs(u64::from(COMPOUND_SECS));

        let result = take(&mut harness.world, harness.player, 0, RANDOM_COMPOUND);

        assert_eq!(result, Err(Retcode::ITEM_EXCEED_LIMIT));
        let queues = harness.world.get::<CompoundQueues>(harness.player).unwrap();
        assert_eq!(queues.queues[&RANDOM_COMPOUND].len(), 1);
    }

    #[test]
    fn taking_with_nothing_ready_fails_with_not_finish() {
        let mut harness = Harness::new();
        harness.give(RICE, 10);
        enqueue(&mut harness.world, harness.player, &material(COMPOUND, 1)).unwrap();

        let result = take(&mut harness.world, harness.player, 0, COMPOUND);

        assert_eq!(result, Err(Retcode::COMPOUND_NOT_FINISH));
    }

    #[test]
    fn taking_by_group_collects_every_ready_compound() {
        let mut harness = Harness::new();
        harness.give(RICE, 10);
        enqueue(&mut harness.world, harness.player, &material(COMPOUND, 2)).unwrap();
        enqueue(
            &mut harness.world,
            harness.player,
            &material(OTHER_COMPOUND, 1),
        )
        .unwrap();
        harness.advance_secs(u64::from(COMPOUND_SECS));

        let taken = take(&mut harness.world, harness.player, COMPOUND_GROUP, 0).unwrap();

        assert_eq!(taken, [line(PROCESSED, 2)]);
        assert_eq!(harness.count(PROCESSED), 2);
        let queues = harness.world.get::<CompoundQueues>(harness.player).unwrap();
        assert_eq!(queues.queues[&COMPOUND].len(), 1);
        assert!(queues.queues[&OTHER_COMPOUND].is_empty());
    }

    #[test]
    fn claiming_all_takes_every_finished_output_and_leaves_unfinished_items() {
        let mut harness = Harness::new();
        unlock(&mut harness, LOCKED_COMPOUND);
        harness.give(RICE, 10);
        enqueue(&mut harness.world, harness.player, &material(COMPOUND, 2)).unwrap();
        enqueue(
            &mut harness.world,
            harness.player,
            &material(LOCKED_COMPOUND, 1),
        )
        .unwrap();
        harness.advance_secs(u64::from(COMPOUND_SECS));

        let all = take_all(&mut harness.world, harness.player).unwrap();

        assert_eq!(all.taken, [line(PROCESSED, 2)]);
        assert!(all.failed.is_empty());
        assert_eq!(harness.count(PROCESSED), 2);
        let queues = harness.world.get::<CompoundQueues>(harness.player).unwrap();
        assert_eq!(queues.queues[&COMPOUND].len(), 1);
        assert!(queues.queues[&LOCKED_COMPOUND].is_empty());
    }

    #[test]
    fn claiming_all_with_nothing_finished_fails_with_not_finish() {
        let mut harness = Harness::new();
        harness.give(RICE, 10);
        enqueue(&mut harness.world, harness.player, &material(COMPOUND, 1)).unwrap();

        let result = take_all(&mut harness.world, harness.player);

        assert_eq!(result, Err(Retcode::COMPOUND_NOT_FINISH));
        let queues = harness.world.get::<CompoundQueues>(harness.player).unwrap();
        assert_eq!(queues.queues[&COMPOUND].len(), 1);
    }

    #[test]
    fn claiming_all_rolls_a_ready_random_compound_beside_the_others() {
        let mut harness = Harness::new();
        unlock(&mut harness, RANDOM_COMPOUND);
        harness.give(RICE, 10);
        enqueue(&mut harness.world, harness.player, &material(COMPOUND, 1)).unwrap();
        enqueue(
            &mut harness.world,
            harness.player,
            &material(RANDOM_COMPOUND, 1),
        )
        .unwrap();
        harness.advance_secs(u64::from(COMPOUND_SECS));

        take_all(&mut harness.world, harness.player).unwrap();

        assert_eq!(harness.count(PROCESSED), 1);
        assert_eq!(harness.count(DROPPED_DISH), 1);
        let queues = harness.world.get::<CompoundQueues>(harness.player).unwrap();
        assert!(queues.queues.values().all(VecDeque::is_empty));
    }

    #[test]
    fn claiming_all_takes_the_rest_when_one_compound_is_refused() {
        let mut harness = Harness::new();
        unlock(&mut harness, RANDOM_COMPOUND);
        harness.give(RICE, 10);
        enqueue(&mut harness.world, harness.player, &material(COMPOUND, 1)).unwrap();
        enqueue(
            &mut harness.world,
            harness.player,
            &material(RANDOM_COMPOUND, 1),
        )
        .unwrap();
        harness.give(DROPPED_DISH, 9999);
        harness.advance_secs(u64::from(COMPOUND_SECS));

        let all = take_all(&mut harness.world, harness.player).unwrap();

        assert_eq!(all.taken, [line(PROCESSED, 1)]);
        assert_eq!(all.failed, [Retcode::ITEM_EXCEED_LIMIT]);
        let queues = harness.world.get::<CompoundQueues>(harness.player).unwrap();
        assert!(queues.queues[&COMPOUND].is_empty());
        assert_eq!(queues.queues[&RANDOM_COMPOUND].len(), 1);
    }

    #[test]
    fn a_lone_random_take_skips_the_strict_check_past_the_soft_kind_limit() {
        let mut harness = Harness::new();
        unlock(&mut harness, RANDOM_COMPOUND);
        harness.give(RICE, 10);
        enqueue(
            &mut harness.world,
            harness.player,
            &material(RANDOM_COMPOUND, 1),
        )
        .unwrap();
        harness.give(DROPPED_DISH, 1);
        let limits = BagLimits {
            material_kinds: Limit { soft: 1, hard: 10 },
            ..BagLimits::default()
        };

        harness.world.insert_resource(limits);
        harness.advance_secs(u64::from(COMPOUND_SECS));

        let taken = take(&mut harness.world, harness.player, 0, RANDOM_COMPOUND);

        assert_eq!(taken, Ok(vec![line(DROPPED_DISH, 1)]));
        assert_eq!(harness.count(DROPPED_DISH), 2);
    }

    #[test]
    fn an_unknown_group_is_not_found_config() {
        let mut harness = Harness::new();

        let result = take(&mut harness.world, harness.player, 42, 0);

        assert_eq!(result, Err(Retcode::NOT_FOUND_CONFIG));
    }

    #[test]
    fn boosting_never_moves_an_item_before_now() {
        let mut harness = Harness::new();
        harness.give(RICE, 10);
        harness.give(BOOST_KEY, 1);
        harness.give(BOOST_MATERIAL, 99);
        enqueue(&mut harness.world, harness.player, &material(COMPOUND, 2)).unwrap();
        let start = now(&harness);

        let boosted = boost(&mut harness.world, harness.player, &boost_req(99, false)).unwrap();

        assert_eq!(boosted.status, CompoundBoostTakeStatusType::BOOST_AND_TAKE);
        assert_eq!(boosted.taken, [line(PROCESSED, 2)]);
        let need = (2 * COMPOUND_SECS).div_ceil(BOOST_SECS);
        assert_eq!(harness.count(BOOST_MATERIAL), 99 - need);
        assert_eq!(now(&harness), start);
    }

    #[test]
    fn a_partial_boost_shortens_the_waiting_items_and_takes_nothing() {
        let mut harness = Harness::new();
        harness.give(RICE, 10);
        harness.give(BOOST_KEY, 1);
        harness.give(BOOST_MATERIAL, 1);
        let start = now(&harness);
        enqueue(&mut harness.world, harness.player, &material(COMPOUND, 1)).unwrap();

        let boosted = boost(&mut harness.world, harness.player, &boost_req(1, false)).unwrap();

        assert_eq!(boosted.status, CompoundBoostTakeStatusType::BOOST_ONLY);
        let expected = start + COMPOUND_SECS - BOOST_SECS;
        assert_eq!(boosted.queues[0].output_time, expected);
    }

    #[test]
    fn boosting_without_the_boost_item_is_refused() {
        let mut harness = Harness::new();
        harness.give(BOOST_MATERIAL, 1);

        let result = boost(&mut harness.world, harness.player, &boost_req(1, false));

        assert_eq!(result, Err(Retcode::COMPOUND_BOOST_ITEM_NOT_EXIST));
    }

    #[test]
    fn queue_data_reports_zero_output_time_when_everything_is_ready() {
        let queue = VecDeque::from([100, 200]);

        let all_ready = queue_data(COMPOUND, &queue, 200);
        let one_ready = queue_data(COMPOUND, &queue, 150);

        assert_eq!(
            (
                all_ready.output_count,
                all_ready.wait_count,
                all_ready.output_time
            ),
            (2, 0, 0)
        );
        assert_eq!(
            (
                one_ready.output_count,
                one_ready.wait_count,
                one_ready.output_time
            ),
            (1, 1, 200)
        );
    }

    #[test]
    fn the_login_notify_lists_default_compounds_and_live_queues() {
        let mut harness = Harness::new();
        harness.give(RICE, 10);
        enqueue(&mut harness.world, harness.player, &material(COMPOUND, 1)).unwrap();
        harness.set_now(UnixMillis(NOW.0));

        notify_all(&mut harness.world, harness.player);

        let [notify] = harness.sent_of::<CompoundDataNotify>().try_into().unwrap();
        assert_eq!(notify.unlock_compound_list, [COMPOUND, OTHER_COMPOUND]);
        assert_eq!(notify.compound_que_data_list.len(), 1);
    }

    #[test]
    fn each_processing_request_counts_one_do_compound() {
        let mut harness = Harness::new();
        harness.give(RICE, 10);
        let watcher = harness.watch(1, WatcherTriggerType::DoCompound, ["", ""]);

        enqueue(&mut harness.world, harness.player, &material(COMPOUND, 2)).unwrap();

        assert_eq!(harness.watched(watcher), 1);
    }
}
