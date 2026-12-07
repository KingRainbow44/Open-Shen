//! Forging queues and forge points.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_player_core::avatar;
use open_shen_player_core::basic::daily::DailyReset;
use open_shen_player_core::basic::open_state::OpenStateId;
use open_shen_player_core::basic::props::PlayerProp;
use open_shen_player_core::basic::{self, prop, set_prop};
use open_shen_player_core::item::{self, ActionReason, Cost, CostToken};
use open_shen_proto::game::{
    ActionReasonType, ForgeDataNotify, ForgeGetQueueDataReq, ForgeGetQueueDataRsp, ForgeQueueData,
    ForgeQueueDataNotify, ForgeQueueManipulateReq, ForgeQueueManipulateRsp,
    ForgeQueueManipulateType, ForgeStartReq, ForgeStartRsp, ItemHint, Retcode,
    TakeAllForgeOutputReq, TakeAllForgeOutputRsp,
};
use open_shen_resources::{ForgeRow, ForgeUpdateRow, ResourcePack, Table};
use open_shen_types::{AvatarId, ItemCount, ItemId, ItemLimitType, UnixMillis};
use tracing::warn;

use crate::compound::now_secs;
use crate::life::LifeEffect;
use crate::roll;
use crate::watchers::{self, ForgeReport};

pub const OPEN_STATE: OpenStateId = OpenStateId(37);
const DAY_LIMIT: &str = "CONST_VALUE_FORGE_POINT_DAY_LIMIT";
const MORA: ItemId = ItemId(202);

#[derive(Component, Clone, Debug, Default)]
pub struct ForgeQueues {
    pub unlocked: BTreeSet<u32>,
    pub queues: BTreeMap<u32, ForgeQueue>,
    /// 0 until the first forge point refill.
    pub last_point_refresh: UnixMillis,
    /// Runtime only, rebuilt on spawn.
    pub timer: Option<TimerId>,
}

/// Times in unix seconds, where `finished` only moves on a sync.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForgeQueue {
    pub forge_id: u32,
    pub avatar_id: AvatarId,
    pub count: u32,
    pub finished: u32,
    pub taken: u32,
    pub start_secs: u32,
    pub single_secs: u32,
}

impl ForgeQueue {
    pub fn takable(&self) -> u32 {
        self.finished.saturating_sub(self.taken)
    }

    pub fn unfinished(&self) -> u32 {
        self.count.saturating_sub(self.finished)
    }

    pub fn next_finish(&self) -> u32 {
        let next = self
            .finished
            .saturating_add(1)
            .saturating_mul(self.single_secs);
        self.start_secs.saturating_add(next)
    }

    pub fn total_finish(&self) -> u32 {
        let total = self.count.saturating_mul(self.single_secs);
        self.start_secs.saturating_add(total)
    }

    /// A next item over one item time away was stamped before the admin clock went back.
    fn restart_if_ahead(&mut self, now: u32) -> bool {
        let latest = now.saturating_add(self.single_secs);
        if self.single_secs == 0 || self.unfinished() == 0 || self.next_finish() <= latest {
            return false;
        }

        let done = self.finished.saturating_mul(self.single_secs);
        self.start_secs = now.saturating_sub(done);

        true
    }

    /// Items done by `now`.
    ///
    /// A zero item time never finishes.
    pub fn finished_at(&self, now: u32) -> u32 {
        if self.single_secs == 0 {
            return self.finished;
        }
        let elapsed = now.saturating_sub(self.start_secs);

        (elapsed / self.single_secs).min(self.count)
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct ForgeTake {
    pub output: Vec<ItemCount>,
    pub extra: Vec<ItemCount>,
    pub returned: Vec<ItemCount>,
}

/// What the take-all claimed, and one retcode per queue it could not claim.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct ForgeTakeAll {
    pub take: ForgeTake,
    pub failed: Vec<Retcode>,
}

/// The highest row reached at `player_level`, 0 below the first.
pub fn max_queues(updates: &Table<ForgeUpdateRow>, player_level: u32) -> u32 {
    updates
        .iter()
        .filter(|row| row.player_level <= player_level)
        .max_by_key(|row| row.player_level)
        .map_or(0, |row| row.forge_queue_num)
}

pub fn queue_data(queue_id: u32, queue: &ForgeQueue) -> ForgeQueueData {
    ForgeQueueData {
        queue_id,
        forge_id: queue.forge_id,
        finish_count: queue.takable(),
        unfinished_count: queue.unfinished(),
        next_finish_timestamp: queue.next_finish(),
        total_finish_timestamp: queue.total_finish(),
        avatar_id: queue.avatar_id.0,
        ..ForgeQueueData::default()
    }
}

pub fn is_unlocked(world: &World, player: Entity, row: &ForgeRow) -> bool {
    row.is_default_show
        || world
            .get::<ForgeQueues>(player)
            .is_some_and(|queues| queues.unlocked.contains(&row.id))
}

pub fn day_limit(pack: &ResourcePack) -> u32 {
    pack.item().const_values.u32(DAY_LIMIT).unwrap_or(0)
}

/// Due before the last reset boundary of the region that has passed.
pub fn refresh_due(last: UnixMillis, last_boundary: UnixMillis) -> bool {
    last.0 == 0 || last < last_boundary
}

/// Refills to the day limit, it does not add.
pub fn try_refresh_points(world: &mut World, player: Entity) {
    if !basic::is_open(world, player, OPEN_STATE) {
        return;
    }

    let boundary = world
        .get::<DailyReset>(player)
        .map_or(UnixMillis(0), |reset| reset.last_boundary);
    let last = world
        .get::<ForgeQueues>(player)
        .map_or(UnixMillis(0), |queues| queues.last_point_refresh);
    if !refresh_due(last, boundary) {
        return;
    }

    let limit = day_limit(&world.resource::<GameData>().0);
    let now = world.resource::<WallClock>().now();
    world
        .entity_mut(player)
        .entry::<ForgeQueues>()
        .or_default()
        .into_mut()
        .last_point_refresh = now;
    set_prop(world, player, PlayerProp::ForgePoint, i64::from(limit));
}

fn points(world: &World, player: Entity) -> u32 {
    u32::try_from(prop(world, player, PlayerProp::ForgePoint)).unwrap_or(0)
}

/// Only while the forge is open, capped at the day limit.
fn return_points(world: &mut World, player: Entity, per_item: u32, unfinished: u32) {
    if !basic::is_open(world, player, OPEN_STATE) {
        return;
    }

    let limit = day_limit(&world.resource::<GameData>().0);
    let back = per_item.saturating_mul(unfinished);
    let balance = points(world, player).saturating_add(back).min(limit);
    set_prop(world, player, PlayerProp::ForgePoint, i64::from(balance));
}

/// Checks run in a fixed order, each with its own retcode.
pub fn start(world: &mut World, player: Entity, req: &ForgeStartReq) -> Result<u32, Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let (chosen, row) = check_request(world, player, req, &data)?;

