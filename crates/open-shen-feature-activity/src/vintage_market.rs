//! Official `VintageActivity`'s market: bargains, coins, deliveries, npc events and dividends.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
use open_shen_player_core::item::{self, ActionReason, Cost};
use open_shen_player_quest::event::{BargainFinished, ParentQuestStateChanged, TalkFinished};
use open_shen_player_quest::state::ParentQuestState;
use open_shen_player_watcher::{self as watcher, Step, WatcherConfig};
use open_shen_proto::game::{
    ActionReasonType, ItemParam, Retcode, VintageMarketDealInfo, VintageMarketDeliverItemReq,
    VintageMarketDeliverItemRsp, VintageMarketInfo, VintageMarketTraderInfo,
};
use open_shen_resources::{
    ActivityCondItem, NewActivityType, ResourcePack, WatcherTriggerType, reward,
};
use open_shen_types::{ItemCount, ItemId, ItemLimitType, Uid};
use tracing::{debug, warn};

use crate::cond::{Notify, update_record_conds};
use crate::dungeon_context::opening_of_type;
use crate::ids::ActivityId;
use crate::info::{send_coin_info, send_info};
use crate::proto::{VintageBargainBin, VintageDetailBin, VintageDividendBin};
use crate::record::{Activities, read_detail, write_detail};
use crate::vintage_store::{self, check_market, open_market};

/// Official `ITEM_VIRTUAL_VINTAGE_POPULARITY` and market coins A, B and C, never in the bag.
const POPULARITY: u32 = 147;
pub(crate) const COIN_A: u32 = 148;
pub(crate) const COIN_B: u32 = 149;
pub(crate) const COIN_C: u32 = 150;
const COINS: [u32; 4] = [POPULARITY, COIN_A, COIN_B, COIN_C];
/// Official `VintageMarketDividendResult`.
const DIVIDEND_OVER_LIMIT: u32 = 1;
const DIVIDEND_STORE_FINISHED: u32 = 2;
const DIVIDEND_PAID: u32 = 3;

/// Official `sendDividendByOfflineOp`: the helper's share, an offline op the game seam delivers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SendVintageDividend {
    pub from: Uid,
    pub to: Uid,
    pub schedule_id: u32,
    /// Official `max_length`: the const row's `helpRewardCountLimit`.
    pub max_length: u32,
}

impl Intent for SendVintageDividend {}

/// Official `onBargainFinishEvent`: a win prices the quest item left, a loss the fail coin.
pub(crate) fn on_bargain_finished(world: &mut World, event: &BargainFinished) {
    let Some((player, activity)) = opening_vintage(world, event.uid) else {
        return;
    };
    let bargain_id = event.bargain_id;
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.activity().vintage_bargains.get(bargain_id) else {
        return;
    };

    let mut detail = read_detail::<VintageDetailBin>(world, player, activity).unwrap_or_default();
    if detail.bargains.contains_key(&bargain_id) {
        debug!("vintage bargain {bargain_id} finished again, its first price stands");
        return;
    }

    let price = if event.succeeded {
        item::count(world, player, row.quest_item_id)
    } else {
        row.fail_coin_num
    };
    let bargain = VintageBargainBin {
        price,
        ..VintageBargainBin::default()
    };
    detail.bargains.insert(bargain_id, bargain);
    write_detail(world, player, activity, &detail);
}

/// Official `onFinishParentQuestEvent`: the bargain's coin, once, after the bargain finished.
pub(crate) fn on_parent_quest(world: &mut World, event: &ParentQuestStateChanged) {
    if event.state != ParentQuestState::Finished {
        return;
    }
    let Some((player, activity)) = opening_vintage(world, event.uid) else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let mut rows = data.activity().vintage_bargains.iter();
    let Some(row) = rows.find(|row| row.quest_id == event.main_id) else {
        return;
    };
    let bargain_id = row.bargain_id;

    let mut detail = read_detail::<VintageDetailBin>(world, player, activity).unwrap_or_default();
    let Some(bargain) = detail.bargains.get_mut(&bargain_id) else {
        debug!("vintage bargain {bargain_id} has not finished, nothing paid");
        return;
    };
    if bargain.rewarded {
        debug!("vintage bargain {bargain_id} was paid already");
        return;
    }

    let coin = detail.coins.entry(COIN_A).or_default();
    let Some(total) = coin.checked_add(bargain.price) else {
        warn!("vintage bargain {bargain_id} refused, coin A would overflow");
        return;
    };
    *coin = total;
    bargain.rewarded = true;
    write_detail(world, player, activity, &detail);

    report_coin_a(world, player, total);
    update_record_conds(world, player, activity, Notify::Send);
    send_info(world, player, activity);
    send_coin_info(world, player, activity);
}

