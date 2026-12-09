//! The shop requests: the mall tabs, one shop's goods, buying one or a batch, activity sheets.

use std::collections::HashSet;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::DailyRules;
use open_shen_player_core::basic::props;
use open_shen_player_core::item::exchange_mcoin;
use open_shen_proto::game::{
    BatchBuyGoodsReq, BatchBuyGoodsRsp, BuyGoodsReq, BuyGoodsRsp, GetActivityShopSheetInfoReq,
    GetActivityShopSheetInfoRsp, GetShopBatchReq, GetShopBatchRsp, GetShopReq, GetShopRsp,
    GetShopmallDataReq, GetShopmallDataRsp, ItemParam, McoinExchangeHcoinBuyGoodsReq,
    McoinExchangeHcoinBuyGoodsRsp, Shop, ShopGoods,
};
use open_shen_resources::{RecommendCond, RecommendCondType, ShopGoodsRow};
use open_shen_types::{ItemCount, Retcode, UnixMillis};

use crate::recharge::{SHOP_TYPE_MCOIN, SHOP_TYPE_PACKAGE, card_products, mcoin_products};

use super::buy::{apply_buy, check_buy, check_shop_open, choose_one_group, selling, view_of};
use super::goods::{self, GoodsView, Visibility, single_limit};
use super::refresh::{self, RefreshCycle};
use super::rotate::Window;
use super::sheets::sheet_infos;

/// The recommend tab, whose goods belong to other shops.
const SHOP_TYPE_RECOMMEND: u32 = 900;
/// The card shop, the only one `BatchBuyGoodsReq` may name.
const BATCH_SHOP: u32 = 2000;
/// `SHOP_TYPE_BEYOND_EXCHANGE`: the 7.2 client buys its coins with `BatchBuyGoodsReq`.
const BEYOND_EXCHANGE_SHOP: u32 = 103_000;
/// The realm depot: the 7.2 client buys there with `BatchBuyGoodsReq` too, 3.4 never did.
const REALM_DEPOT_SHOP: u32 = 1048;
const BATCH_LIMIT: &str = "CONST_VALUE_BATCH_BUY_GOODS_COUNT_LIMIT";

/// Answers every mall tab whose shop is open.
pub(crate) fn on_get_shopmall_data(
    world: &mut World,
    ctx: &HandlerCtx,
    _: GetShopmallDataReq,
) -> GetShopmallDataRsp {
    let data = world.resource::<GameData>().0.clone();
    let entrances = data.shop().mall_entrances.iter();
    let open = entrances.filter(|row| check_shop_open(world, ctx.player, row.shop_type).is_ok());

    GetShopmallDataRsp {
        shop_type_list: open.map(|row| row.shop_type).collect(),
        ..GetShopmallDataRsp::default()
    }
}

pub(crate) fn on_get_shop(world: &mut World, ctx: &HandlerCtx, req: GetShopReq) -> GetShopRsp {
    match shop(world, ctx.player, req.shop_type) {
        Ok(shop) => GetShopRsp { shop: Some(shop), ..GetShopRsp::default() },
        Err(retcode) => GetShopRsp { retcode: retcode.0, ..GetShopRsp::default() },
    }
}

/// Lists each requested shop as `GetShopReq` builds it, leaving out the ones it refuses.
pub(crate) fn on_get_shop_batch(
    world: &mut World,
    ctx: &HandlerCtx,
    req: GetShopBatchReq,
) -> GetShopBatchRsp {
    // The list has no cap, so a repeated type would rebuild its shop on the world thread.
    let mut seen = HashSet::new();
    let mut shop_types = req.shop_type_list;
    shop_types.retain(|&shop_type| seen.insert(shop_type));
    let shop_list = shop_types
        .into_iter()
        .filter_map(|shop_type| shop(world, ctx.player, shop_type).ok())
        .collect();

    GetShopBatchRsp { shop_list, ..GetShopBatchRsp::default() }
}