    // Step 1: Check the queue room and the output stack.
    let queues = world
        .get::<ForgeQueues>(player)
        .cloned()
        .unwrap_or_default();
    check_queue_room(world, player, &data, row, req.forge_count, &queues)?;

    // Step 2: Price the forge and check it.
    let point_cost = row.forge_point.saturating_mul(req.forge_count);
    if point_cost > points(world, player) {
        return Err(Retcode::FORGE_POINT_NOT_ENOUGH);
    }

    let cost = check_materials(world, player, row, req.forge_count)?;
    let queue_id = new_queue_id(&queues).ok_or(Retcode::FAIL)?;

    // Step 3: Pay and queue the forge.
    item::pay(world, cost);
    if point_cost > 0 {
        let left = points(world, player) - point_cost;
        set_prop(world, player, PlayerProp::ForgePoint, i64::from(left));
    }

    enqueue(world, player, chosen, req, row, queue_id);

    Ok(queue_id)
}

fn check_request<'a>(
    world: &World,
    player: Entity,
    req: &ForgeStartReq,
    data: &'a ResourcePack,
) -> Result<(Entity, &'a ForgeRow), Retcode> {
    if !basic::is_open(world, player, OPEN_STATE) {
        return Err(Retcode::OPEN_STATE_NOT_OPEN);
    }

    let Some(chosen) = avatar::by_id(world, player, AvatarId(req.avatar_id)) else {
        return Err(Retcode::FAIL);
    };

    if req.forge_count == 0 {
        return Err(Retcode::FAIL);
    }

    let Some(row) = data.craft().forges.get(req.forge_id) else {
        return Err(Retcode::NOT_FOUND_CONFIG);
    };

    if basic::level(world, player) < row.player_level {
        return Err(Retcode::PLAYER_LEVEL_LESS_THAN);
    }

    if !is_unlocked(world, player, row) {
        return Err(Retcode::FORGE_IS_LOCKED);
    }

    let world_level = u32::try_from(prop(world, player, PlayerProp::WorldLevel)).unwrap_or(0);
    if !row.effective_world_levels.contains(&world_level) {
        return Err(Retcode::FORGE_WORLD_LEVEL_NOT_MATCH);
    }

    Ok((chosen, row))
}

fn check_queue_room(
    world: &World,
    player: Entity,
    data: &ResourcePack,
    row: &ForgeRow,
    forge_count: u32,
    queues: &ForgeQueues,
) -> Result<(), Retcode> {
    let level = basic::level(world, player);
    if queues.queues.len() as u32 >= max_queues(&data.craft().forge_updates, level) {
        return Err(Retcode::FORGE_QUEUE_FULL);
    }

    if forge_count > row.queue_num {
        return Err(Retcode::FORGE_QUEUE_CAPACITY);
    }

    check_output_stack(world, player, data, row, forge_count, queues)
}

fn check_materials(
    world: &mut World,
    player: Entity,
    row: &ForgeRow,
    forge_count: u32,
) -> Result<CostToken, Retcode> {
    let mut materials = Vec::new();
    for line in &row.material_items {
        if line.count == 0 {
            warn!("forge {} has a zero count material", row.id);
            return Err(Retcode::FAIL);
        }

        let count = line.count.saturating_mul(forge_count);
        materials.push(ItemCount { item: line.item, count });
    }

    if materials.is_empty() {
        return Err(Retcode::FAIL);
    }

    if row.scoin_cost > 0 {
        let count = row.scoin_cost.saturating_mul(forge_count);
        materials.push(ItemCount { item: MORA, count });
    }

    item::check_cost(
        world,
        player,
        &Cost(materials),
        ActionReasonType::FORGE_COST,
    )
}