/// Official `checkAddVirtualItem` for items 147 to 150, run by player-core's `check_grant`.
pub(crate) fn check_coins(
    world: &World,
    player: Entity,
    item: ItemId,
    count: u32,
) -> Result<(), Retcode> {
    let activity = crate::vintage::opening_vintage(world, player).ok_or(Retcode::ACTIVITY_CLOSE)?;
    let held = coins(world, player, activity).get(&item.0).copied();
    if held.unwrap_or(0).checked_add(count).is_none() {
        return Err(Retcode::FAIL);
    }

    Ok(())
}

/// Official `addVirtualItem`'s coins; a grant nobody checked drops what `check_coins` refuses.
pub(crate) fn on_player_event(world: &mut World, event: &PlayerEvent) {
    let PlayerEventKind::ItemsObtained { items, .. } = &event.kind else {
        return;
    };
    let mut gained: BTreeMap<u32, u32> = BTreeMap::new();
    for item in items.iter().filter(|item| COINS.contains(&item.item_id.0)) {
        let count = gained.entry(item.item_id.0).or_default();
        *count = count.saturating_add(item.count);
    }
    if gained.is_empty() {
        return;
    }
    let player = event.player;
    let Some(activity) = crate::vintage::opening_vintage(world, player) else {
        debug!("vintage coins {gained:?} lost: no vintage is open");
        return;
    };

    let mut detail = read_detail::<VintageDetailBin>(world, player, activity).unwrap_or_default();
    for (&id, &count) in &gained {
        let coin = detail.coins.entry(id).or_default();
        match coin.checked_add(count) {
            Some(total) => *coin = total,
            None => warn!("{count} of vintage coin {id} refused, the coin would overflow"),
        }
    }
    write_detail(world, player, activity, &detail);

    if gained.contains_key(&COIN_A) {
        report_coin_a(world, player, detail.coins[&COIN_A]);
    }
    update_record_conds(world, player, activity, Notify::Send);
    send_info(world, player, activity);
    send_coin_info(world, player, activity);
}

/// Official `VintageMarketCoinAChangeEvent`, raised on every coin A change.
pub(crate) fn report_coin_a(world: &mut World, player: Entity, total: u32) {
    let kind = WatcherTriggerType::VintageMarketCoinA;
    watcher::report_with(world, player, kind, &total, coin_a_step);
}

pub(crate) fn on_deliver(
    world: &mut World,
    ctx: &HandlerCtx,
    req: VintageMarketDeliverItemReq,
) -> VintageMarketDeliverItemRsp {
    let outcome = deliver(world, ctx.player, req.trader_id, &req.deliver_item_list);

    VintageMarketDeliverItemRsp {
        retcode: outcome.err().unwrap_or(Retcode::SUCC).0,
        ..VintageMarketDeliverItemRsp::default()
    }
}

