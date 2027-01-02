//! Buying one goods row as a single transaction: every check first, then pay, grant and record.

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::cond::{self, CondKey, CondKind};
use open_shen_player_core::basic::daily::DailyRules;
use open_shen_player_core::basic::open_state::OpenStateId;
use open_shen_player_core::basic::props;
use open_shen_player_core::intent::RequestSave;
use open_shen_player_core::item::{self, ActionReason, Cost, CostToken, Currency, check_cost};
use open_shen_player_quest::api::is_quest_finished;
use open_shen_proto::game::{ActionReasonType, ShopGoods};
use open_shen_resources::{ResourcePack, ShopGoodsRow, ShopPrecondition, ShopRow, ShopTables};
use open_shen_types::{ItemCount, ItemId, Retcode, Uid, UnixMillis};

use super::goods::{
    self, GoodsCtx, GoodsView, Remaining, SHOP_TYPE_HOME, Visibility, choose_one_bought,
};
use super::rotate::selling_item;
use super::sheets::{activity_shop_closed, sheet_gate};
use super::watchers::{ShopBuy, report_buy};
use super::{GoodsRecord, HomeReads, ShopRecords, ShopRules};

const SHOP: ActionReasonType = ActionReasonType::SHOP;

/// A buy left every goods of the shop type at its limit, and the seam hands it to the quests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShopSoldOut {
    pub uid: Uid,
    pub shop_type: u32,
}

impl Event for ShopSoldOut {}

/// Checked and priced, so `apply_buy` runs it with no second check.
#[derive(Debug)]
pub struct BuyPlan {
    bought: ShopBuy,
    bought_before: u32,
    cost: CostToken,
    grant: Vec<ItemCount>,
    now: UnixMillis,
}

/// The view of `row` for `player` now, with its quest preconditions read from player-quest.
pub(crate) fn view_of(world: &World, player: Entity, row: &ShopGoodsRow) -> GoodsView {
    let records = world.get::<ShopRecords>(player);
    let record = records.and_then(|records| records.goods.get(&row.goods_id));
    let finished = |quest| is_quest_finished(world, player, quest);
    let region_done = |region| {
        let done = CondKey {
            kind: CondKind::TreasureHuntV4RegionDone,
            params: [region, 0],
        };
        cond::eval(world, player, done)
    };

    let gcg_level_reached = |level| {
        let reached = CondKey { kind: CondKind::GcgLevel, params: [level, 0] };
        cond::eval(world, player, reached)
    };

    let home = world.get_resource::<HomeReads>();
    let reads_rank =
        row.shop_type == SHOP_TYPE_HOME || row.precondition == ShopPrecondition::HomeLevel;
    let home = home.filter(|_| reads_rank);
    let home_level = home.map_or(0, |reads| (reads.level)(world, player));
    let data = &world.resource::<GameData>().0;
    let shop = data.shop().shops.get(row.shop_type);
    let cx = GoodsCtx {
        now: world.resource::<WallClock>().now(),
        player_level: props::level(world, player),
        home_level,
        choose_one_bought: choose_one_closed(world, records, row),
        scoin_discount_rate: shop.map_or(0, |shop| scoin_discount_rate(world, player, shop)),
        rules: *world.resource::<DailyRules>(),
        quest_finished: &finished,
        gcg_level_reached: &gcg_level_reached,
        treasure_hunt_region_done: &region_done,
        sheet_shown: sheet_gate(world, row).shows(),
        pre_goods_bought_out: pre_goods_bought_out(world, records, row, home_level),
    };

    goods::goods_view(row, record, &cx)
}

/// Whether the pre goods' preconditions hold, never so with no pre goods.
fn pre_goods_bought_out(
    world: &World,
    records: Option<&ShopRecords>,
    row: &ShopGoodsRow,
    home_level: u32,
) -> bool {
    let data = &world.resource::<GameData>().0;
    let goods = &data.shop().goods;
    let ids = goods::pre_goods_ids(goods, row);
    let now = world.resource::<WallClock>().now();
    let rules = *world.resource::<DailyRules>();
    let bought_out = |goods_id: u32| {
        let Some(pre) = goods.get(goods_id) else {
            return false;
        };
        let record = records.and_then(|records| records.goods.get(&goods_id));

        goods::bought_out(pre, record, home_level, now, rules)
    };

    !ids.is_empty() && ids.into_iter().all(bought_out)
}

