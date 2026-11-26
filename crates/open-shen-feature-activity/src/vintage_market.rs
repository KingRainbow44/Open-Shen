//! Official `VintageActivity`'s market, cut to its bargains, coin A and the traders' demands.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_player_core::item;
use open_shen_player_quest::event::{BargainFinished, ParentQuestStateChanged};
use open_shen_player_quest::state::ParentQuestState;
use open_shen_player_watcher::{self as watcher, Step, WatcherConfig};
use open_shen_proto::game::{
    ItemParam, VintageMarketDealInfo, VintageMarketInfo, VintageMarketTraderInfo,
};
use open_shen_resources::{ActivityCondItem, NewActivityType, ResourcePack, WatcherTriggerType};
use open_shen_types::Uid;
use tracing::{debug, warn};

use crate::cond::{Notify, update_record_conds};
use crate::dungeon_context::opening_of_type;
use crate::ids::ActivityId;
use crate::info::{send_coin_info, send_info};
use crate::proto::{VintageBargainBin, VintageDetailBin};
use crate::record::{read_detail, write_detail};

/// Official `ITEM_VIRTUAL_VINTAGE_MARKET_COIN_A`, kept on the activity, never in the bag.
pub(crate) const COIN_A: u32 = 148;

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

    let kind = WatcherTriggerType::VintageMarketCoinA;
    watcher::report_with(world, player, kind, &total, coin_a_step);
    update_record_conds(world, player, activity, Notify::Send);
    send_info(world, player, activity);
    send_coin_info(world, player, activity);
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

/// Official `marketToClient`, cut to the three fields the 7.2 message keeps.
pub(crate) fn market_info(data: &ResourcePack, detail: &VintageDetailBin) -> VintageMarketInfo {
    let mut traders: BTreeMap<u32, VintageMarketTraderInfo> = BTreeMap::new();
    for deal in data.activity().vintage_deals.iter() {
        for demand in &deal.trader_config {
            let trader = traders
                .entry(demand.id)
                .or_insert_with(|| VintageMarketTraderInfo {
                    trader_id: demand.id,
                    ..VintageMarketTraderInfo::default()
                });
            // Official subtracts what was delivered; 7.2 has no delivery request.
            trader.available_item_list.push(ItemParam {
                item_id: deal.item_id.0,
                count: demand.num,
                ..ItemParam::default()
            });
        }
    }

    let bargains = detail.bargains.iter();
    let bargain_info_map = bargains.map(|(&id, bargain)| (id, bargain.rewarded));

    VintageMarketInfo {
        deal_info: Some(VintageMarketDealInfo {
            trader_item_info_map: traders,
            ..VintageMarketDealInfo::default()
        }),
        bargain_info_map: bargain_info_map.collect(),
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
    use open_shen_player_watcher::{WatcherId, WatcherKind};
    use open_shen_proto::game::{ActionReasonType, ActivityCoinInfoNotify, ItemParam};
    use open_shen_types::{ItemCount, MainQuestId};

    use super::*;
    use crate::info::activity_info;
    use crate::record::{CondState, read_detail};
    use crate::testing::*;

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
        let id = WatcherId::new(WatcherKind::Activity, VINTAGE_COIN_WATCHER);
        let cur = |harness: &Harness| {
            let progress = watcher::progress(&harness.world, harness.player, id);
            progress.map_or(0, |progress| progress.cur)
        };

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
}