fn enqueue(
    world: &mut World,
    player: Entity,
    chosen: Entity,
    req: &ForgeStartReq,
    row: &ForgeRow,
    queue_id: u32,
) {
    let reduce = reduce_ratio(world, chosen, row);
    let single_secs = ((1.0 - reduce) * row.forge_time_secs as f32 + 0.5).max(1.0) as u32;
    let queue = ForgeQueue {
        forge_id: row.id,
        avatar_id: AvatarId(req.avatar_id),
        count: req.forge_count,
        finished: 0,
        taken: 0,
        start_secs: now_secs(world),
        single_secs,
    };

    let data = queue_data(queue_id, &queue);
    let mut forging = world.entity_mut(player);
    let mut forging = forging.entry::<ForgeQueues>().or_default().into_mut();
    forging.queues.insert(queue_id, queue);
    notify_queues(
        world,
        player,
        BTreeMap::from([(queue_id, data)]),
        Vec::new(),
    );
    sync(world, player);
}

/// The queued and new output together must fit the result item's stack limit.
fn check_output_stack(
    world: &World,
    player: Entity,
    data: &ResourcePack,
    row: &ForgeRow,
    forge_count: u32,
    queues: &ForgeQueues,
) -> Result<(), Retcode> {
    let craft = data.craft();
    let Some(stack_limit) = data
        .item()
        .materials
        .get(row.result_item_id)
        .map(|m| m.stack_limit)
    else {
        return Ok(());
    };

    let mut future = forge_count.saturating_mul(row.result_item_count);
    future = future.saturating_add(item::count(world, player, row.result_item_id));
    for queue in queues.queues.values() {
        let Some(queued) = craft.forges.get(queue.forge_id) else {
            return Err(Retcode::NOT_FOUND_CONFIG);
        };

        if queued.result_item_id == row.result_item_id {
            let left = queue.count.saturating_sub(queue.taken);
            future = future.saturating_add(left.saturating_mul(queued.result_item_count));
        }
    }

    if future > stack_limit {
        return Err(Retcode::FORGE_OUTPUT_STACK_LIMIT);
    }

    Ok(())
}

/// One past the highest live id, so ids restart once all are taken.
fn new_queue_id(queues: &ForgeQueues) -> Option<u32> {
    queues
        .queues
        .last_key_value()
        .map_or(Some(1), |(&id, _)| id.checked_add(1))
}

/// The largest ratio of the chosen avatar for the row's forge type.
fn reduce_ratio(world: &World, avatar: Entity, row: &ForgeRow) -> f32 {
    crate::life::effects_of(world, avatar)
        .into_iter()
        .filter_map(|(_, effect)| match effect {
            LifeEffect::ForgeReduceTime { forge_types, ratio }
                if forge_types.contains(&row.forge_type) =>
            {
                Some(ratio)
            }
            _ => None,
        })
        .fold(0.0, f32::max)
}

/// Takes what is finished.
///
/// A stop also refunds the rest.
pub fn manipulate(
    world: &mut World,
    player: Entity,
    queue_id: u32,
    stop: bool,
) -> Result<ForgeTake, Retcode> {
    sync(world, player);
    let Some(queue) = world
        .get::<ForgeQueues>(player)
        .and_then(|queues| queues.queues.get(&queue_id).cloned())
    else {
        return Err(Retcode::FORGE_QUEUE_NOT_FOUND);
    };

    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.craft().forges.get(queue.forge_id) else {
        return Err(Retcode::NOT_FOUND_CONFIG);
    };

    // Step 1: Collect the output of the finished items.
    let takable = queue.takable();
    let output_reason =
        ActionReason::limited(ActionReasonType::FORGE_OUTPUT, ItemLimitType::FORGE_DROP);
    let output = collect_output(world, player, row, takable, output_reason)?;

    // Step 2: Refund the unfinished items on a stop.
    let returned = if stop && queue.unfinished() > 0 {
        refund_unfinished(world, player, row, queue.unfinished())
    } else {
        BTreeMap::new()
    };

    let take = ForgeTake {
        output: roll::lines(&output),
        extra: Vec::new(),
        returned: roll::lines(&returned),
    };

    if take.output.is_empty() && take.returned.is_empty() {
        return Err(Retcode::FORGE_QUEUE_EMPTY);
    }

    // Step 3: Grant what was taken.
    let return_reason = ActionReason::new(ActionReasonType::FORGE_RETURN);
    item::check_grant(world, player, &take.output, output_reason)?;
    item::check_grant(world, player, &take.returned, return_reason)?;
    item::grant(world, player, &take.output, output_reason);
    item::grant(world, player, &take.returned, return_reason);

    update_queue(world, player, queue_id, stop)?;
    if takable > 0 {
        let report = ForgeReport::new(&data, takable, &take.output);
        watchers::forged(world, player, &report);
    }

    sync(world, player);

    Ok(take)
}

fn collect_output(
    world: &mut World,
    player: Entity,
    row: &ForgeRow,
    takable: u32,
    output_reason: ActionReason,
) -> Result<BTreeMap<ItemId, u32>, Retcode> {
    let mut output = BTreeMap::new();
    if row.result_item_id.0 != 0 {
        roll::add(
            &mut output,
            row.result_item_id,
            row.result_item_count.saturating_mul(takable),
        );
    }

    if row.main_random_drop_id.0 != 0 && takable > 0 {
        let level = basic::level(world, player);
        let (drop, limit) = (row.main_random_drop_id, output_reason.item_limit);
        let dropped =
            item::roll_drop(world, player, drop, takable, level, limit).map_err(|error| {
                warn!("forge {} drop not rolled: {error}", row.id);
                Retcode::FAIL
            })?;
        for line in dropped {
            roll::add(&mut output, line.item, line.count);
        }
    }

    Ok(output)
}