/// Official `marketDeliverItem`: each item once, within what the trader still asks and held.
fn deliver(
    world: &mut World,
    player: Entity,
    trader_id: u32,
    items: &[ItemParam],
) -> Result<(), Retcode> {
    let (activity, mut detail) = open_market(world, player, check_market)?;
    let data = world.resource::<GameData>().0.clone();
    let demands = trader_demands(&data, trader_id);
    if demands.is_empty() || items.len() > demands.len() {
        return Err(Retcode::FAIL);
    }

    let market = detail.market.get_or_insert_default();
    let delivered = market.deliveries.entry(trader_id).or_default();
    let mut lines = Vec::with_capacity(items.len());
    let mut coin: u32 = 0;
    for param in items {
        let &(num, price) = demands.get(&param.item_id).ok_or(Retcode::FAIL)?;
        let done = delivered.items.get(&param.item_id).copied().unwrap_or(0);
        let named = lines
            .iter()
            .any(|line: &ItemCount| line.item.0 == param.item_id);
        if named || param.count == 0 || param.count.saturating_add(done) > num {
            return Err(Retcode::FAIL);
        }
        lines.push(ItemCount {
            item: ItemId(param.item_id),
            count: param.count,
        });
        coin = coin.saturating_add(param.count.saturating_mul(price));
    }
    let cost = Cost(lines.clone());
    let token = item::check_cost(world, player, &cost, ActionReasonType::VINTAGE_MARKET_DEAL)?;
    let held = detail.coins.get(&COIN_A).copied().unwrap_or(0);
    let total = held.checked_add(coin).ok_or(Retcode::FAIL)?;

    item::pay(world, token);
    for line in &lines {
        let count = delivered.items.entry(line.item.0).or_default();
        *count = count.saturating_add(line.count);
    }
    detail.coins.insert(COIN_A, total);
    write_detail(world, player, activity, &detail);

    report_coin_a(world, player, total);
    update_record_conds(world, player, activity, Notify::Send);
    send_info(world, player, activity);
    send_coin_info(world, player, activity);

    Ok(())
}

/// Official `trader_item_info_map`: by item, what the trader asks and its coin A price.
fn trader_demands(data: &ResourcePack, trader_id: u32) -> BTreeMap<u32, (u32, u32)> {
    let mut demands = BTreeMap::new();
    for deal in data.activity().vintage_deals.iter() {
        let asked = deal
            .trader_config
            .iter()
            .filter(|demand| demand.id == trader_id);
        for demand in asked {
            demands.insert(deal.item_id.0, (demand.num, demand.price));
        }
    }

    demands
}

/// Official `onCompleteTalkEvent`: an open npc event's branch talk pays it and unlocks strategies.
pub(crate) fn on_talk_finished(world: &mut World, event: &TalkFinished) {
    let Some((player, activity)) = opening_vintage(world, event.uid) else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().vintage_market;
    let Some((event_id, reward_id)) = tables.talk_event(event.talk_id) else {
        return;
    };
    let Some(row) = tables.npc_events.get(event_id) else {
        return;
    };

    let mut detail = read_detail::<VintageDetailBin>(world, player, activity).unwrap_or_default();
    let market = detail.market.get_or_insert_default();
    let round = market.round;
    let Some(npc) = market.npc_events.get_mut(&event_id) else {
        debug!(
            "vintage npc event {event_id} is not open, talk {} pays nothing",
            event.talk_id
        );
        return;
    };
    if round > npc.last_round || npc.finished {
        debug!("vintage npc event {event_id} is over or finished, nothing paid");
        return;
    }
    npc.finished = true;
    let mut unlocked: BTreeSet<u32> = market.unlocked_strategies.iter().copied().collect();
    unlocked.extend(&row.reward_skill_list);
    market.unlocked_strategies = unlocked.into_iter().collect();
    write_detail(world, player, activity, &detail);

    match reward::items(&data, reward_id) {
        Ok(items) => {
            let reason = ActionReason::limited(
                ActionReasonType::VINTAGE_STORE_NPC_EVENT,
                ItemLimitType::ACTIVITY_VINTAGE,
            );
            if item::check_and_record_reward(world, player, reward_id, reason.item_limit) {
                item::grant(world, player, &items, reason);
            }
        }
        Err(error) => warn!("vintage npc event {event_id} paid nothing: {error}"),
    }
    // Official also sends `VintageMarketNpcEventFinishNotify`, which base gives no command.
    send_info(world, player, activity);
}

/// Official `sendDividendByOfflineOp`, for the helper of a settle.
pub(crate) fn send_dividend(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    to: Uid,
    max_length: u32,
) {
    let Some(from) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };
    let record = world
        .get::<Activities>(player)
        .and_then(|records| records.get(activity));
    let Some(schedule_id) = record.map(|record| record.schedule_id.0) else {
        return;
    };

    let dividend = SendVintageDividend {
        from,
        to,
        schedule_id,
        max_length,
    };
    request(world, dividend);
}

