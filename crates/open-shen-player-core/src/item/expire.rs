//! Expiring materials, official `checkMaterialDelete` and `takeMaterialDeleteReturnItem`.

use std::collections::BTreeMap;
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::material_delete_info::{
    CountDownDelete, DateTimeDelete, DelayWeekCountDownDelete, DeleteInfo,
};
use open_shen_proto::game::{
    ActionReasonType, MaterialDeleteInfo, MaterialDeleteReturnNotify, MaterialDeleteReturnType,
    TakeMaterialDeleteReturnReq, TakeMaterialDeleteReturnRsp,
};
use open_shen_resources::{
    ExpireRule, LocalTime, MaterialDeleteRow, MaterialType, ResourcePack, RoundType,
};
use open_shen_types::{ItemCount, ItemId, UnixMillis};
use tracing::{debug, error};

use super::pay::{Cost, check_cost, pay};
use super::stacks::count;
use super::{ActionReason, check_grant, grant};
use crate::basic::daily::DailyRules;

const REASON: ActionReasonType = ActionReasonType::MATERIAL_DELETE_RETURN;
const WEEK_SECS: u32 = 604_800;
const HOUR_MS: i64 = 3_600_000;

/// Official `delete_time_num_map_` per expiring material: delete time in Unix seconds to count.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct MaterialDeletes(pub(crate) BTreeMap<ItemId, BTreeMap<u32, u32>>);

/// Official `MaterialDeleteReturnRecord`: what expired and what it returns, until taken.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct DeleteReturns {
    pub(crate) deleted: BTreeMap<ItemId, u32>,
    pub(crate) returns: BTreeMap<ItemId, u32>,
}

/// Runtime only: the timer set for the earliest delete time, official `next_check_*_time_`.
#[derive(Component, Clone, Copy, Debug)]
struct DeleteTimer {
    id: TimerId,
    at_s: u32,
}

/// Official `multiplyFloatToUInt`: the ratio rounded to 1/1000 first, then by `round`.
fn returns_for(row: &MaterialDeleteRow, count: u32) -> Vec<ItemCount> {
    let mut returns = Vec::with_capacity(row.returns.len());
    for &(item, ratio) in &row.returns {
        let count = multiply(row.round, ratio, count);
        if count > 0 {
            returns.push(ItemCount { item, count });
        }
    }

    returns
}

/// Float math as official: the per mille product in `f32`, divided as `f64`.
fn multiply(round: RoundType, ratio: f32, count: u32) -> u32 {
    let per_mille = (f64::from(ratio) * 1000.0).round() as i64;
    let total = f64::from(per_mille.saturating_mul(i64::from(count)) as f32) / 1000.0;
    let rounded = match round {
        RoundType::Floor => total.floor(),
        RoundType::Round => total.round(),
        RoundType::Ceil => total.ceil(),
    };
    rounded.clamp(0.0, f64::from(u32::MAX)) as u32
}

/// Official `tryAddDeleteCount`; a date time row records no batch, its whole stack goes at once.
pub(crate) fn record_batch(world: &mut World, player: Entity, item: ItemId, count: u32) {
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.item().material_deletes.get(item) else {
        return;
    };
    let now = now_s(world);
    let delete_at = match row.rule {
        ExpireRule::CountDown { secs } => now.saturating_add(secs),
        ExpireRule::DelayWeekCountDown { weeks, secs } => week_start_s(world)
            .saturating_add(WEEK_SECS.saturating_mul(weeks))
            .saturating_add(secs),
        ExpireRule::DateTime { .. } => return,
    };

    let mut entity = world.entity_mut(player);
    let mut deletes = entity.entry::<MaterialDeletes>().or_default().into_mut();
    let batch = deletes
        .0
        .entry(item)
        .or_default()
        .entry(delete_at)
        .or_default();
    *batch = batch.saturating_add(count);
}

/// Official `Material::subCount`: spends the earliest batches first, drops all with the stack.
pub(crate) fn take_batches(world: &mut World, player: Entity, item: ItemId, taken: u32) {
    let emptied = count(world, player, item) == 0;
    let Some(mut deletes) = world.get_mut::<MaterialDeletes>(player) else {
        return;
    };
    if emptied {
        deletes.0.remove(&item);
        return;
    }
    let Some(batches) = deletes.0.get_mut(&item) else {
        return;
    };

    let mut rest = taken;
    while rest > 0 {
        let Some(mut batch) = batches.first_entry() else {
            break;
        };
        let taken = rest.min(*batch.get());
        rest -= taken;
        *batch.get_mut() -= taken;
        if *batch.get() == 0 {
            batch.remove();
        }
    }
    if batches.is_empty() {
        deletes.0.remove(&item);
    }
}

