//! The shop requests: the mall tabs, one shop's goods, buying one or a batch, activity sheets.

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::DailyRules;
use open_shen_proto::game::{
    BatchBuyGoodsReq, BatchBuyGoodsRsp, BuyGoodsReq, BuyGoodsRsp, GetActivityShopSheetInfoReq,
    GetActivityShopSheetInfoRsp, GetShopReq, GetShopRsp, GetShopmallDataReq, GetShopmallDataRsp,
    ItemParam, Shop, ShopGoods,
};
use open_shen_resources::ShopGoodsRow;
use open_shen_types::{ItemCount, Retcode, UnixMillis};

use crate::recharge::{SHOP_TYPE_MCOIN, SHOP_TYPE_PACKAGE, card_products, mcoin_products};

use super::buy::{apply_buy, check_buy, check_shop_open, selling, view_of};
use super::goods::{Remaining, Visibility};
use super::refresh::{self, RefreshCycle};
use super::rotate::Window;

/// Official `SHOP_TYPE_GCG_CARD`, the one shop `BatchBuyGoodsReq` may name.
const BATCH_SHOP: u32 = 2000;
const BATCH_LIMIT: &str = "CONST_VALUE_BATCH_BUY_GOODS_COUNT_LIMIT";

/// Official `getShopmallData`: every mall tab whose shop is open.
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
        Ok(shop) => GetShopRsp {
            shop: Some(shop),
            ..GetShopRsp::default()
        },
        Err(retcode) => GetShopRsp {
            retcode: retcode.0,
            ..GetShopRsp::default()
        },
    }
}

/// Official `onGetShopReq`: the visible goods, the shop's own refresh time and its city.
fn shop(world: &World, player: Entity, shop_type: u32) -> Result<Shop, Retcode> {
    check_shop_open(world, player, shop_type)?;
    let data = world.resource::<GameData>().0.clone();
    let tables = data.shop();
    let row = tables.shops.get(shop_type).ok_or(Retcode::FAIL)?;

    let goods = tables
        .goods
        .iter()
        .filter(|goods| goods.shop_type == shop_type);
    let goods_list = goods
        .filter_map(|goods| goods_proto(world, player, goods))
        .collect();
    let rules = *world.resource::<DailyRules>();
    let now = world.resource::<WallClock>().now();
    let cycle = RefreshCycle::of(row.refresh_type, row.refresh_param);
    let next_refresh = refresh::next_refresh(cycle, UnixMillis(0), now, rules);

    let (mcoin_product_list, card_product_list) = match shop_type {
        SHOP_TYPE_MCOIN => (mcoin_products(world), Vec::new()),
        SHOP_TYPE_PACKAGE => (Vec::new(), card_products(world, player)),
        _ => (Vec::new(), Vec::new()),
    };

    Ok(Shop {
        goods_list,
        mcoin_product_list,
        card_product_list,
        next_refresh_time: next_refresh.map_or(0, secs),
        shop_type,
        city_id: row.city_id,
        ..Shop::default()
    })
}

/// A refusal echoes the shop type and count, as official.
pub(crate) fn on_buy_goods(world: &mut World, ctx: &HandlerCtx, req: BuyGoodsReq) -> BuyGoodsRsp {
    let goods = req.goods.unwrap_or_default();
    let goods_list = buy_one(world, ctx.player, req.shop_type, &goods, req.buy_count);

    BuyGoodsRsp {
        retcode: goods_list.as_ref().err().map_or(0, |retcode| retcode.0),
        goods_list: goods_list.into_iter().collect(),
        buy_count: req.buy_count,
        shop_type: req.shop_type,
        ..BuyGoodsRsp::default()
    }
}

/// Checks and buys; the goods as they read after the purchase.
fn buy_one(
    world: &mut World,
    player: Entity,
    shop_type: u32,
    goods: &ShopGoods,
    count: u32,
) -> Result<ShopGoods, Retcode> {
    let plan = check_buy(world, player, shop_type, goods, count)?;
    let goods_id = apply_buy(world, player, plan);

    let data = world.resource::<GameData>().0.clone();
    let row = data.shop().goods.get(goods_id).ok_or(Retcode::FAIL)?;
    Ok(goods_proto(world, player, row).unwrap_or_default())
}

/// Official `onBatchBuyGoodsReq`: one entry after another; the first refusal stops the rest.
pub(crate) fn on_batch_buy_goods(
    world: &mut World,
    ctx: &HandlerCtx,
    req: BatchBuyGoodsReq,
) -> BatchBuyGoodsRsp {
    let mut rsp = BatchBuyGoodsRsp {
        shop_type: req.shop_type,
        ..BatchBuyGoodsRsp::default()
    };
    if req.shop_type != BATCH_SHOP {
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
                rsp.goods_list.push(bought);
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

/// Official `getBatchBuyGoodsCountLimit`; a pack without the constant allows no batch.
fn batch_limit(world: &World) -> usize {
    let data = &world.resource::<GameData>().0;
    let value = data.item().const_values.get(BATCH_LIMIT);
    let first = value.and_then(|slots| slots.first());
    first.and_then(|text| text.parse().ok()).unwrap_or(0)
}

/// No activity runs a shop sheet yet, so the list is empty.
pub(crate) fn on_get_activity_shop_sheet_info(
    _: &mut World,
    _: &HandlerCtx,
    req: GetActivityShopSheetInfoReq,
) -> GetActivityShopSheetInfoRsp {
    GetActivityShopSheetInfoRsp {
        shop_type: req.shop_type,
        ..GetActivityShopSheetInfoRsp::default()
    }
}

/// Official `fillShopGoodsData`; `None` for hidden goods and a rotating row selling nothing.
pub(crate) fn goods_proto(world: &World, player: Entity, row: &ShopGoodsRow) -> Option<ShopGoods> {
    let view = view_of(world, player, row);
    if view.visible == Visibility::Hidden {
        return None;
    }
    let item = selling(world, row)?;

    let window = Window::of(row, *world.resource::<DailyRules>());
    let buy_limit = match view.remaining {
        Remaining::Unlimited => 0,
        Remaining::Left(_) => row.buy_limit,
    };
    let goods_item = ItemParam {
        item_id: item.0,
        count: row.item_count,
        ..ItemParam::default()
    };
    Some(ShopGoods {
        goods_item: Some(goods_item),
        cost_item_list: row.cost_items.iter().map(param).collect(),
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
        buy_limit,
        scoin: row.cost_scoin,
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
    use open_shen_proto::game::BuyGoodsParam;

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

        let req = GetShopReq {
            shop_type: PAIMON,
            ..GetShopReq::default()
        };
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
    fn get_shop_refuses_a_closed_or_unknown_shop() {
        let mut harness = Harness::new();
        harness.close_open_state(CITY_OPEN_STATE);
        let ctx = harness.ctx();

        let get = |harness: &mut Harness, shop_type| {
            let req = GetShopReq {
                shop_type,
                ..GetShopReq::default()
            };
            on_get_shop(&mut harness.world, &ctx, req).retcode
        };

        assert_eq!(get(&mut harness, CITY), Retcode::SHOP_NOT_OPEN.0);
        assert_eq!(get(&mut harness, 4242), Retcode::FAIL.0);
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
}