fn refund_unfinished(
    world: &mut World,
    player: Entity,
    row: &ForgeRow,
    unfinished: u32,
) -> BTreeMap<ItemId, u32> {
    let mut returned = BTreeMap::new();
    for line in &row.material_items {
        roll::add(
            &mut returned,
            line.item,
            line.count.saturating_mul(unfinished),
        );
    }

    roll::add(
        &mut returned,
        MORA,
        row.scoin_cost.saturating_mul(unfinished),
    );
    if row.forge_point > 0 {
        return_points(world, player, row.forge_point, unfinished);
    }

    returned
}

fn update_queue(
    world: &mut World,
    player: Entity,
    queue_id: u32,
    stop: bool,
) -> Result<(), Retcode> {
    let mut queues = world.get_mut::<ForgeQueues>(player).ok_or(Retcode::FAIL)?;
    let Some(live) = queues.queues.get_mut(&queue_id) else {
        return Err(Retcode::FAIL);
    };

    live.taken = live.finished;
    let shown = BTreeMap::from([(queue_id, queue_data(queue_id, live))]);
    let done = live.unfinished() == 0 || stop;
    if done {
        queues.queues.remove(&queue_id);
    }

    notify_queues(world, player, shown, Vec::new());
    if done {
        notify_queues(world, player, BTreeMap::new(), vec![queue_id]);
    }

    Ok(())
}

/// The take-all (not in 3.4): claims each queue with finished items in id order.
pub fn take_all(world: &mut World, player: Entity) -> ForgeTakeAll {
    sync(world, player);

    let finished: Vec<u32> = world
        .get::<ForgeQueues>(player)
        .map(|queues| {
            let takable = queues
                .queues
                .iter()
                .filter(|(_, queue)| queue.takable() > 0);
            takable.map(|(&id, _)| id).collect()
        })
        .unwrap_or_default();

    let (mut output, mut extra, mut returned) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
    let mut failed = Vec::new();
    for queue_id in finished {
        match manipulate(world, player, queue_id, false) {
            Ok(take) => {
                merge(&mut output, &take.output);
                merge(&mut extra, &take.extra);
                merge(&mut returned, &take.returned);
            }
            Err(retcode) => failed.push(retcode),
        }
    }

    let take = ForgeTake {
        output: roll::lines(&output),
        extra: roll::lines(&extra),
        returned: roll::lines(&returned),
    };

    ForgeTakeAll { take, failed }
}

fn merge(total: &mut BTreeMap<ItemId, u32>, lines: &[ItemCount]) {
    for line in lines {
        roll::add(total, line.item, line.count);
    }
}

/// Moves finish counts to now, notifies them, re-arms the timer.
pub fn sync(world: &mut World, player: Entity) {
    let now = now_secs(world);
    let Some(mut queues) = world.get_mut::<ForgeQueues>(player) else {
        return;
    };

    let mut changed = BTreeMap::new();
    let mut next: Option<u32> = None;
    for (&id, queue) in &mut queues.queues {
        if queue.restart_if_ahead(now) {
            changed.insert(id, queue_data(id, queue));
        }

        let finished = queue.finished_at(now);
        if finished > queue.finished {
            queue.finished = finished;
            changed.insert(id, queue_data(id, queue));
        }

        if queue.unfinished() > 0 && queue.single_secs > 0 {
            let wait = queue.next_finish().saturating_sub(now).max(1);
            next = Some(next.map_or(wait, |next| next.min(wait)));
        }
    }

    let old = queues.timer.take();
    if let Some(old) = old {
        cancel(world, old);
    }

    if let Some(wait) = next {
        let spec = TimerSpec {
            clock: Clock::Wall,
            delay: Duration::from_secs(u64::from(wait)),
            repeat: Repeat::Once,
            owner: player,
            callback: timer_fired,
            payload: 0,
        };
        match schedule(world, spec) {
            Ok(id) => {
                if let Some(mut queues) = world.get_mut::<ForgeQueues>(player) {
                    queues.timer = Some(id);
                }
            }
            Err(error) => warn!("forge timer not scheduled: {error}"),
        }
    }

    if !changed.is_empty() {
        notify_queues(world, player, changed, Vec::new());
    }
}

/// Every queue keeps the time it had left, as the rewound timer does, and is sent again.
pub(crate) fn on_clock_rewound(world: &mut World, rewound: &WallClockRewound) {
    let back = rewound.back_secs();
    let mut forges = world.query::<(Entity, &mut ForgeQueues)>();
    let mut moved = Vec::new();
    for (player, mut queues) in forges.iter_mut(world) {
        if queues.queues.is_empty() {
            continue;
        }

        for queue in queues.queues.values_mut() {
            queue.start_secs = queue.start_secs.saturating_sub(back);
        }

        moved.push(player);
    }

    for player in moved {
        sync(world, player);
        let all = all_queue_data(world, player);
        notify_queues(world, player, all, Vec::new());
    }
}

fn timer_fired(world: &mut World, fired: Fired) {
    if let Some(mut queues) = world.get_mut::<ForgeQueues>(fired.owner) {
        queues.timer = None;
    }
    sync(world, fired.owner);
}

fn notify_queues(
    world: &mut World,
    player: Entity,
    forge_queue_map: BTreeMap<u32, ForgeQueueData>,
    removed: Vec<u32>,
) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };
    let notify = ForgeQueueDataNotify {
        forge_queue_map: forge_queue_map.into_iter().collect(),
        removed_forge_queue_list: removed,
        ..ForgeQueueDataNotify::default()
    };
    send(world, Recipient::Player(uid), notify);
}