/// The shop's visible goods, its own refresh time and its city.
fn shop(world: &World, player: Entity, shop_type: u32) -> Result<Shop, Retcode> {
    check_shop_open(world, player, shop_type)?;
    let data = world.resource::<GameData>().0.clone();
    let row = data.shop().shops.get(shop_type).ok_or(Retcode::FAIL)?;
    let rules = *world.resource::<DailyRules>();
    let now = world.resource::<WallClock>().now();
    let cycle = RefreshCycle::of(row.refresh_type, row.refresh_param);
    let next_refresh = refresh::next_refresh(cycle, UnixMillis(0), now, rules);

    let goods = match shop_type {
        SHOP_TYPE_RECOMMEND => recommend_goods(world, player),
        _ => own_goods(world, player, shop_type),
    };

    Ok(Shop {
        next_refresh_time: next_refresh.map_or(0, secs),
        shop_type,
        city_id: row.city_id,
        ..goods
    })
}

/// The shop's own goods, and the mall products on the package and crystal tabs.
fn own_goods(world: &World, player: Entity, shop_type: u32) -> Shop {
    let data = world.resource::<GameData>().0.clone();
    let goods = data
        .shop()
        .goods
        .iter()
        .filter(|goods| goods.shop_type == shop_type);
    let goods_list = goods
        .filter_map(|goods| goods_proto(world, player, goods))
        .collect();
    let (mcoin_product_list, card_product_list) = match shop_type {
        SHOP_TYPE_MCOIN => (mcoin_products(world, player, |_| true), Vec::new()),
        SHOP_TYPE_PACKAGE => (Vec::new(), card_products(world, player, |_| true)),
        _ => (Vec::new(), Vec::new()),
    };

    Shop {
        goods_list,
        mcoin_product_list,
        card_product_list,
        ..Shop::default()
    }
}

/// The goods and products of each recommend row whose conds hold.
fn recommend_goods(world: &World, player: Entity) -> Shop {
    let data = world.resource::<GameData>().0.clone();
    let tables = data.shop();
    let level = props::level(world, player);
    let now = world.resource::<WallClock>().now();

    let mut shop = Shop::default();
    for row in tables.mall_recommends.iter() {
        if !row.cond_vec.iter().all(|cond| cond_holds(cond, level, now)) {
            continue;
        }

        for goods_id in &row.goods_id_vec {
            let Some(goods) = tables.goods.get(*goods_id) else {
                continue;
            };
            if check_shop_open(world, player, goods.shop_type).is_ok()
                && let Some(proto) = goods_proto(world, player, goods)
            {
                shop.goods_list.push(proto);
            }
        }

        let listed = |config_id| row.config_id_vec.contains(&config_id);
        shop.mcoin_product_list
            .extend(mcoin_products(world, player, listed));
        shop.card_product_list
            .extend(card_products(world, player, listed));
    }

    shop
}

/// Whether every cond holds: no row names a `condComb`, so the default AND applies.
fn cond_holds(cond: &RecommendCond, level: u32, now: UnixMillis) -> bool {
    let param: u64 = cond.param.parse().unwrap_or(0);
    let now_secs = now.0 / 1000;
    match cond.cond_type {
        RecommendCondType::None => true,
        RecommendCondType::PlayerLevelGe => u64::from(level) >= param,
        RecommendCondType::TimeBegin => now_secs >= param,
        RecommendCondType::TimeEnd => now_secs <= param,
        RecommendCondType::Unknown => false,
    }
}

/// Buys the goods, echoing the shop type and count even on a refusal.
pub(crate) fn on_buy_goods(world: &mut World, ctx: &HandlerCtx, req: BuyGoodsReq) -> BuyGoodsRsp {
    let goods = req.goods.unwrap_or_default();
    let goods_list = buying_shop(world, req.shop_type, goods.goods_id)
        .and_then(|shop_type| buy_one(world, ctx.player, shop_type, &goods, req.buy_count));

    BuyGoodsRsp {
        retcode: goods_list.as_ref().err().map_or(0, |retcode| retcode.0),
        goods_list: goods_list.unwrap_or_default(),
        buy_count: req.buy_count,
        shop_type: req.shop_type,
        ..BuyGoodsRsp::default()
    }
}