/// Official `checkMaterialDelete`: removes every due unit of `items`, then moves the timer earlier.
pub(crate) fn check_material_delete(world: &mut World, player: Entity, items: &[ItemId]) {
    let data = world.resource::<GameData>().0.clone();
    let deletes = &data.item().material_deletes;
    if !items.iter().any(|&item| deletes.get(item).is_some()) {
        return;
    }

    let now = now_s(world);
    let mut due = Vec::new();
    let mut returns = Vec::new();
    for &item in items {
        let Some(row) = data.item().material_deletes.get(item) else {
            continue;
        };
        let count = due_count(world, player, row, now);
        if count > 0 {
            due.push(ItemCount { item, count });
            returns.extend(returns_for(row, count));
        }
    }

    if !due.is_empty() {
        match check_cost(world, player, &Cost(due.clone()), REASON) {
            Ok(token) => {
                owe(world, player, &due, &returns);
                pay(world, token);
                debug!("expired materials {due:?} removed, {returns:?} owed");
            }
            Err(retcode) => error!("expired materials {due:?} could not be removed: {retcode:?}"),
        }
    }

    reschedule(world, player, items, now);
}

/// Official `checkAllMaterialDelete`, over every row of the overlay.
pub(crate) fn check_all(world: &mut World, player: Entity) {
    let data = world.resource::<GameData>().0.clone();
    let items: Vec<ItemId> = data
        .item()
        .material_deletes
        .iter()
        .map(|row| row.item_id)
        .collect();
    check_material_delete(world, player, &items);
}

/// Official `takeMaterialDeleteReturnItem`; seed returns are never granted, as official.
fn take_returns(world: &mut World, player: Entity, kind: MaterialDeleteReturnType) {
    check_all(world, player);
    let Some(owed) = world.get::<DeleteReturns>(player).cloned() else {
        return;
    };

    let data = world.resource::<GameData>().0.clone();
    let deleted: BTreeMap<ItemId, u32> = owed
        .deleted
        .into_iter()
        .filter(|&(item, _)| return_type(&data, item) == kind)
        .collect();
    let returns = match kind {
        MaterialDeleteReturnType::BAG => owed.returns,
        _ => BTreeMap::new(),
    };
    if deleted.is_empty() && returns.is_empty() {
        return;
    }

    let lines: Vec<ItemCount> = returns
        .iter()
        .map(|(&item, &count)| ItemCount { item, count })
        .collect();
    let reason = ActionReason {
        is_show_check_add_item_exceed_limit_notify: false,
        ..ActionReason::new(REASON)
    };
    if !lines.is_empty()
        && let Err(retcode) = check_grant(world, player, &lines, reason)
    {
        debug!("delete returns {lines:?} kept owed: {retcode:?}");
        return;
    }

    // Cleared before the grant: its own expiry check can owe into this record.
    if let Some(mut owed) = world.get_mut::<DeleteReturns>(player) {
        owed.deleted.retain(|item, _| !deleted.contains_key(item));
        owed.returns.retain(|item, _| !returns.contains_key(item));
    }
    if !lines.is_empty() {
        grant(world, player, &lines, reason);
    }

    let notify = MaterialDeleteReturnNotify {
        r#type: kind,
        delete_material_map: deleted
            .iter()
            .map(|(item, &count)| (item.0, count))
            .collect(),
        return_item_map: returns
            .iter()
            .map(|(item, &count)| (item.0, count))
            .collect(),
        ..MaterialDeleteReturnNotify::default()
    };
    if let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) {
        send(world, Recipient::Player(uid), notify);
    }
}