/// The discount rate once the shop's city reputation reaches its level.
fn scoin_discount_rate(world: &World, player: Entity, shop: &ShopRow) -> u32 {
    if shop.city_id == 0 || shop.city_discount_level == 0 {
        return 0;
    }

    let reached = CondKey {
        kind: CondKind::CityReputationLevel,
        params: [shop.city_id, shop.city_discount_level],
    };

    if cond::eval(world, player, reached) {
        shop.scoin_discount_rate
    } else {
        0
    }
}

/// Whether any goods of `row`'s pick-one group was bought, false outside one.
fn choose_one_closed(world: &World, records: Option<&ShopRecords>, row: &ShopGoodsRow) -> bool {
    if row.choose_one_group_id == 0 {
        return false;
    }

    let data = &world.resource::<GameData>().0;
    let group = choose_one_group(data.shop(), row);
    let now = world.resource::<WallClock>().now();

    choose_one_bought(row, group, records, now, *world.resource::<DailyRules>())
}

/// `row`'s pick-one group by goods id, or `row` alone outside one.
pub(crate) fn choose_one_group<'a>(
    tables: &'a ShopTables,
    row: &'a ShopGoodsRow,
) -> Vec<&'a ShopGoodsRow> {
    if row.choose_one_group_id == 0 {
        return vec![row];
    }

    let goods = tables.goods.iter();
    let mut group: Vec<_> = goods
        .filter(|goods| goods.choose_one_group_id == row.choose_one_group_id)
        .collect();
    group.sort_by_key(|goods| goods.goods_id);

    group
}

/// The item `row` sells now, `None` for a rotating row that must not sell.
pub(crate) fn selling(world: &World, row: &ShopGoodsRow) -> Option<ItemId> {
    let data = &world.resource::<GameData>().0;
    let rotate = data.shop().rotate_list(row.rotate_id);
    let anchor = world.resource::<ShopRules>().rotate_anchor;
    let now = world.resource::<WallClock>().now();

    selling_item(row, &rotate, anchor, now, *world.resource::<DailyRules>())
}

/// A shop the pack lacks answers `FAIL`, a closed one `SHOP_NOT_OPEN`.
pub(crate) fn check_shop_open(
    world: &World,
    player: Entity,
    shop_type: u32,
) -> Result<(), Retcode> {
    if activity_shop_closed(world, shop_type) {
        return Err(Retcode::SHOP_NOT_OPEN);
    }

    let data = &world.resource::<GameData>().0;
    let shop = data.shop().shops.get(shop_type).ok_or(Retcode::FAIL)?;
    let open = shop.open_state == 0 || props::is_open(world, player, OpenStateId(shop.open_state));
    if open {
        Ok(())
    } else {
        Err(Retcode::SHOP_NOT_OPEN)
    }
}

/// Checks a purchase in order, the first failure answering.
///
/// A full bag is notified and nothing is paid.
pub fn check_buy(
    world: &mut World,
    player: Entity,
    shop_type: u32,
    client: &ShopGoods,
    count: u32,
) -> Result<BuyPlan, Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let row = check_listing(world, player, &data, shop_type, client)?;
    let shop_id = data
        .shop()
        .shops
        .get(shop_type)
        .map_or(0, |shop| shop.shop_id);

    let (item, view) = check_offer(world, player, row, client)?;
    check_count_and_price(row, &view, count, client)?;

    let cost = cost_of(row, view.scoin, count).ok_or(Retcode::GOODS_BUY_NUM_ERROR)?;
    let cost = check_cost(world, player, &cost, SHOP).map_err(|code| Retcode(code.0))?;
    let amount = row.item_count.checked_mul(count);
    let amount = amount.ok_or(Retcode::GOODS_BUY_NUM_ERROR)?;
    let grant = vec![ItemCount { item, count: amount }];
    item::check_grant(world, player, &grant, ActionReason::new(SHOP))
        .map_err(|code| Retcode(code.0))?;

    Ok(BuyPlan {
        bought: ShopBuy {
            shop_type,
            shop_id,
            goods_id: row.goods_id,
            item,
            material_type: data.item().materials.get(item).map(|row| row.material_type),
            count,
        },
        bought_before: view.bought,
        cost,
        grant,
        now: world.resource::<WallClock>().now(),
    })
}