/// Tops Primogems up from Genesis Crystals, then buys; a refused buy keeps the exchange.
pub(crate) fn on_mcoin_exchange_hcoin_buy_goods(
    world: &mut World,
    ctx: &HandlerCtx,
    req: McoinExchangeHcoinBuyGoodsReq,
) -> McoinExchangeHcoinBuyGoodsRsp {
    let goods = req.goods.unwrap_or_default();
    let goods_list = exchange_mcoin(world, ctx.player, req.mcoin_cost, req.hcoin)
        .map_err(|retcode| Retcode(retcode.0))
        .and_then(|()| buying_shop(world, req.shop_type, goods.goods_id))
        .and_then(|shop_type| buy_one(world, ctx.player, shop_type, &goods, req.buy_count));

    McoinExchangeHcoinBuyGoodsRsp {
        retcode: goods_list.as_ref().err().map_or(0, |retcode| retcode.0),
        goods_list: goods_list.unwrap_or_default(),
        shop_type: req.shop_type,
        buy_count: req.buy_count,
        mcoin_cost: req.mcoin_cost,
        hcoin: req.hcoin,
        ..McoinExchangeHcoinBuyGoodsRsp::default()
    }
}

/// The shop a purchase goes to: the recommend tab buys from the goods' own shop.
fn buying_shop(world: &World, shop_type: u32, goods_id: u32) -> Result<u32, Retcode> {
    if shop_type != SHOP_TYPE_RECOMMEND {
        return Ok(shop_type);
    }

    let data = &world.resource::<GameData>().0;
    let row = data.shop().goods.get(goods_id);

    row.map(|row| row.shop_type).ok_or(Retcode::GOODS_NOT_EXIST)
}

/// Checks and buys, answering the goods as they read after it, each of a pick-one group's.
fn buy_one(
    world: &mut World,
    player: Entity,
    shop_type: u32,
    goods: &ShopGoods,
    count: u32,
) -> Result<Vec<ShopGoods>, Retcode> {
    let plan = check_buy(world, player, shop_type, goods, count)?;
    let goods_id = apply_buy(world, player, plan);

    let data = world.resource::<GameData>().0.clone();
    let row = data.shop().goods.get(goods_id).ok_or(Retcode::FAIL)?;
    let group = choose_one_group(data.shop(), row).into_iter();
    // Each member is filled shown or not, stopping at the first that fails to fill.
    let filled = group.map_while(|row| fill_goods(world, row, &view_of(world, player, row)));

    Ok(filled.collect())
}

/// Buys one entry after another, and the first refusal stops the rest.
pub(crate) fn on_batch_buy_goods(
    world: &mut World,
    ctx: &HandlerCtx,
    req: BatchBuyGoodsReq,
) -> BatchBuyGoodsRsp {
    let mut rsp = BatchBuyGoodsRsp {
        shop_type: req.shop_type,
        ..BatchBuyGoodsRsp::default()
    };

    if ![BATCH_SHOP, BEYOND_EXCHANGE_SHOP, REALM_DEPOT_SHOP].contains(&req.shop_type) {
        rsp.retcode = Retcode::SHOP_BATCH_BUY_SHOP_LIMIT.0;
        return rsp;
    }

    if req.buy_goods_list.len() >= batch_limit(world) {
        rsp.retcode = Retcode::SHOP_BATCH_BUY_COUNT_LIMIT.0;
        return rsp;
    }

    for entry in req.buy_goods_list {
        let goods = entry.goods.clone().unwrap_or_default();
        match buy_one(world, ctx.player, req.shop_type, &goods, entry.buy_count) {
            Ok(bought) => {
                rsp.goods_list.extend(bought);
                rsp.buy_goods_list.push(entry);
            }
            Err(retcode) => {
                rsp.retcode = retcode.0;
                break;
            }
        }
    }

    rsp
}

/// The batch size limit, so a pack without the constant allows no batch.
fn batch_limit(world: &World) -> usize {
    let data = &world.resource::<GameData>().0;
    let value = data.item().const_values.get(BATCH_LIMIT);
    let first = value.and_then(|slots| slots.first());

    first.and_then(|text| text.parse().ok()).unwrap_or(0)
}

pub(crate) fn on_get_activity_shop_sheet_info(
    world: &mut World,
    ctx: &HandlerCtx,
    req: GetActivityShopSheetInfoReq,
) -> GetActivityShopSheetInfoRsp {
    let mut rsp = GetActivityShopSheetInfoRsp {
        shop_type: req.shop_type,
        ..GetActivityShopSheetInfoRsp::default()
    };

    match sheet_infos(world, ctx.player, req.shop_type) {
        Ok(sheets) => rsp.sheet_info_list = sheets,
        Err(retcode) => rsp.retcode = retcode.0,
    }

    rsp
}