/// Official `onTakeMaterialDeleteReturnReq` answers 0 whatever happens.
pub fn on_take_material_delete_return(
    world: &mut World,
    ctx: &HandlerCtx,
    req: TakeMaterialDeleteReturnReq,
) -> TakeMaterialDeleteReturnRsp {
    take_returns(world, ctx.player, req.r#type);
    TakeMaterialDeleteReturnRsp::default()
}

/// Official `Material::toClient`'s delete part; `None` for a material without a row.
pub(crate) fn delete_info(
    world: &World,
    player: Entity,
    item: ItemId,
) -> Option<MaterialDeleteInfo> {
    let data = world.resource::<GameData>().0.clone();
    let row = data.item().material_deletes.get(item)?;
    let batches = || {
        let deletes = world.get::<MaterialDeletes>(player);
        let batches = deletes.and_then(|deletes| deletes.0.get(&item));
        batches.cloned().unwrap_or_default()
    };
    let info = match row.rule {
        ExpireRule::CountDown { secs } => DeleteInfo::CountDownDelete(CountDownDelete {
            delete_time_num_map: batches(),
            config_count_down_time: secs,
            ..CountDownDelete::default()
        }),
        ExpireRule::DelayWeekCountDown { weeks, secs } => {
            DeleteInfo::DelayWeekCountDownDelete(DelayWeekCountDownDelete {
                delete_time_num_map: batches(),
                config_delay_week: weeks,
                config_count_down_time: secs,
                ..DelayWeekCountDownDelete::default()
            })
        }
        ExpireRule::DateTime { at } => DeleteInfo::DateDelete(DateTimeDelete {
            delete_time: date_time_s(world, at),
            ..DateTimeDelete::default()
        }),
    };

    Some(MaterialDeleteInfo {
        has_delete_config: true,
        delete_info: Some(info),
        ..MaterialDeleteInfo::default()
    })
}

/// Official `getDeleteReturn`'s count: the due batches, or the whole stack past a date time.
fn due_count(world: &World, player: Entity, row: &MaterialDeleteRow, now: u32) -> u32 {
    let held = count(world, player, row.item_id);
    let due = match row.rule {
        ExpireRule::DateTime { at } if now >= date_time_s(world, at) => held,
        ExpireRule::DateTime { .. } => 0,
        _ => {
            let deletes = world.get::<MaterialDeletes>(player);
            let batches = deletes.and_then(|deletes| deletes.0.get(&row.item_id));
            let due = batches
                .into_iter()
                .flat_map(|batches| batches.range(..=now));
            due.fold(0u32, |sum, (_, &count)| sum.saturating_add(count))
        }
    };

    due.min(held)
}

/// Official `getNextDeleteTime`: the first batch, or the date time; `None` for no stack.
fn next_delete_s(world: &World, player: Entity, row: &MaterialDeleteRow) -> Option<u32> {
    if count(world, player, row.item_id) == 0 {
        return None;
    }
    match row.rule {
        ExpireRule::DateTime { at } => Some(date_time_s(world, at)),
        _ => {
            let deletes = world.get::<MaterialDeletes>(player)?;
            let batches = deletes.0.get(&row.item_id)?;
            batches.keys().next().copied()
        }
    }
}

fn owe(world: &mut World, player: Entity, due: &[ItemCount], returns: &[ItemCount]) {
    let mut entity = world.entity_mut(player);
    let mut owed = entity.entry::<DeleteReturns>().or_default().into_mut();
    for line in due {
        let deleted = owed.deleted.entry(line.item).or_default();
        *deleted = deleted.saturating_add(line.count);
    }
    for line in returns {
        let returned = owed.returns.entry(line.item).or_default();
        *returned = returned.saturating_add(line.count);
    }
}

/// Moves the timer only earlier, as official; a stack already due blocks it until the next check.
fn reschedule(world: &mut World, player: Entity, items: &[ItemId], now: u32) {
    let data = world.resource::<GameData>().0.clone();
    let rows = items
        .iter()
        .filter_map(|&item| data.item().material_deletes.get(item));
    let Some(next) = rows
        .filter_map(|row| next_delete_s(world, player, row))
        .min()
    else {
        return;
    };
    if next <= now {
        return;
    }
    if let Some(timer) = world.get::<DeleteTimer>(player).copied() {
        if timer.at_s <= next {
            return;
        }
        cancel(world, timer.id);
    }

    let spec = TimerSpec {
        clock: Clock::Wall,
        delay: Duration::from_secs(u64::from(next - now)),
        repeat: Repeat::Once,
        owner: player,
        callback: on_timer,
        payload: 0,
    };
    match schedule(world, spec) {
        Ok(id) => {
            world
                .entity_mut(player)
                .insert(DeleteTimer { id, at_s: next });
        }
        Err(error) => error!("material delete timer for {player} not scheduled: {error}"),
    }
}

/// Official `onCheckMaterialDeleteTimer`.
fn on_timer(world: &mut World, fired: Fired) {
    let player = fired.owner;
    world.entity_mut(player).remove::<DeleteTimer>();
    check_all(world, player);
}

/// Official `getMaterialDeleteReturnType`.
fn return_type(data: &ResourcePack, item: ItemId) -> MaterialDeleteReturnType {
    let material = data.item().materials.get(item);
    if material.is_some_and(|row| row.material_type == MaterialType::HomeSeed) {
        MaterialDeleteReturnType::SEED
    } else {
        MaterialDeleteReturnType::BAG
    }
}

fn now_s(world: &World) -> u32 {
    secs(world.resource::<WallClock>().now())
}

/// Official `getWeekTime`: Monday at the daily reset, server local time.
fn week_start_s(world: &World) -> u32 {
    let rules = *world.resource::<DailyRules>();
    let reset_ms = i64::from(rules.reset_hour) * HOUR_MS;
    let now = world.resource::<WallClock>().now();
    let monday = rules.timezone.monday(now, reset_ms);

    secs(rules.timezone.day_start(monday, reset_ms))
}

fn date_time_s(world: &World, at: LocalTime) -> u32 {
    let rules = world.resource::<DailyRules>();
    secs(at.in_zone(rules.timezone))
}

/// Official delete times are `u32` seconds; past 2106 they hold at the top.
fn secs(at: UnixMillis) -> u32 {
    u32::try_from(at.as_secs()).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::material_delete_info::{
        CountDownDelete, DateTimeDelete, DeleteInfo,
    };
    use open_shen_proto::game::{ActionReasonType, MaterialDeleteReturnNotify};
    use open_shen_resources::ExpireRule;

    use super::*;
    use crate::basic::daily::DailyRules;
    use crate::basic::testing::{
        DATED, DATED_AT, EXPIRING, EXPIRING_SEED, Harness, NOW, ORE, WEEKLY,
    };
    use crate::item::{Cost, check_cost, count, grant, pay};

    const MORA: ItemId = ItemId(202);
    const REASON: ActionReasonType = ActionReasonType::QUEST_REWARD;

    fn give(harness: &mut Harness, item: ItemId, count: u32) {
        let player = harness.player;
        grant(
            &mut harness.world,
            player,
            &[ItemCount { item, count }],
            REASON.into(),
        );
        harness.settle();
        harness.sent();
    }

    fn spend(harness: &mut Harness, item: ItemId, count: u32) {
        let player = harness.player;
        let cost = Cost(vec![ItemCount { item, count }]);
        let token = check_cost(&harness.world, player, &cost, REASON).unwrap();
        pay(&mut harness.world, token);
        harness.settle();
        harness.sent();
    }

    fn batches(harness: &Harness, item: ItemId) -> BTreeMap<u32, u32> {
        let deletes = harness.world.get::<MaterialDeletes>(harness.player);
        deletes
            .and_then(|deletes| deletes.0.get(&item).cloned())
            .unwrap_or_default()
    }

    fn owed(harness: &Harness) -> DeleteReturns {
        let returns = harness.world.get::<DeleteReturns>(harness.player);
        returns.cloned().unwrap_or_default()
    }

    /// Moves the wall clock and fires what came due, as the runtime does.
    fn advance(harness: &mut Harness, by: Duration) {
        let now = harness.world.resource::<WallClock>().now();
        harness.set_now(now.saturating_add(by));
        fire_due(&mut harness.world, &mut |_| {});
        harness.settle();
    }

    fn secs(at: UnixMillis) -> u32 {
        u32::try_from(at.as_secs()).unwrap()
    }

    fn row(item: ItemId, rule: ExpireRule, round: RoundType) -> MaterialDeleteRow {
        MaterialDeleteRow {
            item_id: item,
            rule,
            returns: vec![(MORA, 1.5), (ORE, 0.1)],
            round,
        }
    }

    #[test]
    fn returns_round_by_the_round_type_on_the_whole_count() {
        let rule = ExpireRule::CountDown { secs: 60 };
        let floor = returns_for(&row(EXPIRING, rule, RoundType::Floor), 3);
        let round = returns_for(&row(EXPIRING, rule, RoundType::Round), 3);
        let ceil = returns_for(&row(EXPIRING, rule, RoundType::Ceil), 3);

        let line = |item, count| ItemCount { item, count };
        assert_eq!(floor, [line(MORA, 4)]);
        assert_eq!(round, [line(MORA, 5)]);
        assert_eq!(ceil, [line(MORA, 5), line(ORE, 1)]);
    }

    #[test]
    fn a_count_down_batch_expires_its_seconds_after_it_was_obtained() {
        let mut harness = Harness::spawned();
        give(&mut harness, EXPIRING, 3);
        assert_eq!(
            batches(&harness, EXPIRING),
            BTreeMap::from([(secs(NOW) + 60, 3)])
        );
        let mora = count(&harness.world, harness.player, MORA);

        advance(&mut harness, Duration::from_secs(59));
        assert_eq!(count(&harness.world, harness.player, EXPIRING), 3);
        advance(&mut harness, Duration::from_secs(1));

        assert_eq!(count(&harness.world, harness.player, EXPIRING), 0);
        assert!(batches(&harness, EXPIRING).is_empty());
        let expected = DeleteReturns {
            deleted: BTreeMap::from([(EXPIRING, 3)]),
            returns: BTreeMap::from([(MORA, 4)]),
        };
        assert_eq!(owed(&harness), expected);
        assert_eq!(count(&harness.world, harness.player, MORA), mora);
    }

    #[test]
    fn a_delay_week_batch_expires_in_the_later_week() {
        let mut harness = Harness::spawned();
        give(&mut harness, WEEKLY, 2);

        // `NOW` is Wednesday 2026-11-18 12:00 UTC; the next Monday's 04:00 reset, plus an hour.
        let due = 1_795_410_000;
        assert_eq!(batches(&harness, WEEKLY), BTreeMap::from([(due, 2)]));
    }

    #[test]
    fn a_date_time_material_expires_all_at_once() {
        let mut harness = Harness::spawned();
        give(&mut harness, DATED, 4);
        assert!(batches(&harness, DATED).is_empty());

        let rules = *harness.world.resource::<DailyRules>();
        let at = DATED_AT.in_zone(rules.timezone);
        advance(&mut harness, at.saturating_since(NOW));

        assert_eq!(count(&harness.world, harness.player, DATED), 0);
        assert_eq!(owed(&harness).deleted, BTreeMap::from([(DATED, 4)]));
    }

    #[test]
    fn spending_takes_the_earliest_batch_first() {
        let mut harness = Harness::spawned();
        give(&mut harness, EXPIRING, 2);
        harness.set_now(NOW.saturating_add(Duration::from_secs(10)));
        give(&mut harness, EXPIRING, 3);

        spend(&mut harness, EXPIRING, 3);

        assert_eq!(
            batches(&harness, EXPIRING),
            BTreeMap::from([(secs(NOW) + 70, 2)])
        );
    }

    #[test]
    fn paying_the_whole_stack_drops_batches_it_did_not_cover() {
        let mut harness = Harness::spawned();
        give(&mut harness, EXPIRING, 2);
        let player = harness.player;
        let mut deletes = harness.world.get_mut::<MaterialDeletes>(player).unwrap();
        deletes
            .0
            .get_mut(&EXPIRING)
            .unwrap()
            .insert(secs(NOW) + 30, 1);

        spend(&mut harness, EXPIRING, 2);
        assert!(batches(&harness, EXPIRING).is_empty());
        harness.set_now(NOW.saturating_add(Duration::from_secs(45)));
        give(&mut harness, EXPIRING, 1);

        assert_eq!(count(&harness.world, player, EXPIRING), 1);
        assert_eq!(owed(&harness), DeleteReturns::default());
    }

    #[test]
    fn a_saturated_stack_records_only_what_it_kept() {
        let mut harness = Harness::spawned();
        give(&mut harness, EXPIRING, u32::MAX - 1);
        harness.set_now(NOW.saturating_add(Duration::from_secs(1)));
        give(&mut harness, EXPIRING, 5);

        let expected = BTreeMap::from([(secs(NOW) + 60, u32::MAX - 1), (secs(NOW) + 61, 1)]);
        assert_eq!(batches(&harness, EXPIRING), expected);
    }

    #[test]
    fn taking_returns_grants_only_the_requested_type() {
        let mut harness = Harness::spawned();
        give(&mut harness, EXPIRING, 3);
        give(&mut harness, EXPIRING_SEED, 1);
        advance(&mut harness, Duration::from_secs(60));
        harness.sent();
        let mora = count(&harness.world, harness.player, MORA);

        let ctx = harness.ctx();
        let seed = TakeMaterialDeleteReturnReq {
            r#type: MaterialDeleteReturnType::SEED,
            ..TakeMaterialDeleteReturnReq::default()
        };
        let rsp = on_take_material_delete_return(&mut harness.world, &ctx, seed);
        harness.settle();

        assert_eq!(rsp.retcode, 0);
        let notifies = sent_returns(&mut harness);
        let expected = MaterialDeleteReturnNotify {
            delete_material_map: BTreeMap::from([(EXPIRING_SEED.0, 1)]),
            r#type: MaterialDeleteReturnType::SEED,
            ..MaterialDeleteReturnNotify::default()
        };
        assert_eq!(notifies, [expected]);
        assert_eq!(count(&harness.world, harness.player, MORA), mora);

        take_returns(
            &mut harness.world,
            harness.player,
            MaterialDeleteReturnType::BAG,
        );
        harness.settle();

        let expected = MaterialDeleteReturnNotify {
            delete_material_map: BTreeMap::from([(EXPIRING.0, 3)]),
            return_item_map: BTreeMap::from([(MORA.0, 4)]),
            r#type: MaterialDeleteReturnType::BAG,
            ..MaterialDeleteReturnNotify::default()
        };
        assert_eq!(sent_returns(&mut harness), [expected]);
        assert_eq!(count(&harness.world, harness.player, MORA), mora + 4);
        assert_eq!(owed(&harness), DeleteReturns::default());

        take_returns(
            &mut harness.world,
            harness.player,
            MaterialDeleteReturnType::BAG,
        );
        harness.settle();
        assert!(sent_returns(&mut harness).is_empty());
    }

    #[test]
    fn returns_that_do_not_fit_stay_owed_with_their_deletions() {
        let mut harness = Harness::spawned();
        give(&mut harness, EXPIRING, 3);
        advance(&mut harness, Duration::from_secs(60));
        give(&mut harness, MORA, u32::MAX);
        let before = owed(&harness);

        let player = harness.player;
        take_returns(&mut harness.world, player, MaterialDeleteReturnType::BAG);
        harness.settle();

        assert_eq!(owed(&harness), before);
        assert!(sent_returns(&mut harness).is_empty());
    }

    #[test]
    fn a_relog_after_the_delete_time_expires_on_spawn() {
        let mut harness = Harness::spawned();
        give(&mut harness, EXPIRING, 3);
        let envelope = harness.snapshot();

        let later = NOW.saturating_add(Duration::from_secs(120));
        let mut relogged = Harness::restored(&envelope, later, false);
        relogged.login();

        assert_eq!(count(&relogged.world, relogged.player, EXPIRING), 0);
        assert_eq!(owed(&relogged).deleted, BTreeMap::from([(EXPIRING, 3)]));
        let envelope = relogged.snapshot();
        let restored = Harness::restored(&envelope, later, false);
        assert_eq!(owed(&restored), owed(&relogged));
    }

    #[test]
    fn the_bag_shows_each_batch_and_the_row_s_config() {
        let mut harness = Harness::spawned();
        give(&mut harness, EXPIRING, 3);
        give(&mut harness, DATED, 1);
        let player = harness.player;

        let count_down = delete_info(&harness.world, player, EXPIRING).unwrap();
        let dated = delete_info(&harness.world, player, DATED).unwrap();

        let expected = DeleteInfo::CountDownDelete(CountDownDelete {
            delete_time_num_map: BTreeMap::from([(secs(NOW) + 60, 3)]),
            config_count_down_time: 60,
            ..CountDownDelete::default()
        });
        assert!(count_down.has_delete_config);
        assert_eq!(count_down.delete_info, Some(expected));
        let rules = *harness.world.resource::<DailyRules>();
        let delete_time = secs(DATED_AT.in_zone(rules.timezone));
        let expected = DeleteInfo::DateDelete(DateTimeDelete {
            delete_time,
            ..DateTimeDelete::default()
        });
        assert_eq!(dated.delete_info, Some(expected));
        assert_eq!(delete_info(&harness.world, player, ORE), None);
    }

    fn sent_returns(harness: &mut Harness) -> Vec<MaterialDeleteReturnNotify> {
        let sent = harness.sent().into_iter();
        sent.filter_map(|packet| MaterialDeleteReturnNotify::try_from(packet).ok())
            .collect()
    }
}