fn all_queue_data(world: &World, player: Entity) -> BTreeMap<u32, ForgeQueueData> {
    world
        .get::<ForgeQueues>(player)
        .map(|queues| {
            queues
                .queues
                .iter()
                .map(|(&id, queue)| (id, queue_data(id, queue)))
                .collect()
        })
        .unwrap_or_default()
}

fn max_queue_num(world: &World, player: Entity) -> u32 {
    let data = world.resource::<GameData>().0.clone();
    max_queues(&data.craft().forge_updates, basic::level(world, player))
}

/// Unlocked forges, then the default-shown rest, plus the queue cap and every queue.
pub(crate) fn notify_all(world: &mut World, player: Entity) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };

    let data = world.resource::<GameData>().0.clone();
    let unlocked = world
        .get::<ForgeQueues>(player)
        .map(|queues| queues.unlocked.clone())
        .unwrap_or_default();

    let mut forge_id_list: Vec<u32> = unlocked.iter().copied().collect();
    let shown = data
        .craft()
        .forges
        .iter()
        .filter(|row| row.is_default_show && !unlocked.contains(&row.id));
    forge_id_list.extend(shown.map(|row| row.id));

    let notify = ForgeDataNotify {
        forge_id_list,
        max_queue_num: max_queue_num(world, player),
        forge_queue_map: all_queue_data(world, player).into_iter().collect(),
        ..ForgeDataNotify::default()
    };

    send(world, Recipient::Player(uid), notify);
}

/// Refills points and re-arms the timer the save does not keep.
pub(crate) fn on_spawned(world: &mut World, player: Entity) {
    try_refresh_points(world, player);
    sync(world, player);
}

fn hints(lines: &[ItemCount]) -> Vec<ItemHint> {
    lines
        .iter()
        .map(|line| ItemHint {
            item_id: line.item.0,
            count: line.count,
            ..ItemHint::default()
        })
        .collect()
}

pub(crate) fn on_forge_start(
    world: &mut World,
    ctx: &HandlerCtx,
    req: ForgeStartReq,
) -> ForgeStartRsp {
    let retcode = start(world, ctx.player, &req)
        .err()
        .unwrap_or(Retcode::SUCC);
    ForgeStartRsp { retcode: retcode.0, ..ForgeStartRsp::default() }
}

pub(crate) fn on_forge_get_queue_data(
    world: &mut World,
    ctx: &HandlerCtx,
    _: ForgeGetQueueDataReq,
) -> ForgeGetQueueDataRsp {
    ForgeGetQueueDataRsp {
        forge_queue_map: all_queue_data(world, ctx.player).into_iter().collect(),
        max_queue_num: max_queue_num(world, ctx.player),
        ..ForgeGetQueueDataRsp::default()
    }
}

pub(crate) fn on_forge_queue_manipulate(
    world: &mut World,
    ctx: &HandlerCtx,
    req: ForgeQueueManipulateReq,
) -> ForgeQueueManipulateRsp {
    let stop = req.manipulate_type == ForgeQueueManipulateType::STOP_FORGE;
    match manipulate(world, ctx.player, req.forge_queue_id, stop) {
        Ok(take) => ForgeQueueManipulateRsp {
            manipulate_type: req.manipulate_type,
            output_item_list: hints(&take.output),
            extra_output_item_list: hints(&take.extra),
            return_item_list: hints(&take.returned),
            ..ForgeQueueManipulateRsp::default()
        },
        Err(retcode) => ForgeQueueManipulateRsp {
            manipulate_type: req.manipulate_type,
            retcode: retcode.0,
            ..ForgeQueueManipulateRsp::default()
        },
    }
}