/// Finds the client's goods in its shop, which must be open and the goods in range and gated in.
fn check_listing<'a>(
    world: &World,
    player: Entity,
    data: &'a ResourcePack,
    shop_type: u32,
    client: &ShopGoods,
) -> Result<&'a ShopGoodsRow, Retcode> {
    let row = data
        .shop()
        .goods
        .get(client.goods_id)
        .ok_or(Retcode::GOODS_NOT_EXIST)?;
    if row.shop_type != shop_type {
        return Err(Retcode::FAIL);
    }

    check_shop_open(world, player, shop_type)?;
    let level = props::level(world, player);
    let in_range = (row.min_player_level..=row.max_player_level).contains(&level);
    if !in_range || !sheet_gate(world, row).sells() {
        return Err(Retcode::FAIL);
    }

    Ok(row)
}

/// The item the goods sells now, which must match the client's and be on offer in time.
fn check_offer(
    world: &World,
    player: Entity,
    row: &ShopGoodsRow,
    client: &ShopGoods,
) -> Result<(ItemId, GoodsView), Retcode> {
    let item = selling(world, row).ok_or(Retcode::FAIL)?;
    if !item_matches(item, client) {
        return Err(Retcode::SHOP_CONTENT_NOT_MATCH);
    }

    let view = view_of(world, player, row);
    if view.visible == Visibility::Hidden {
        return Err(Retcode::GOODS_NOT_IN_TIME);
    }

    Ok((item, view))
}

/// The count must be in stock, the precondition met and the prices the client sent.
fn check_count_and_price(
    row: &ShopGoodsRow,
    view: &GoodsView,
    count: u32,
    client: &ShopGoods,
) -> Result<(), Retcode> {
    if count == 0 {
        return Err(Retcode::GOODS_BUY_NUM_ERROR);
    }

    if let Remaining::Left(left) = view.remaining
        && count > left
    {
        return Err(Retcode::GOODS_BUY_NUM_NOT_ENOUGH);
    }

    // The level range failed earlier, so a goods shown but not buyable fails its precondition.
    if view.visible == Visibility::Shown {
        return Err(Retcode::FAIL);
    }

    if !price_matches(row, view.scoin, client) {
        return Err(Retcode::SHOP_CONTENT_NOT_MATCH);
    }

    Ok(())
}

/// Compares the client's item, unless the client sends none.
fn item_matches(item: ItemId, client: &ShopGoods) -> bool {
    let sent_item = client.goods_item.as_ref().map_or(0, |goods| goods.item_id);
    sent_item == 0 || sent_item == item.0
}

/// Compares the client's prices, skipping a 0 coin price as 7.2 sends no Mora or Genesis one.
fn price_matches(row: &ShopGoodsRow, scoin: u32, client: &ShopGoods) -> bool {
    let coins = [
        (client.scoin, scoin),
        (client.hcoin, row.cost_hcoin),
        (client.mcoin, row.cost_mcoin),
    ];
    if coins
        .iter()
        .any(|&(sent, price)| sent != 0 && sent != price)
    {
        return false;
    }

    let mut sent: Vec<(u32, u32)> = client
        .cost_item_list
        .iter()
        .filter(|param| param.item_id != 0)
        .map(|param| (param.item_id, param.count))
        .collect();
    let mut price: Vec<(u32, u32)> = row
        .cost_items
        .iter()
        .map(|line| (line.item.0, line.count))
        .collect();
    sent.sort_unstable();
    price.sort_unstable();

    sent == price
}

/// The cost items and coin prices (Mora at `scoin`) times `count`, or `None` past the u32 range.
fn cost_of(row: &ShopGoodsRow, scoin: u32, count: u32) -> Option<Cost> {
    let coins = [
        (Currency::Mora, scoin),
        (Currency::Primogem, row.cost_hcoin),
        (Currency::Genesis, row.cost_mcoin),
    ];
    let coins = coins.into_iter().filter(|&(_, price)| price > 0);
    let lines =
        row.cost_items.iter().copied().chain(
            coins.map(|(currency, price)| ItemCount { item: currency.item_id(), count: price }),
        );

    let mut cost = Vec::new();
    for line in lines {
        cost.push(ItemCount {
            item: line.item,
            count: line.count.checked_mul(count)?,
        });
    }

    Some(Cost(cost))
}