/// The goods as `GetShopReq` lists them, or `None` for hidden goods.
pub(crate) fn goods_proto(world: &World, player: Entity, row: &ShopGoodsRow) -> Option<ShopGoods> {
    let view = view_of(world, player, row);
    if view.visible == Visibility::Hidden {
        return None;
    }

    fill_goods(world, row, &view)
}

/// Fills the goods data, `None` for a rotating row selling nothing.
fn fill_goods(world: &World, row: &ShopGoodsRow, view: &GoodsView) -> Option<ShopGoods> {
    let item = selling(world, row)?;

    let window = Window::of(row, *world.resource::<DailyRules>());
    let data = &world.resource::<GameData>().0;
    let special = data.shop().special_keys.get(row.goods_id);
    let goods_item = ItemParam {
        item_id: item.0,
        count: row.item_count,
        ..ItemParam::default()
    };

    Some(ShopGoods {
        goods_item: Some(goods_item),
        cost_item_list: row.cost_items.iter().map(param).collect(),
        pre_goods_id_list: goods::shown_pre_goods_ids(&data.shop().goods, row),
        secondary_sheet_id: row.secondary_sheet_id,
        bought_num: view.bought,
        max_level: row.max_player_level,
        next_refresh_time: view.next_refresh.map_or(0, secs),
        min_level: row.min_player_level,
        mcoin: row.cost_mcoin,
        end_time: window.end.map_or(0, secs),
        goods_id: row.goods_id,
        hcoin: row.cost_hcoin,
        begin_time: window.begin.map_or(0, secs),
        buy_limit: view.buy_limit,
        single_limit: special.map_or(0, |special| single_limit(special.single_limit, view)),
        scoin: view.scoin,
        ..ShopGoods::default()
    })
}

fn param(line: &ItemCount) -> ItemParam {
    ItemParam {
        item_id: line.item.0,
        count: line.count,
        ..ItemParam::default()
    }
}