/// Official `onOfflineOpExec`: a friend's settle with this player's help pays coin A, to a limit.
pub fn receive_dividend(world: &mut World, player: Entity, from: Uid, schedule_id: u32) {
    let Some(activity) = crate::vintage::opening_vintage(world, player) else {
        debug!("vintage dividend from {from} dropped: no vintage is open");
        return;
    };
    let record = world
        .get::<Activities>(player)
        .and_then(|records| records.get(activity));
    if record.map(|record| record.schedule_id.0) != Some(schedule_id) {
        debug!("vintage dividend from {from} dropped: schedule {schedule_id} is not open");
        return;
    }
    let data = world.resource::<GameData>().0.clone();
    let Some(consts) = data.activity().vintage_market.consts.get(activity.0) else {
        warn!("vintage {activity:?} has no market const row, dividend dropped");
        return;
    };
    let mut detail = read_detail::<VintageDetailBin>(world, player, activity).unwrap_or_default();
    if detail.is_content_closed {
        debug!("vintage dividend from {from} dropped: the content is closed");
        return;
    }

    let held = detail.coins.get(&COIN_A).copied().unwrap_or(0);
    let market = detail.market.get_or_insert_default();
    let id = market.dividend_id.saturating_add(1);
    if market.dividends.contains_key(&id) {
        return;
    }
    let mut paid = None;
    let result = if market.store_content_finished {
        DIVIDEND_STORE_FINISHED
    } else if market.dividend_reward_count < consts.help_reward_count_limit {
        let Some(total) = held.checked_add(consts.help_reward) else {
            warn!("vintage dividend from {from} dropped, coin A would overflow");
            return;
        };
        market.dividend_reward_count += 1;
        paid = Some(total);
        DIVIDEND_PAID
    } else {
        DIVIDEND_OVER_LIMIT
    };
    market.dividend_id = id;
    let dividend = VintageDividendBin {
        uid: from.0,
        result,
        ..VintageDividendBin::default()
    };
    market.dividends.insert(id, dividend);
    let limit = consts.help_display_count_limit as usize;
    while market.dividends.len() > limit {
        market.dividends.pop_first();
    }
    if let Some(total) = paid {
        detail.coins.insert(COIN_A, total);
    }
    write_detail(world, player, activity, &detail);

    if let Some(total) = paid {
        report_coin_a(world, player, total);
        // Official also sends `VintageMarketDividendFinishNotify`, which base gives no command.
        send_coin_info(world, player, activity);
    }
    update_record_conds(world, player, activity, Notify::Send);
    send_info(world, player, activity);
}

pub(crate) fn coins(world: &World, player: Entity, activity: ActivityId) -> BTreeMap<u32, u32> {
    let detail = read_detail::<VintageDetailBin>(world, player, activity);
    detail.map(|detail| detail.coins).unwrap_or_default()
}

/// Official `NEW_ACTIVITY_COND_VINTAGE_MARKET_COIN_A`: coin A at least `param[0]`.
pub(crate) fn coin_a_met(detail: &VintageDetailBin, item: &ActivityCondItem) -> bool {
    let least = item
        .params
        .first()
        .and_then(|param| param.trim().parse::<u32>().ok());
    let Some(least) = least else {
        return false;
    };

    least <= detail.coins.get(&COIN_A).copied().unwrap_or(0)
}