/// Every goods row of the shop type at its buy limit now, or `None` for a type with no goods.
pub fn is_sold_out(world: &World, player: Entity, shop_type: u32) -> Option<bool> {
    let data = world.resource::<GameData>().0.clone();
    let mut rows = data
        .shop()
        .goods
        .iter()
        .filter(|row| row.shop_type == shop_type)
        .peekable();
    rows.peek()?;

    let at_limit = |row: &ShopGoodsRow| view_of(world, player, row).remaining == Remaining::Left(0);

    Some(rows.all(at_limit))
}

/// Pays, grants, counts the purchase and reports it, returning the goods id.
pub fn apply_buy(world: &mut World, player: Entity, plan: BuyPlan) -> u32 {
    let BuyPlan { bought, bought_before, cost, grant, now } = plan;
    item::pay(world, cost);
    item::grant(world, player, &grant, ActionReason::new(SHOP));

    let mut entity = world.entity_mut(player);
    let mut records = entity.entry::<ShopRecords>().or_default().into_mut();
    let last_buy = records.goods.get(&bought.goods_id).map(|old| old.last_buy);
    let record = GoodsRecord {
        bought: bought_before.saturating_add(bought.count),
        // Never back: a later cycle a rewind left the stamp in keeps holding this purchase.
        last_buy: last_buy.map_or(now, |last| last.max(now)),
    };

    records.goods.insert(bought.goods_id, record);

    report_buy(world, player, &bought);
    if let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) {
        if is_sold_out(world, player, bought.shop_type) == Some(true) {
            let shop_type = bought.shop_type;
            emit(world, ShopSoldOut { uid, shop_type });
        }
        request(world, RequestSave { uid });
    }

    bought.goods_id
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::basic::cond::CondFn;
    use open_shen_player_watcher::{WatcherConfig, WatcherId, WatcherKind};
    use open_shen_proto::game::{self, ItemParam};
    use open_shen_resources::{TypeName, WatcherTriggerType};

    use super::*;
    use crate::testing::*;

    fn client(goods_id: u32, harness: &Harness) -> ShopGoods {
        harness.client_goods(goods_id)
    }

    #[test]
    fn a_buy_pays_grants_and_counts_the_purchase() {
        let mut harness = Harness::new();
        harness.give(MORA, 1000);
        harness.give(GEM, 10);
        let goods = client(LIMITED, &harness);

        let plan = check_buy(&mut harness.world, harness.player, PAIMON, &goods, 2).unwrap();
        apply_buy(&mut harness.world, harness.player, plan);
        harness.settle();

        assert_eq!(harness.count(MORA), 1000 - 2 * 100);
        assert_eq!(harness.count(GEM), 10 - 2 * 3);
        assert_eq!(harness.count(LIMITED_ITEM), 2 * 2);
        assert_eq!(harness.record(LIMITED).map(|record| record.bought), Some(2));
    }

    #[test]
    fn music_game_book_goods_are_bought_with_its_coin() {
        let mut harness = Harness::new();
        let player = harness.player;
        harness.give(MUSIC_BOOK_COIN, 600);
        let goods = client(MUSIC_BOOK_GOODS, &harness);

        let plan = check_buy(&mut harness.world, player, MUSIC_BOOK_SHOP, &goods, 1).unwrap();
        apply_buy(&mut harness.world, player, plan);
        let again = check_buy(&mut harness.world, player, MUSIC_BOOK_SHOP, &goods, 1);

        assert_eq!(harness.count(MUSIC_BOOK_COIN), 0);
        assert_eq!(harness.count(CARD_A_ITEM), 1);
        let not_enough = game::Retcode::MUSIC_GAME_BOOK_COIN_NOT_ENOUGH;
        assert_eq!(again.err(), Some(Retcode(not_enough.0)));
    }

    #[test]
    fn pose_shop_goods_are_bought_with_the_pose_shop_coin() {
        let mut harness = Harness::new();
        let player = harness.player;
        harness.give(POSE_COIN, 1);
        let goods = client(POSE_GOODS, &harness);

        let plan = check_buy(&mut harness.world, player, POSE_SHOP, &goods, 1).unwrap();
        apply_buy(&mut harness.world, player, plan);
        let again = check_buy(&mut harness.world, player, POSE_SHOP, &goods, 1);

        assert_eq!(harness.count(POSE_COIN), 0);
        assert_eq!(harness.count(CARD_B_ITEM), 1);
        let not_enough = game::Retcode::ROLE_COMBAT_COIN_NOT_ENOUGH;
        assert_eq!(again.err(), Some(Retcode(not_enough.0)));
    }

    #[test]
    fn a_shop_sells_out_once_every_goods_of_it_is_at_its_limit() {
        let mut harness = Harness::new();
        harness.give(GEM, 10);
        let player = harness.player;
        let buy = |harness: &mut Harness, goods_id, count| {
            let goods = client(goods_id, harness);
            let plan = check_buy(&mut harness.world, player, SELL_OUT_SHOP, &goods, count).unwrap();
            apply_buy(&mut harness.world, player, plan);
        };

        let sold_out =
            |harness: &Harness, shop_type| is_sold_out(&harness.world, player, shop_type);

        let fresh = sold_out(&harness, SELL_OUT_SHOP);
        buy(&mut harness, SELL_OUT_A, 1);
        buy(&mut harness, SELL_OUT_B, 1);
        let one_left = sold_out(&harness, SELL_OUT_SHOP);
        buy(&mut harness, SELL_OUT_B, 1);

        assert_eq!(fresh, Some(false));
        assert_eq!(one_left, Some(false));
        assert_eq!(sold_out(&harness, SELL_OUT_SHOP), Some(true));
        assert_eq!(sold_out(&harness, CARD_SHOP), Some(false));
        assert_eq!(sold_out(&harness, 4000), None);
    }

    #[test]
    fn a_buy_at_a_rewound_clock_counts_for_the_later_cycle_it_holds() {
        let mut harness = Harness::new();
        harness.give(MORA, 10_000);
        harness.give(GEM, 100);
        let player = harness.player;
        let later = at("2026-11-19 12:00:00");
        let buy = |harness: &mut Harness, count| -> Result<(), Retcode> {
            let goods = client(LIMITED, harness);
            let plan = check_buy(&mut harness.world, player, PAIMON, &goods, count)?;
            apply_buy(&mut harness.world, player, plan);
            Ok(())
        };

        harness.set_now(later);
        buy(&mut harness, 2).unwrap();

        rewind_wall_clock(&mut harness.world, at("2026-11-18 13:00:00"));
        buy(&mut harness, 1).unwrap();
        harness.set_now(later);

        assert_eq!(buy(&mut harness, 3), Err(Retcode::GOODS_BUY_NUM_NOT_ENOUGH));
        assert_eq!(harness.record(LIMITED).unwrap().last_buy, later);
    }

    #[test]
    fn a_cost_mismatch_with_the_client_fails_with_content_not_match() {
        let mut harness = Harness::new();
        harness.give(MORA, 1000);
        harness.give(GEM, 10);
        let mut goods = client(LIMITED, &harness);
        goods.cost_item_list[0] = ItemParam { item_id: GEM.0, count: 1, ..ItemParam::default() };

        let refused = check_buy(&mut harness.world, harness.player, PAIMON, &goods, 1);

        assert_eq!(refused.unwrap_err(), Retcode::SHOP_CONTENT_NOT_MATCH);
    }

    #[test]
    fn buying_more_than_remaining_fails_with_buy_num_not_enough() {
        let mut harness = Harness::new();
        harness.give(MORA, 10_000);
        harness.give(GEM, 100);
        let goods = client(LIMITED, &harness);

        let refused = check_buy(&mut harness.world, harness.player, PAIMON, &goods, 6);
        let zero = check_buy(&mut harness.world, harness.player, PAIMON, &goods, 0);

        assert_eq!(refused.unwrap_err(), Retcode::GOODS_BUY_NUM_NOT_ENOUGH);
        assert_eq!(zero.unwrap_err(), Retcode::GOODS_BUY_NUM_ERROR);
    }

    #[test]
    fn a_rejected_buy_charges_nothing() {
        let mut harness = Harness::new();
        harness.give(MORA, 150);
        harness.give(GEM, 10);
        let goods = client(LIMITED, &harness);

        let refused = check_buy(&mut harness.world, harness.player, PAIMON, &goods, 2);

        assert_eq!(refused.unwrap_err(), Retcode::SCOIN_NOT_ENOUGH);
        assert_eq!((harness.count(MORA), harness.count(GEM)), (150, 10));
        assert_eq!(harness.record(LIMITED), None);
    }

    #[test]
    fn goods_of_another_shop_or_out_of_time_are_refused() {
        let mut harness = Harness::new();
        let player = harness.player;
        let mut refused = |shop_type, goods_id| {
            let goods = ShopGoods { goods_id, ..ShopGoods::default() };
            check_buy(&mut harness.world, player, shop_type, &goods, 1).unwrap_err()
        };

        assert_eq!(refused(CITY, LIMITED), Retcode::FAIL);
        assert_eq!(refused(PAIMON, EXPIRED), Retcode::GOODS_NOT_IN_TIME);
        assert_eq!(refused(PAIMON, HIGH_LEVEL), Retcode::FAIL);
    }

    #[test]
    fn goods_of_a_sheet_not_yet_open_are_not_sold_until_its_day() {
        let mut harness = Harness::new();
        harness.open_schedules(&[(
            ACTIVITY_SCHEDULE,
            "2026-11-16 10:00:00",
            "2026-11-30 04:00:00",
        )]);
        harness.give(GEM, 10);
        let player = harness.player;
        let check = |harness: &mut Harness, goods_id| {
            let gem = ItemParam { item_id: GEM.0, count: 1, ..ItemParam::default() };
            let goods = ShopGoods {
                goods_id,
                cost_item_list: vec![gem],
                ..ShopGoods::default()
            };

            check_buy(&mut harness.world, player, ACTIVITY_SHOP, &goods, 1).map(|_| ())
        };

        let first = check(&mut harness, ACTIVITY_GOODS);
        let later = check(&mut harness, LATER_GOODS);
        let previewed = check(&mut harness, PREVIEW_GOODS);
        harness.set_now(at("2026-11-23 04:00:00"));
        let later_on_its_day = check(&mut harness, LATER_GOODS);

        assert_eq!(first, Ok(()));
        assert_eq!((later, previewed), (Err(Retcode::FAIL), Err(Retcode::FAIL)));
        assert_eq!(later_on_its_day, Ok(()));
    }

    #[test]
    fn a_closed_shop_is_refused() {
        let mut harness = Harness::new();
        harness.close_open_state(CITY_OPEN_STATE);

        let closed = check_shop_open(&harness.world, harness.player, CITY);
        let unknown = check_shop_open(&harness.world, harness.player, 4242);

        assert_eq!(closed, Err(Retcode::SHOP_NOT_OPEN));
        assert_eq!(unknown, Err(Retcode::FAIL));
        assert_eq!(
            check_shop_open(&harness.world, harness.player, PAIMON),
            Ok(())
        );
    }

    #[test]
    fn a_buy_moves_the_shop_watchers() {
        let mut harness = Harness::new();
        harness.give(MORA, 1000);
        harness.give(GEM, 10);
        let goods = client(LIMITED, &harness);
        let item_id = WatcherId::new(WatcherKind::Achievement, 1);
        let per_buy = WatcherId::new(WatcherKind::Achievement, 2);
        let player = harness.player;
        let add = |harness: &mut Harness, id, kind, item: &str| {
            let config = WatcherConfig {
                trigger: TypeName::Known(kind),
                params: ["1001", item, "", "", ""].map(Box::from),
                progress: 10,
            };
            open_shen_player_watcher::add(&mut harness.world, player, id, &config);
        };

        add(
            &mut harness,
            item_id,
            WatcherTriggerType::BuyShopItemId,
            "9101",
        );
        add(&mut harness, per_buy, WatcherTriggerType::BuyShopGoods, "");

        let plan = check_buy(&mut harness.world, player, PAIMON, &goods, 2).unwrap();
        apply_buy(&mut harness.world, player, plan);
        harness.settle();

        let cur = |id| {
            open_shen_player_watcher::progress(&harness.world, player, id)
                .unwrap()
                .cur
        };

        assert_eq!((cur(item_id), cur(per_buy)), (2, 1));
    }

    #[test]
    fn a_realm_depot_goods_sells_from_its_trust_rank_and_past_its_base_limit_at_the_raised_one() {
        let mut harness = Harness::new();
        harness.give(REALM_CURRENCY, 10);
        let player = harness.player;
        let buy = |harness: &mut Harness, count| {
            let goods = ShopGoods {
                goods_id: DEPOT_GOODS,
                cost_item_list: vec![ItemParam {
                    item_id: REALM_CURRENCY.0,
                    count: 1,
                    ..ItemParam::default()
                }],
                ..ShopGoods::default()
            };

            let plan = check_buy(&mut harness.world, player, DEPOT, &goods, count)?;
            apply_buy(&mut harness.world, player, plan);

            Ok::<(), Retcode>(())
        };

        let homeless = buy(&mut harness, 1);
        harness.set_home_level(DEPOT_RAISED_AT - 1);
        let at_base = buy(&mut harness, 2);
        harness.set_home_level(DEPOT_RAISED_AT);
        let raised = buy(&mut harness, 2);

        assert_eq!(homeless, Err(Retcode::FAIL));
        assert_eq!(at_base, Err(Retcode::GOODS_BUY_NUM_NOT_ENOUGH));
        assert_eq!(raised, Ok(()));
        assert_eq!(buy(&mut harness, 2), Err(Retcode::GOODS_BUY_NUM_NOT_ENOUGH));
    }

    #[test]
    fn the_buy_count_and_limit_answer_before_a_failed_precondition() {
        let mut harness = Harness::new();
        harness.give(REALM_CURRENCY, 10);
        let player = harness.player;
        let goods = ShopGoods {
            goods_id: DEPOT_GOODS,
            cost_item_list: vec![ItemParam {
                item_id: REALM_CURRENCY.0,
                count: 1,
                ..ItemParam::default()
            }],
            ..ShopGoods::default()
        };

        let mut check = |count| check_buy(&mut harness.world, player, DEPOT, &goods, count);

        let none = check(0).unwrap_err();
        let over = check(2).unwrap_err();

        assert_eq!(none, Retcode::GOODS_BUY_NUM_ERROR);
        assert_eq!(over, Retcode::GOODS_BUY_NUM_NOT_ENOUGH);
    }

    #[test]
    fn a_card_game_level_goods_reads_the_player_s_level() {
        let mut harness = Harness::new();
        let level_2: CondFn = |_, _, [needed, _]| needed <= 2;
        cond::register_cond(&mut harness.world, CondKind::GcgLevel, level_2);
        let shown = |level: &str| {
            let row = ShopGoodsRow {
                precondition: ShopPrecondition::GcgLevel,
                precondition_param_list: vec![level.to_owned(), String::new()],
                max_player_level: 99,
                ..ShopGoodsRow::default()
            };

            view_of(&harness.world, harness.player, &row).visible
        };

        assert_eq!(shown("2"), Visibility::Buyable);
        assert_eq!(shown("3"), Visibility::Shown);
    }

    #[test]
    fn a_failed_precondition_answers_before_a_price_mismatch() {
        let mut harness = Harness::new();
        let goods = ShopGoods { goods_id: DEPOT_GOODS, ..ShopGoods::default() };

        let refused = check_buy(&mut harness.world, harness.player, DEPOT, &goods, 1);

        assert_eq!(refused.unwrap_err(), Retcode::FAIL);
    }

    #[test]
    fn a_sold_item_mismatch_answers_before_the_goods_window() {
        let mut harness = Harness::new();
        let goods = ShopGoods {
            goods_id: EXPIRED,
            goods_item: Some(ItemParam { item_id: GEM.0, count: 1, ..ItemParam::default() }),
            ..ShopGoods::default()
        };

        let refused = check_buy(&mut harness.world, harness.player, PAIMON, &goods, 1);

        assert_eq!(refused.unwrap_err(), Retcode::SHOP_CONTENT_NOT_MATCH);
    }

    #[test]
    fn the_rotating_goods_grant_the_item_on_sale_now() {
        let mut harness = Harness::new();
        harness.give(GEM, 10);
        let goods = client(ROTATING, &harness);
        assert_eq!(
            goods.goods_item.as_ref().map(|item| item.item_id),
            Some(ROTATE_LIST[1].0)
        );

        let plan = check_buy(&mut harness.world, harness.player, PAIMON, &goods, 1).unwrap();
        apply_buy(&mut harness.world, harness.player, plan);
        harness.settle();

        assert_eq!(harness.count(ROTATE_LIST[1]), 1);
    }
}