fn secs(at: UnixMillis) -> u32 {
    u32::try_from(at.0 / 1000).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::item::{Currency, add_mcoin};
    use open_shen_proto::game::BuyGoodsParam;
    use open_shen_types::ItemId;

    use super::*;
    use crate::testing::*;

    #[test]
    fn get_shop_lists_the_goods_a_player_may_see_with_their_counts() {
        let mut harness = Harness::new();
        harness.give(MORA, 1000);
        harness.give(GEM, 10);
        let req = BuyGoodsReq {
            goods: Some(harness.client_goods(LIMITED)),
            shop_type: PAIMON,
            buy_count: 2,
            ..BuyGoodsReq::default()
        };

        let ctx = harness.ctx();
        on_buy_goods(&mut harness.world, &ctx, req);

        let req = GetShopReq { shop_type: PAIMON, ..GetShopReq::default() };
        let rsp = on_get_shop(&mut harness.world, &ctx, req);

        let shop = rsp.shop.unwrap();
        let mut ids: Vec<u32> = shop.goods_list.iter().map(|goods| goods.goods_id).collect();
        ids.sort_unstable();
        assert_eq!(ids, [LIMITED, HIGH_LEVEL, ROTATING]);
        let limited = shop
            .goods_list
            .iter()
            .find(|goods| goods.goods_id == LIMITED)
            .unwrap();
        assert_eq!((limited.bought_num, limited.buy_limit), (2, 5));
        assert_eq!(
            (limited.scoin, limited.min_level, limited.max_level),
            (100, 1, 99)
        );
        assert_eq!(limited.next_refresh_time, secs(at("2026-11-19 04:00:00")));
        assert_eq!(shop.shop_type, PAIMON);
        assert_eq!(rsp.retcode, 0);
    }

    #[test]
    fn bought_out_goods_name_their_pre_goods_and_sell_once_those_are_bought_out() {
        let mut harness = Harness::new();
        harness.give(GEM, 10);
        let ctx = harness.ctx();
        let req = GetShopReq { shop_type: REST_SHOP, ..GetShopReq::default() };
        let shop = on_get_shop(&mut harness.world, &ctx, req).shop.unwrap();
        let pre_goods = |goods_id| {
            let goods = shop
                .goods_list
                .iter()
                .find(|goods| goods.goods_id == goods_id);
            goods.unwrap().pre_goods_id_list.clone()
        };

        let mut buy = |goods_id| {
            let req = BuyGoodsReq {
                goods: Some(harness.client_goods(goods_id)),
                shop_type: REST_SHOP,
                buy_count: 1,
                ..BuyGoodsReq::default()
            };
            on_buy_goods(&mut harness.world, &ctx, req).retcode
        };

        assert!(pre_goods(REST_PRE).is_empty());
        assert_eq!(pre_goods(SPECIFY_GOODS), [REST_PRE]);
        assert_eq!(pre_goods(REST_GOODS), [REST_PRE, SPECIFY_GOODS]);
        assert_eq!(buy(SPECIFY_GOODS), Retcode::FAIL.0);
        assert_eq!(buy(REST_PRE), 0);
        assert_eq!(buy(REST_GOODS), Retcode::FAIL.0);
        assert_eq!(buy(SPECIFY_GOODS), 0);
        assert_eq!(buy(REST_GOODS), 0);
    }

    #[test]
    fn get_shop_refuses_a_closed_or_unknown_shop() {
        let mut harness = Harness::new();
        harness.close_open_state(CITY_OPEN_STATE);
        let ctx = harness.ctx();

        let get = |harness: &mut Harness, shop_type| {
            let req = GetShopReq { shop_type, ..GetShopReq::default() };
            on_get_shop(&mut harness.world, &ctx, req).retcode
        };

        assert_eq!(get(&mut harness, CITY), Retcode::SHOP_NOT_OPEN.0);
        assert_eq!(get(&mut harness, 4242), Retcode::FAIL.0);
    }

    #[test]
    fn a_shop_batch_lists_each_open_shop_once_in_order_and_leaves_out_the_refused() {
        let mut harness = Harness::new();
        harness.close_open_state(CITY_OPEN_STATE);
        let ctx = harness.ctx();
        let req = GetShopBatchReq {
            shop_type_list: vec![REST_SHOP, CITY, 4242, PAIMON, REST_SHOP, PAIMON],
            ..GetShopBatchReq::default()
        };

        let rsp = on_get_shop_batch(&mut harness.world, &ctx, req);

        let types: Vec<u32> = rsp.shop_list.iter().map(|shop| shop.shop_type).collect();
        assert_eq!(types, [REST_SHOP, PAIMON]);

        let paimon = GetShopReq { shop_type: PAIMON, ..GetShopReq::default() };
        let alone = on_get_shop(&mut harness.world, &ctx, paimon).shop.unwrap();
        assert_eq!(rsp.shop_list[1], alone);
        assert_eq!(rsp.retcode, 0);
    }

    #[test]
    fn a_buy_answers_the_goods_with_its_new_bought_count() {
        let mut harness = Harness::new();
        harness.give(MORA, 1000);
        harness.give(GEM, 10);
        let req = BuyGoodsReq {
            goods: Some(harness.client_goods(LIMITED)),
            shop_type: PAIMON,
            buy_count: 1,
            ..BuyGoodsReq::default()
        };

        let ctx = harness.ctx();

        let rsp = on_buy_goods(&mut harness.world, &ctx, req);

        assert_eq!(rsp.retcode, 0);
        assert_eq!((rsp.shop_type, rsp.buy_count), (PAIMON, 1));
        assert_eq!(rsp.goods_list.len(), 1);
        assert_eq!(rsp.goods_list[0].bought_num, 1);
    }

    #[test]
    fn the_recommend_tab_lists_the_goods_and_products_of_rows_whose_conds_hold() {
        let mut harness = Harness::new();
        let ctx = harness.ctx();
        let req = GetShopReq { shop_type: RECOMMEND, ..GetShopReq::default() };

        let rsp = on_get_shop(&mut harness.world, &ctx, req);

        let shop = rsp.shop.unwrap();
        assert_eq!(shop.shop_type, RECOMMEND);
        let goods: Vec<u32> = shop.goods_list.iter().map(|goods| goods.goods_id).collect();
        assert_eq!(goods, [LIMITED]);
        let cards: Vec<&str> = shop
            .card_product_list
            .iter()
            .map(|card| card.product_id.as_str())
            .collect();
        assert_eq!(cards, [CARD_PRODUCT]);
        assert!(shop.mcoin_product_list.is_empty());
    }

    #[test]
    fn a_recommend_tab_buy_goes_through_the_goods_own_shop() {
        let mut harness = Harness::new();
        harness.give(MORA, 1000);
        harness.give(GEM, 10);
        let ctx = harness.ctx();
        let buy = |harness: &mut Harness, goods: ShopGoods| {
            let req = BuyGoodsReq {
                goods: Some(goods),
                shop_type: RECOMMEND,
                buy_count: 1,
                ..BuyGoodsReq::default()
            };
            on_buy_goods(&mut harness.world, &ctx, req)
        };

        let limited = harness.client_goods(LIMITED);
        let bought = buy(&mut harness, limited);
        let unknown = ShopGoods { goods_id: 4242, ..ShopGoods::default() };
        let missing = buy(&mut harness, unknown);

        assert_eq!((bought.retcode, bought.shop_type), (0, RECOMMEND));
        assert_eq!(harness.count(LIMITED_ITEM), 2);
        assert_eq!(missing.retcode, Retcode::GOODS_NOT_EXIST.0);
    }

    #[test]
    fn an_activity_shop_with_no_opening_schedule_refuses_get_shop_and_buy() {
        let mut harness = Harness::new();
        harness.open_schedules(&[(
            ACTIVITY_SCHEDULE,
            "2026-11-01 10:00:00",
            "2026-11-15 04:00:00",
        )]);
        harness.give(GEM, 10);
        let ctx = harness.ctx();
        let get = GetShopReq { shop_type: ACTIVITY_SHOP, ..GetShopReq::default() };
        let goods = ShopGoods { goods_id: ACTIVITY_GOODS, ..ShopGoods::default() };
        let buy = BuyGoodsReq {
            goods: Some(goods),
            shop_type: ACTIVITY_SHOP,
            buy_count: 1,
            ..BuyGoodsReq::default()
        };

        let shop = on_get_shop(&mut harness.world, &ctx, get);
        let bought = on_buy_goods(&mut harness.world, &ctx, buy);

        assert_eq!(shop.retcode, Retcode::SHOP_NOT_OPEN.0);
        assert_eq!(bought.retcode, Retcode::SHOP_NOT_OPEN.0);
        assert_eq!(harness.count(GEM), 10);
    }

    #[test]
    fn an_activity_shop_lists_goods_of_open_and_previewed_sheets() {
        let mut harness = Harness::new();
        harness.open_schedules(&[(
            ACTIVITY_SCHEDULE,
            "2026-11-16 10:00:00",
            "2026-11-30 04:00:00",
        )]);
        let ctx = harness.ctx();
        let req = GetShopReq { shop_type: ACTIVITY_SHOP, ..GetShopReq::default() };

        let rsp = on_get_shop(&mut harness.world, &ctx, req);

        let mut listed: Vec<_> = rsp
            .shop
            .unwrap()
            .goods_list
            .iter()
            .map(|goods| (goods.goods_id, goods.secondary_sheet_id))
            .collect();
        listed.sort_unstable();
        let previewed = (PREVIEW_GOODS, PREVIEW_SHEET);
        assert_eq!(listed, [(ACTIVITY_GOODS, FIRST_SHEET), previewed]);
    }

    #[test]
    fn mall_tabs_list_only_open_shops() {
        let mut harness = Harness::new();
        let ctx = harness.ctx();

        let rsp = on_get_shopmall_data(&mut harness.world, &ctx, GetShopmallDataReq::default());

        assert_eq!(rsp.shop_type_list, [PAIMON]);
    }

    fn param(harness: &Harness, goods_id: u32, buy_count: u32) -> BuyGoodsParam {
        BuyGoodsParam {
            goods: Some(harness.client_goods(goods_id)),
            buy_count,
            ..BuyGoodsParam::default()
        }
    }

    #[test]
    fn a_batch_stops_at_its_first_bad_entry() {
        let mut harness = Harness::new();
        harness.give(GEM, 3);
        let req = BatchBuyGoodsReq {
            buy_goods_list: vec![param(&harness, CARD_A, 1), param(&harness, CARD_B, 5)],
            shop_type: CARD_SHOP,
            ..BatchBuyGoodsReq::default()
        };

        let ctx = harness.ctx();

        let rsp = on_batch_buy_goods(&mut harness.world, &ctx, req);

        assert_eq!(rsp.retcode, Retcode::ITEM_COUNT_NOT_ENOUGH.0);
        assert_eq!(rsp.buy_goods_list.len(), 1);
        assert_eq!(harness.count(CARD_A_ITEM), 1);
        assert_eq!(harness.count(CARD_B_ITEM), 0);
        assert_eq!(harness.count(GEM), 2);
    }

    #[test]
    fn a_batch_outside_the_card_shop_or_past_the_limit_is_refused() {
        let mut harness = Harness::new();
        let ctx = harness.ctx();
        let paimon = BatchBuyGoodsReq {
            buy_goods_list: vec![param(&harness, LIMITED, 1)],
            shop_type: PAIMON,
            ..BatchBuyGoodsReq::default()
        };

        let long = BatchBuyGoodsReq {
            buy_goods_list: vec![param(&harness, CARD_A, 1); BATCH_LIMIT_IN_TESTS as usize],
            shop_type: CARD_SHOP,
            ..BatchBuyGoodsReq::default()
        };

        let paimon = on_batch_buy_goods(&mut harness.world, &ctx, paimon);
        let long = on_batch_buy_goods(&mut harness.world, &ctx, long);

        assert_eq!(paimon.retcode, Retcode::SHOP_BATCH_BUY_SHOP_LIMIT.0);
        assert_eq!(long.retcode, Retcode::SHOP_BATCH_BUY_COUNT_LIMIT.0);
    }

    #[test]
    fn the_beyond_exchange_shop_may_batch_buy_its_coins() {
        let mut harness = Harness::new();
        let ctx = harness.ctx();
        let req = BatchBuyGoodsReq {
            shop_type: BEYOND_EXCHANGE_SHOP,
            ..BatchBuyGoodsReq::default()
        };

        let rsp = on_batch_buy_goods(&mut harness.world, &ctx, req);

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
    }

    #[test]
    fn the_realm_depot_may_batch_buy_within_its_trust_rank_limit() {
        let mut harness = Harness::new();
        harness.give(REALM_CURRENCY, 10);
        harness.set_home_level(DEPOT_RAISED_AT);
        let ctx = harness.ctx();
        let req = BatchBuyGoodsReq {
            buy_goods_list: vec![param(&harness, DEPOT_GOODS, 3)],
            shop_type: DEPOT,
            ..BatchBuyGoodsReq::default()
        };

        let rsp = on_batch_buy_goods(&mut harness.world, &ctx, req);

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert_eq!(harness.count(REALM_CURRENCY), 7);
        assert_eq!(harness.count(LIMITED_ITEM), 3);
    }

    #[test]
    fn a_pick_one_buy_answers_every_goods_of_its_group_hidden_or_not_and_closes_the_rest() {
        let mut harness = Harness::new();
        harness.give(GEM, 10);
        let ctx = harness.ctx();
        let buy = |harness: &mut Harness, goods_id| {
            let req = BuyGoodsReq {
                goods: Some(harness.client_goods(goods_id)),
                shop_type: PICK_ONE_SHOP,
                buy_count: 1,
                ..BuyGoodsReq::default()
            };
            on_buy_goods(&mut harness.world, &ctx, req)
        };

        let bought = buy(&mut harness, PICK_ONE_B);
        let other = buy(&mut harness, PICK_ONE_A);

        let answered: Vec<_> = bought
            .goods_list
            .iter()
            .map(|goods| (goods.goods_id, goods.bought_num, goods.buy_limit))
            .collect();
        let filled = [
            (PICK_ONE_A, 1, 1),
            (PICK_ONE_B, 1, 1),
            (PICK_ONE_HIDDEN, 1, 1),
        ];
        assert_eq!(answered, filled);
        assert_eq!(other.retcode, Retcode::GOODS_BUY_NUM_NOT_ENOUGH.0);
        assert_eq!(harness.count(CARD_B_ITEM), 1);
        assert_eq!(harness.count(CARD_A_ITEM), 0);
    }

    #[test]
    fn a_city_shop_lists_and_charges_its_reputation_discounted_mora_price() {
        let mut harness = Harness::new();
        harness.give(MORA, 10_000);
        let ctx = harness.ctx();
        let price = |harness: &Harness| harness.client_goods(DISCOUNTED).scoin;
        let buy = |harness: &mut Harness, scoin| {
            let goods = ShopGoods { scoin, ..harness.client_goods(DISCOUNTED) };
            let req = BuyGoodsReq {
                goods: Some(goods),
                shop_type: CITY,
                buy_count: 2,
                ..BuyGoodsReq::default()
            };

            on_buy_goods(&mut harness.world, &ctx, req).retcode
        };

        harness.set_city_reputation(DISCOUNT_LEVEL - 1);
        let full = price(&harness);
        harness.set_city_reputation(DISCOUNT_LEVEL);
        let discounted = price(&harness);
        let stale = buy(&mut harness, full);
        let bought = buy(&mut harness, discounted);

        assert_eq!((full, discounted), (1000, 900));
        assert_eq!(stale, Retcode::SHOP_CONTENT_NOT_MATCH.0);
        assert_eq!(bought, 0);
        assert_eq!(harness.count(MORA), 10_000 - 2 * 900);
    }

    #[test]
    fn get_shop_sends_a_special_keys_goods_single_limit_capped_by_what_is_left() {
        let mut harness = Harness::new();
        harness.give(MORA, 1000);
        harness.give(GEM, 10);
        let ctx = harness.ctx();
        let req = BuyGoodsReq {
            goods: Some(harness.client_goods(LIMITED)),
            shop_type: PAIMON,
            buy_count: 3,
            ..BuyGoodsReq::default()
        };

        on_buy_goods(&mut harness.world, &ctx, req);

        let limited = harness.client_goods(LIMITED);
        let plain = harness.client_goods(HIGH_LEVEL);

        assert_eq!(limited.single_limit, 2);
        assert_eq!(plain.single_limit, 0);
    }

    const GENESIS: ItemId = Currency::Genesis.item_id();
    const PRIMOGEM: ItemId = Currency::Primogem.item_id();

    fn topped_up_buy(
        harness: &mut Harness,
        buy_count: u32,
        mcoin_cost: u32,
        hcoin: u32,
    ) -> McoinExchangeHcoinBuyGoodsRsp {
        let req = McoinExchangeHcoinBuyGoodsReq {
            goods: Some(harness.client_goods(PRIMOGEM_GOODS)),
            shop_type: PRIMOGEM_SHOP,
            buy_count,
            mcoin_cost,
            hcoin,
            ..McoinExchangeHcoinBuyGoodsReq::default()
        };

        let ctx = harness.ctx();
        on_mcoin_exchange_hcoin_buy_goods(&mut harness.world, &ctx, req)
    }

    fn with_currencies(primogems: u32, genesis: u32) -> Harness {
        let mut harness = Harness::new();
        harness.give(PRIMOGEM, primogems);
        add_mcoin(&mut harness.world, harness.player, genesis);
        harness.settle();
        harness.sent();

        harness
    }

    #[test]
    fn a_genesis_crystal_top_up_exchanges_then_buys_and_echoes_the_request() {
        let mut harness = with_currencies(416, 2000);
        let rsp = topped_up_buy(&mut harness, 9, 1024, 1024);

        assert_eq!(rsp.retcode, 0);
        assert_eq!((rsp.shop_type, rsp.buy_count), (PRIMOGEM_SHOP, 9));
        assert_eq!((rsp.mcoin_cost, rsp.hcoin), (1024, 1024));
        assert_eq!(rsp.goods_list.len(), 1);
        assert_eq!(rsp.goods_list[0].goods_id, PRIMOGEM_GOODS);
        assert_eq!(harness.count(CARD_A_ITEM), 9);
        assert_eq!((harness.count(GENESIS), harness.count(PRIMOGEM)), (976, 0));
    }

    #[test]
    fn a_top_up_off_the_exchange_ratio_spends_nothing() {
        let mut harness = with_currencies(416, 2000);
        let rsp = topped_up_buy(&mut harness, 9, 1000, 1024);

        assert_eq!(Retcode(rsp.retcode), Retcode::FAIL);
        assert_eq!(harness.count(CARD_A_ITEM), 0);
        assert_eq!(
            (harness.count(GENESIS), harness.count(PRIMOGEM)),
            (2000, 416)
        );
    }

    #[test]
    fn a_top_up_still_short_keeps_the_exchange_and_buys_nothing() {
        let mut harness = with_currencies(0, 2000);
        let rsp = topped_up_buy(&mut harness, 9, 1024, 1024);

        assert_ne!(rsp.retcode, 0);
        assert_eq!(harness.count(CARD_A_ITEM), 0);
        assert_eq!(
            (harness.count(GENESIS), harness.count(PRIMOGEM)),
            (976, 1024)
        );
    }
}