/// Official `marketToClient`; the 7.2 message keeps three of its fields.
pub(crate) fn market_info(data: &ResourcePack, detail: &VintageDetailBin) -> VintageMarketInfo {
    let market = detail.market.clone().unwrap_or_default();
    let mut traders: BTreeMap<u32, VintageMarketTraderInfo> = BTreeMap::new();
    for deal in data.activity().vintage_deals.iter() {
        for demand in &deal.trader_config {
            let trader = traders
                .entry(demand.id)
                .or_insert_with(|| VintageMarketTraderInfo {
                    trader_id: demand.id,
                    ..VintageMarketTraderInfo::default()
                });
            let delivered = market.deliveries.get(&demand.id);
            let delivered = delivered.and_then(|done| done.items.get(&deal.item_id.0));
            trader.available_item_list.push(ItemParam {
                item_id: deal.item_id.0,
                count: demand.num.saturating_sub(delivered.copied().unwrap_or(0)),
                ..ItemParam::default()
            });
        }
    }

    let bargains = detail.bargains.iter();
    let bargain_info_map = bargains.map(|(&id, bargain)| (id, bargain.rewarded));
    let round = market.round;
    let npcs = market.npc_events.iter();
    let open_npcs = npcs.filter(|(_, npc)| round <= npc.last_round && !npc.finished);
    let next_help = market.next_help_round;

    VintageMarketInfo {
        deal_info: Some(VintageMarketDealInfo {
            trader_item_info_map: traders,
            ..VintageMarketDealInfo::default()
        }),
        bargain_info_map: bargain_info_map.collect(),
        is_market_content_open: market.content_open,
        is_market_content_finish: market.content_finished,
        store_round: round,
        open_store_list: vintage_store::store_infos(&market),
        is_round_tips_view: market.round_tips_viewed,
        is_store_content_finish: market.store_content_finished,
        is_store_content_interrupt: market.store_content_interrupted,
        cur_env_event_list: market.env_events.keys().copied().collect(),
        cur_npc_event_list: open_npcs.map(|(&id, _)| id).collect(),
        unlock_strategy_list: market.unlocked_strategies.clone(),
        viewed_strategy_list: market.viewed_strategies.clone(),
        prev_coin_b_num: market.prev_coin_b,
        prev_coin_c_num: market.prev_coin_c,
        is_strategy_module_open: market.strategy_module_open,
        is_help_module_open: market.help_module_open,
        // Official's own reading: true once no cooldown is set or it has run out.
        is_help_in_cd: next_help == 0 || next_help <= round,
        store_round_income_list: market.round_incomes.clone(),
        help_skill_id: market.help_skill,
        dividend_reward_count: market.dividend_reward_count,
        next_can_use_help_round: next_help,
        ..VintageMarketInfo::default()
    }
}

fn opening_vintage(world: &World, uid: Uid) -> Option<(Entity, ActivityId)> {
    let player = world.resource::<PlayerIndex>().get(uid)?;
    let (activity, _) = opening_of_type(world, player, NewActivityType::Vintage)?;

    Some((player, activity))
}