pub(crate) fn on_take_all_forge_output(
    world: &mut World,
    ctx: &HandlerCtx,
    _: TakeAllForgeOutputReq,
) -> TakeAllForgeOutputRsp {
    let all = take_all(world, ctx.player);
    TakeAllForgeOutputRsp {
        retcode_list: all.failed.iter().map(|retcode| retcode.0).collect(),
        output_item_list: hints(&all.take.output),
        extra_output_item_list: hints(&all.take.extra),
        return_item_list: hints(&all.take.returned),
        ..TakeAllForgeOutputRsp::default()
    }
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::basic::open_state;
    use open_shen_resources::WatcherTriggerType;

    use super::*;
    use crate::testing::*;

    const HOUR: Duration = Duration::from_secs(3600);

    fn req(forge_id: u32, forge_count: u32) -> ForgeStartReq {
        ForgeStartReq {
            forge_id,
            forge_count,
            avatar_id: COOK.0,
            ..ForgeStartReq::default()
        }
    }

    fn ready(harness: &mut Harness) {
        open_state::set(&mut harness.world, harness.player, OPEN_STATE_FORGE, 1);
        try_refresh_points(&mut harness.world, harness.player);
        harness.give(ORE, 100);
        harness.give(MORA, 1000);
        harness.settle();
        harness.sent();
    }

    fn queue(harness: &Harness, id: u32) -> ForgeQueue {
        harness
            .world
            .get::<ForgeQueues>(harness.player)
            .unwrap()
            .queues[&id]
            .clone()
    }

    #[test]
    fn max_queues_takes_the_highest_row_reached_and_zero_below_the_first() {
        let rows = |levels: &[(u32, u32)]| {
            let rows = levels
                .iter()
                .map(|&(player_level, forge_queue_num)| ForgeUpdateRow {
                    player_level,
                    forge_queue_num,
                });
            Table::from_rows("forge updates", rows.collect()).unwrap()
        };

        let updates = rows(&[(1, 1), (5, 2), (10, 3), (15, 4)]);

        assert_eq!(max_queues(&updates, 0), 0);
        assert_eq!(max_queues(&updates, 4), 1);
        assert_eq!(max_queues(&updates, 12), 3);
        assert_eq!(max_queues(&updates, 60), 4);
    }

    #[test]
    fn finished_items_follow_the_single_time_and_stop_at_the_count() {
        let queue = ForgeQueue {
            forge_id: FORGE,
            avatar_id: COOK,
            count: 3,
            finished: 0,
            taken: 0,
            start_secs: 100,
            single_secs: 10,
        };

        assert_eq!(queue.finished_at(109), 0);
        assert_eq!(queue.finished_at(125), 2);
        assert_eq!(queue.finished_at(1000), 3);
        assert_eq!(queue.total_finish(), 130);
        assert_eq!(queue.next_finish(), 110);
    }

    #[test]
    fn a_queue_stamped_before_the_clock_went_back_keeps_its_finished_items() {
        let mut queue = ForgeQueue {
            forge_id: FORGE,
            avatar_id: COOK,
            count: 3,
            finished: 1,
            taken: 0,
            start_secs: 1_000 + 604_800,
            single_secs: 100,
        };

        assert!(queue.restart_if_ahead(1_000));
        assert_eq!((queue.next_finish(), queue.finished_at(1_000)), (1_100, 1));
        assert!(!queue.restart_if_ahead(1_000));
    }

    #[test]
    fn a_clock_set_back_keeps_each_queue_its_remaining_time_and_resends_it() {
        let mut harness = Harness::new();
        ready(&mut harness);
        start(&mut harness.world, harness.player, &req(FORGE, 2)).unwrap();
        harness.sent();
        let started = queue(&harness, 1).start_secs;

        let now = harness.world.resource::<WallClock>().now();
        rewind_wall_clock(&mut harness.world, now.saturating_sub(HOUR));
        harness.settle();
        let [resent] = harness
            .sent_of::<ForgeQueueDataNotify>()
            .try_into()
            .unwrap();
        harness.advance_secs(u64::from(FORGE_SECS));
        let [finished] = harness
            .sent_of::<ForgeQueueDataNotify>()
            .try_into()
            .unwrap();

        let moved = started - 3600;
        assert_eq!(
            resent.forge_queue_map[&1].next_finish_timestamp,
            moved + FORGE_SECS
        );
        assert_eq!(
            resent.forge_queue_map[&1].total_finish_timestamp,
            moved + 2 * FORGE_SECS
        );
        assert_eq!(finished.forge_queue_map[&1].finish_count, 1);
    }

    #[test]
    fn a_closed_forge_is_refused() {
        let mut harness = Harness::new();

        let result = start(&mut harness.world, harness.player, &req(FORGE, 1));

        assert_eq!(result, Err(Retcode::OPEN_STATE_NOT_OPEN));
    }

    #[test]
    fn starting_pays_materials_mora_and_points_and_opens_a_queue() {
        let mut harness = Harness::new();
        ready(&mut harness);

        let id = start(&mut harness.world, harness.player, &req(FORGE, 2)).unwrap();

        assert_eq!(id, 1);
        assert_eq!(harness.count(ORE), 96);
        assert_eq!(harness.count(MORA), 990);
        assert_eq!(
            points(&harness.world, harness.player),
            FORGE_DAY_LIMIT - 2 * FORGE_POINT_COST
        );
        let queue = queue(&harness, 1);
        assert_eq!((queue.count, queue.single_secs), (2, FORGE_SECS));
        let [notify] = harness
            .sent_of::<ForgeQueueDataNotify>()
            .try_into()
            .unwrap();
        assert_eq!(notify.forge_queue_map[&1].unfinished_count, 2);
    }

    #[test]
    fn queue_ids_restart_at_one_once_every_queue_is_collected() {
        let mut harness = Harness::new();
        ready(&mut harness);
        start(&mut harness.world, harness.player, &req(FORGE, 1)).unwrap();
        harness.advance_secs(u64::from(FORGE_SECS));
        manipulate(&mut harness.world, harness.player, 1, false).unwrap();

        let id = start(&mut harness.world, harness.player, &req(FORGE, 1)).unwrap();

        assert_eq!(id, 1);
    }

    #[test]
    fn no_queue_id_past_the_highest_live_one_is_refused_before_paying() {
        let mut harness = Harness::new();
        ready(&mut harness);
        harness.set_level(5);
        let last = ForgeQueue {
            forge_id: FORGE,
            avatar_id: COOK,
            count: 1,
            finished: 0,
            taken: 0,
            start_secs: now_secs(&harness.world),
            single_secs: FORGE_SECS,
        };

        let mut entity = harness.world.entity_mut(harness.player);
        let mut forging = entity.entry::<ForgeQueues>().or_default().into_mut();
        forging.queues.insert(u32::MAX, last);

        let result = start(&mut harness.world, harness.player, &req(FORGE, 1));

        assert_eq!(result, Err(Retcode::FAIL));
        assert_eq!(harness.count(ORE), 100);
    }

    #[test]
    fn the_queue_cap_and_the_per_queue_capacity_are_enforced() {
        let mut harness = Harness::new();
        ready(&mut harness);

        let too_many = start(&mut harness.world, harness.player, &req(FORGE, 6));
        start(&mut harness.world, harness.player, &req(FORGE, 1)).unwrap();
        let second = start(&mut harness.world, harness.player, &req(FORGE, 1));

        assert_eq!(too_many, Err(Retcode::FORGE_QUEUE_CAPACITY));
        assert_eq!(second, Err(Retcode::FORGE_QUEUE_FULL));
    }

    #[test]
    fn a_forge_outside_its_world_levels_is_refused() {
        let mut harness = Harness::new();
        ready(&mut harness);

        let result = start(&mut harness.world, harness.player, &req(HIGH_FORGE, 1));

        assert_eq!(result, Err(Retcode::FORGE_WORLD_LEVEL_NOT_MATCH));
    }

    #[test]
    fn too_few_forge_points_is_refused_before_any_payment() {
        let mut harness = Harness::new();
        ready(&mut harness);
        set_prop(
            &mut harness.world,
            harness.player,
            PlayerProp::ForgePoint,
            150,
        );

        let result = start(&mut harness.world, harness.player, &req(FORGE, 2));

        assert_eq!(result, Err(Retcode::FORGE_POINT_NOT_ENOUGH));
        assert_eq!(harness.count(ORE), 100);
    }

    #[test]
    fn a_reduce_time_talent_halves_the_item_time() {
        let mut harness = Harness::new();
        ready(&mut harness);
        let request = ForgeStartReq { avatar_id: DOUBLER.0, ..req(FORGE, 1) };

        start(&mut harness.world, harness.player, &request).unwrap();

        assert_eq!(queue(&harness, 1).single_secs, FORGE_SECS / 2);
    }

    #[test]
    fn taking_before_anything_finishes_is_forge_queue_empty() {
        let mut harness = Harness::new();
        ready(&mut harness);
        start(&mut harness.world, harness.player, &req(FORGE, 1)).unwrap();

        let result = manipulate(&mut harness.world, harness.player, 1, false);

        assert_eq!(result, Err(Retcode::FORGE_QUEUE_EMPTY));
        assert_eq!(
            manipulate(&mut harness.world, harness.player, 9, false),
            Err(Retcode::FORGE_QUEUE_NOT_FOUND)
        );
    }

    #[test]
    fn the_timer_notifies_each_finished_item_and_taking_all_removes_the_queue() {
        let mut harness = Harness::new();
        ready(&mut harness);
        start(&mut harness.world, harness.player, &req(FORGE, 2)).unwrap();
        harness.sent();

        harness.advance_secs(u64::from(FORGE_SECS));
        let [first] = harness
            .sent_of::<ForgeQueueDataNotify>()
            .try_into()
            .unwrap();
        let taken = manipulate(&mut harness.world, harness.player, 1, false).unwrap();
        harness.advance_secs(u64::from(FORGE_SECS));
        let last = manipulate(&mut harness.world, harness.player, 1, false).unwrap();

        assert_eq!(first.forge_queue_map[&1].finish_count, 1);
        assert_eq!(taken.output, [line(ENHANCED_ORE, 1)]);
        assert_eq!(last.output, [line(ENHANCED_ORE, 1)]);
        assert_eq!(harness.count(ENHANCED_ORE), 2);
        assert!(
            harness
                .world
                .get::<ForgeQueues>(harness.player)
                .unwrap()
                .queues
                .is_empty()
        );
    }

    #[test]
    fn stopping_takes_the_finished_and_refunds_the_rest_with_points() {
        let mut harness = Harness::new();
        ready(&mut harness);
        start(&mut harness.world, harness.player, &req(FORGE, 3)).unwrap();
        harness.advance_secs(u64::from(FORGE_SECS));

        let take = manipulate(&mut harness.world, harness.player, 1, true).unwrap();

        assert_eq!(take.output, [line(ENHANCED_ORE, 1)]);
        assert_eq!(take.returned, [line(MORA, 10), line(ORE, 4)]);
        assert_eq!(harness.count(ORE), 98);
        assert_eq!(
            points(&harness.world, harness.player),
            FORGE_DAY_LIMIT - FORGE_POINT_COST
        );
        assert!(
            harness
                .world
                .get::<ForgeQueues>(harness.player)
                .unwrap()
                .queues
                .is_empty()
        );
    }

    #[test]
    fn points_refill_once_per_reset_and_only_while_the_forge_is_open() {
        let mut harness = Harness::new();

        try_refresh_points(&mut harness.world, harness.player);
        let closed = points(&harness.world, harness.player);
        open_state::set(&mut harness.world, harness.player, OPEN_STATE_FORGE, 1);
        try_refresh_points(&mut harness.world, harness.player);
        set_prop(
            &mut harness.world,
            harness.player,
            PlayerProp::ForgePoint,
            5,
        );
        try_refresh_points(&mut harness.world, harness.player);
        let same_day = points(&harness.world, harness.player);
        let later = UnixMillis(NOW.0 + 1);
        harness
            .world
            .entity_mut(harness.player)
            .insert(DailyReset { last_boundary: later });
        try_refresh_points(&mut harness.world, harness.player);

        assert_eq!(closed, 0);
        assert_eq!(same_day, 5);
        assert_eq!(points(&harness.world, harness.player), FORGE_DAY_LIMIT);
    }

    #[test]
    fn a_point_refill_at_a_later_clock_holds_until_a_reset_passes_it() {
        let mut harness = Harness::new();
        let player = harness.player;
        open_state::set(&mut harness.world, player, OPEN_STATE_FORGE, 1);
        try_refresh_points(&mut harness.world, player);
        set_prop(&mut harness.world, player, PlayerProp::ForgePoint, 5);
        let later = UnixMillis(NOW.0 + 2 * 86_400_000);
        harness
            .world
            .get_mut::<ForgeQueues>(player)
            .unwrap()
            .last_point_refresh = later;

        try_refresh_points(&mut harness.world, player);
        let held = points(&harness.world, player);
        let past_it = UnixMillis(later.0 + 86_400_000);
        harness
            .world
            .entity_mut(player)
            .insert(DailyReset { last_boundary: past_it });
        try_refresh_points(&mut harness.world, player);

        assert_eq!(held, 5);
        assert_eq!(points(&harness.world, player), FORGE_DAY_LIMIT);
    }

    #[test]
    fn the_login_notify_lists_default_forges_and_the_queue_cap() {
        let mut harness = Harness::new();

        notify_all(&mut harness.world, harness.player);

        let [notify] = harness.sent_of::<ForgeDataNotify>().try_into().unwrap();
        assert_eq!(notify.forge_id_list, [FORGE, HIGH_FORGE]);
        assert_eq!(notify.max_queue_num, 1);
    }

    fn running_queue(harness: &Harness, count: u32, done: u32) -> ForgeQueue {
        let now = now_secs(&harness.world);
        ForgeQueue {
            forge_id: FORGE,
            avatar_id: COOK,
            count,
            finished: 0,
            taken: 0,
            start_secs: now - done * FORGE_SECS,
            single_secs: FORGE_SECS,
        }
    }

    #[test]
    fn take_all_collects_every_finished_item_and_keeps_unfinished_queues() {
        let mut harness = Harness::new();
        ready(&mut harness);
        let queues = ForgeQueues {
            queues: BTreeMap::from([
                (1, running_queue(&harness, 2, 2)),
                (2, running_queue(&harness, 3, 1)),
                (3, running_queue(&harness, 1, 0)),
            ]),
            ..ForgeQueues::default()
        };

        harness.world.entity_mut(harness.player).insert(queues);

        let all = take_all(&mut harness.world, harness.player);

        assert_eq!(all.take.output, [line(ENHANCED_ORE, 3)]);
        assert!(all.failed.is_empty());
        assert_eq!(harness.count(ENHANCED_ORE), 3);
        let left = &harness
            .world
            .get::<ForgeQueues>(harness.player)
            .unwrap()
            .queues;
        assert_eq!(left.keys().copied().collect::<Vec<_>>(), [2, 3]);
        assert_eq!(left[&2].takable(), 0);
    }

    #[test]
    fn take_all_with_nothing_finished_succeeds_with_empty_lists() {
        let mut harness = Harness::new();
        ready(&mut harness);
        start(&mut harness.world, harness.player, &req(FORGE, 1)).unwrap();

        let all = take_all(&mut harness.world, harness.player);

        assert_eq!(all, ForgeTakeAll::default());
        assert_eq!(queue(&harness, 1).count, 1);
    }

    #[test]
    fn take_all_reports_a_queue_without_its_row_and_claims_the_rest() {
        let mut harness = Harness::new();
        ready(&mut harness);
        let broken = ForgeQueue { forge_id: 999, ..running_queue(&harness, 1, 1) };
        let queues = ForgeQueues {
            queues: BTreeMap::from([(1, broken), (2, running_queue(&harness, 1, 1))]),
            ..ForgeQueues::default()
        };

        harness.world.entity_mut(harness.player).insert(queues);

        let all = take_all(&mut harness.world, harness.player);

        assert_eq!(all.failed, [Retcode::NOT_FOUND_CONFIG]);
        assert_eq!(all.take.output, [line(ENHANCED_ORE, 1)]);
    }

    #[test]
    fn the_timer_is_rescheduled_from_saved_start_times_on_spawn() {
        let mut harness = Harness::new();
        let start_secs = now_secs(&harness.world) - FORGE_SECS - 1;
        let queue = ForgeQueue {
            forge_id: FORGE,
            avatar_id: COOK,
            count: 3,
            finished: 0,
            taken: 0,
            start_secs,
            single_secs: FORGE_SECS,
        };

        let saved = ForgeQueues {
            queues: BTreeMap::from([(1, queue)]),
            ..ForgeQueues::default()
        };

        harness.world.entity_mut(harness.player).insert(saved);

        on_spawned(&mut harness.world, harness.player);
        let [caught_up] = harness
            .sent_of::<ForgeQueueDataNotify>()
            .try_into()
            .unwrap();
        harness.advance_secs(u64::from(FORGE_SECS));
        let [ticked] = harness
            .sent_of::<ForgeQueueDataNotify>()
            .try_into()
            .unwrap();

        assert_eq!(caught_up.forge_queue_map[&1].finish_count, 1);
        assert_eq!(ticked.forge_queue_map[&1].finish_count, 2);
    }

    #[test]
    fn stopping_returns_points_capped_at_the_day_limit() {
        let mut harness = Harness::new();
        ready(&mut harness);
        start(&mut harness.world, harness.player, &req(FORGE, 3)).unwrap();
        set_prop(
            &mut harness.world,
            harness.player,
            PlayerProp::ForgePoint,
            i64::from(FORGE_DAY_LIMIT) - 50,
        );

        manipulate(&mut harness.world, harness.player, 1, true).unwrap();

        assert_eq!(points(&harness.world, harness.player), FORGE_DAY_LIMIT);
    }

    #[test]
    fn a_claim_counts_the_items_taken_toward_do_forge() {
        let mut harness = Harness::new();
        ready(&mut harness);
        let watcher = harness.watch(1, WatcherTriggerType::DoForge, ["", ""]);
        start(&mut harness.world, harness.player, &req(FORGE, 2)).unwrap();
        harness.advance_secs(u64::from(2 * FORGE_SECS));

        manipulate(&mut harness.world, harness.player, 1, false).unwrap();

        assert_eq!(harness.watched(watcher), 2);
    }
}