/// Official `VintageMarketCoinAWatcher`: `param[0]` the least coin A total.
fn coin_a_step(config: &WatcherConfig, total: &u32) -> Option<Step> {
    let least = config.param(0)?;
    (*total >= least).then_some(Step::Add(1))
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::item::ActionReason;
    use open_shen_proto::game::{ActionReasonType, ActivityCoinInfoNotify, ItemParam};
    use open_shen_types::{ItemCount, MainQuestId};

    use super::*;
    use crate::info::activity_info;
    use crate::proto::VintageNpcEventBin;
    use crate::record::{CondState, read_detail};
    use crate::testing::*;
    use crate::vintage_store::VintageExec;
    use crate::vintage_store::tests::{
        HELPER, NPC_EVENT, NPC_TALK, TRADER, coin, edit, exec, market, opened, store_pack,
    };

    fn hold(harness: &mut Harness, count: u32) {
        let items = [ItemCount {
            item: MARKET_QUEST_ITEM,
            count,
        }];
        let reason = ActionReason::new(ActionReasonType::GM);

        item::grant(&mut harness.world, harness.player, &items, reason);
        harness.settle();
        harness.sent();
    }

    fn finish_bargain(harness: &mut Harness, bargain_id: u32, succeeded: bool) {
        let event = BargainFinished {
            uid: UID,
            bargain_id,
            succeeded,
        };

        emit(&mut harness.world, event);
        harness.settle();
    }

    fn finish_quest(harness: &mut Harness, main_id: MainQuestId) {
        let event = ParentQuestStateChanged {
            uid: UID,
            main_id,
            state: ParentQuestState::Finished,
        };

        emit(&mut harness.world, event);
        harness.settle();
    }

    fn detail(harness: &Harness) -> VintageDetailBin {
        let detail = read_detail(&harness.world, harness.player, ActivityId(VINTAGE));
        detail.unwrap_or_default()
    }

    fn coin_a(harness: &Harness) -> u32 {
        detail(harness).coins.get(&COIN_A).copied().unwrap_or(0)
    }

    /// The vintage open, `held` quest items in the bag, the bargain finished, its quest finished.
    fn paid(succeeded: bool, held: u32) -> Harness {
        let mut harness = Harness::open(VINTAGE);
        hold(&mut harness, held);
        finish_bargain(&mut harness, MARKET_BARGAIN, succeeded);
        finish_quest(&mut harness, MARKET_QUEST);

        harness
    }

    #[test]
    fn a_won_bargain_pays_its_leftover_coin_when_its_parent_quest_finishes() {
        let mut harness = Harness::open(VINTAGE);
        hold(&mut harness, 4_200);
        finish_bargain(&mut harness, MARKET_BARGAIN, true);
        let recorded = detail(&harness).bargains[&MARKET_BARGAIN].clone();
        assert_eq!(
            (recorded.price, recorded.rewarded, coin_a(&harness)),
            (4_200, false, 0)
        );

        finish_quest(&mut harness, MARKET_QUEST);

        let coins = BTreeMap::from([(COIN_A, 4_200)]);
        let notifies: Vec<ActivityCoinInfoNotify> = harness.sent_of();
        let notify = &notifies[0];
        assert_eq!((notify.activity_id, notify.schedule_id), (VINTAGE, 1));
        assert_eq!(notify.activity_coin_map, coins);

        harness.relog();
        assert!(detail(&harness).bargains[&MARKET_BARGAIN].rewarded);
        let info = activity_info(&harness.world, harness.player, ActivityId(VINTAGE));
        assert_eq!(info.unwrap().activity_coin_map, coins);
    }

    #[test]
    fn a_lost_bargain_pays_its_fail_coin() {
        let harness = paid(false, 4_200);

        assert_eq!(coin_a(&harness), MARKET_FAIL_COIN);
    }

    #[test]
    fn a_parent_quest_pays_only_a_recorded_bargain_and_only_once() {
        let mut harness = Harness::open(VINTAGE);
        finish_quest(&mut harness, MARKET_QUEST);
        assert_eq!(coin_a(&harness), 0);
        assert!(harness.sent_of::<ActivityCoinInfoNotify>().is_empty());

        finish_bargain(&mut harness, MARKET_BARGAIN, false);
        finish_quest(&mut harness, MARKET_QUEST);
        finish_quest(&mut harness, MARKET_QUEST);

        assert_eq!(coin_a(&harness), MARKET_FAIL_COIN);
        assert_eq!(harness.sent_of::<ActivityCoinInfoNotify>().len(), 1);
    }

    #[test]
    fn a_bargain_finished_twice_keeps_its_first_price() {
        let mut harness = Harness::open(VINTAGE);
        finish_bargain(&mut harness, MARKET_BARGAIN, false);
        hold(&mut harness, 9_000);

        finish_bargain(&mut harness, MARKET_BARGAIN, true);

        let price = detail(&harness).bargains[&MARKET_BARGAIN].price;
        assert_eq!(price, MARKET_FAIL_COIN);
    }

    #[test]
    fn a_bargain_without_a_row_or_an_open_vintage_records_nothing() {
        let mut harness = Harness::open(VINTAGE);
        finish_bargain(&mut harness, MARKET_BARGAIN + 1, false);
        assert!(detail(&harness).bargains.is_empty());

        let mut closed = Harness::new();
        finish_bargain(&mut closed, MARKET_BARGAIN, false);

        assert!(closed.records().get(ActivityId(VINTAGE)).is_none());
    }

    #[test]
    fn the_coin_a_cond_meets_once_coin_a_reaches_it() {
        let short = paid(false, 0);
        let met = |harness: &Harness| harness.record(VINTAGE).conds_in(CondState::Met);
        assert!(!met(&short).contains(&COND_COIN_A));

        let reached = paid(true, 5_000);

        assert!(met(&reached).contains(&COND_COIN_A));
    }

    #[test]
    fn a_coin_a_watcher_moves_once_the_total_reaches_it() {
        let cur = |harness: &Harness| harness.watcher_cur(VINTAGE_COIN_WATCHER);

        assert_eq!(cur(&paid(false, 0)), 0);
        assert_eq!(cur(&paid(true, 5_000)), 1);
    }

    #[test]
    fn the_detail_lists_trader_demands_and_recorded_bargains() {
        let bargain = VintageBargainBin {
            price: MARKET_FAIL_COIN,
            rewarded: true,
            ..VintageBargainBin::default()
        };
        let detail = VintageDetailBin {
            bargains: BTreeMap::from([(MARKET_BARGAIN, bargain)]),
            ..VintageDetailBin::default()
        };
        let param = |item_id, count| ItemParam {
            item_id,
            count,
            ..ItemParam::default()
        };

        let info = market_info(&test_pack(), &detail);

        let traders = info.deal_info.unwrap().trader_item_info_map;
        let first = &traders[&30_235];
        assert_eq!(first.trader_id, 30_235);
        assert_eq!(
            first.available_item_list,
            [param(100_001, 5), param(100_002, 3)]
        );
        assert_eq!(traders[&30_236].available_item_list, [param(100_001, 2)]);
        assert_eq!(
            info.bargain_info_map,
            BTreeMap::from([(MARKET_BARGAIN, true)])
        );
        assert!(info.open_store_list.is_empty());
    }

    #[test]
    fn coin_a_is_virtual_item_148_in_the_base_schema() {
        let define = include_str!("../../open-shen-proto/base/proto/define.proto");

        assert!(define.contains(&format!("ITEM_VIRTUAL_VINTAGE_MARKET_COIN_A = {COIN_A};")));
    }

    fn deliver(harness: &mut Harness, items: &[(ItemId, u32)]) -> i32 {
        let param = |&(item, count): &(ItemId, u32)| ItemParam {
            item_id: item.0,
            count,
            ..ItemParam::default()
        };
        let req = VintageMarketDeliverItemReq {
            trader_id: TRADER,
            deliver_item_list: items.iter().map(param).collect(),
            ..VintageMarketDeliverItemReq::default()
        };
        let rsp: VintageMarketDeliverItemRsp = harness.request(req.into());

        rsp.retcode
    }

    fn talk(harness: &mut Harness) {
        let event = TalkFinished {
            uid: UID,
            talk_id: NPC_TALK,
        };
        emit(&mut harness.world, event);
        harness.settle();
    }

    fn receive(harness: &mut Harness, schedule_id: u32) {
        receive_dividend(&mut harness.world, harness.player, HELPER, schedule_id);
        harness.settle();
    }

    #[test]
    fn a_delivery_pays_coin_a_per_item_and_shrinks_the_trader_s_demand() {
        let mut harness = Harness::open_in(VINTAGE, store_pack());
        let closed = deliver(&mut harness, &[(MARKET_QUEST_ITEM, 1)]);
        exec(&mut harness, VintageExec::OpenMarketContent);
        hold(&mut harness, 4);

        let paid = deliver(&mut harness, &[(MARKET_QUEST_ITEM, 3)]);
        let over = deliver(&mut harness, &[(MARKET_QUEST_ITEM, 3)]);
        let twice = deliver(
            &mut harness,
            &[(MARKET_QUEST_ITEM, 1), (MARKET_QUEST_ITEM, 1)],
        );
        let unasked = deliver(&mut harness, &[(ItemId(100_001), 1)]);

        let fail = Retcode::FAIL.0;
        assert_eq!(
            [closed, paid, over, twice, unasked],
            [fail, 0, fail, fail, fail]
        );
        assert_eq!(coin(&harness, COIN_A), 420);
        assert_eq!(harness.count(MARKET_QUEST_ITEM), 1);
        let data = harness.world.resource::<GameData>().0.clone();
        let info = market_info(&data, &detail(&harness));
        let traders = info.deal_info.unwrap().trader_item_info_map;
        let left = ItemParam {
            item_id: MARKET_QUEST_ITEM.0,
            count: 2,
            ..ItemParam::default()
        };
        assert_eq!(traders[&TRADER].available_item_list, [left]);
    }

    #[test]
    fn a_branch_talk_pays_an_open_npc_event_once_and_unlocks_its_strategies() {
        let mut harness = opened();
        let open_until = |harness: &mut Harness, last_round| {
            edit(harness, |detail| {
                let npc = VintageNpcEventBin {
                    last_round,
                    ..VintageNpcEventBin::default()
                };
                detail
                    .market
                    .get_or_insert_default()
                    .npc_events
                    .insert(NPC_EVENT, npc);
            });
        };
        open_until(&mut harness, 0);
        talk(&mut harness);
        assert!(market(&harness).unlocked_strategies.is_empty());

        open_until(&mut harness, 1);
        talk(&mut harness);
        talk(&mut harness);

        let market = market(&harness);
        assert!(market.npc_events[&NPC_EVENT].finished);
        assert_eq!(market.unlocked_strategies, [501, 502]);
        assert_eq!((coin(&harness, COIN_A), coin(&harness, COIN_C)), (500, 50));
        let data = harness.world.resource::<GameData>().0.clone();
        assert!(
            market_info(&data, &detail(&harness))
                .cur_npc_event_list
                .is_empty()
        );
    }

    #[test]
    fn a_dividend_pays_coin_a_up_to_the_limit_and_keeps_the_latest_entries() {
        let mut harness = opened();

        for _ in 0..3 {
            receive(&mut harness, 1);
        }
        receive(&mut harness, 2);

        let got = market(&harness);
        assert_eq!(coin(&harness, COIN_A), 1000);
        assert_eq!((got.dividend_reward_count, got.dividend_id), (1, 3));
        let kept = got.dividends.iter();
        let kept = kept.map(|(&id, dividend)| (id, dividend.result));
        assert_eq!(kept.collect::<Vec<_>>(), [(2, 1), (3, 1)]);
        assert_eq!(got.dividends[&3].uid, HELPER.0);
        edit(&mut harness, |detail| {
            detail.market.get_or_insert_default().store_content_finished = true;
        });
        receive(&mut harness, 1);
        assert_eq!(market(&harness).dividends[&4].result, 2);
    }

    #[test]
    fn a_coin_grant_is_refused_up_front_without_a_vintage_or_past_u32() {
        let check = |harness: &mut Harness, coin, count| {
            let items = [ItemCount {
                item: ItemId(coin),
                count,
            }];
            let reason = ActionReason::new(ActionReasonType::GM);
            let player = harness.player;
            item::check_grant(&mut harness.world, player, &items, reason)
        };
        let mut closed = Harness::new();
        let mut harness = Harness::open_in(VINTAGE, store_pack());
        edit(&mut harness, |detail| {
            detail.coins.insert(COIN_B, u32::MAX - 1);
        });

        assert_eq!(check(&mut closed, COIN_A, 5), Err(Retcode::ACTIVITY_CLOSE));
        assert_eq!(check(&mut harness, COIN_B, 1), Ok(()));
        assert_eq!(check(&mut harness, COIN_B, 2), Err(Retcode::FAIL));
        assert_eq!(check(&mut harness, COIN_C, u32::MAX), Ok(()));
    }

    #[test]
    fn coin_items_land_on_the_opening_vintage_and_never_in_the_bag() {
        let mut harness = Harness::open_in(VINTAGE, store_pack());
        let items = [(COIN_B, 300), (COIN_C, 40)].map(|(item, count)| ItemCount {
            item: ItemId(item),
            count,
        });

        item::grant(
            &mut harness.world,
            harness.player,
            &items,
            ActionReason::new(ActionReasonType::GM),
        );
        harness.settle();

        assert_eq!((coin(&harness, COIN_B), coin(&harness, COIN_C)), (300, 40));
        assert_eq!(harness.count(ItemId(COIN_B)), 0);
    }
}
