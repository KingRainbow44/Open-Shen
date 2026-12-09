//! Recharge: the products listed, client purchases completed for free or refused, admin grants.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::DailyRules;
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
use open_shen_player_core::intent::RequestSave;
use open_shen_player_core::item::{self, ActionReason, Currency, add_mcoin, check_grant};
use open_shen_proto::game::{
    ActionReasonType, CardProductRewardNotify, OrderFinishNotify, PlayProduct,
    PlayerRechargeDataNotify, ProductPriceTier, RechargeReq, RechargeRsp, ShopCardProduct,
    ShopMcoinProduct, TakeResinCardDailyRewardReq, TakeResinCardDailyRewardRsp,
};
use open_shen_resources::{
    CardProductType, ItemUseOp, ProductCardRow, ProductPlayType, ResourcePack,
};
use open_shen_types::{ItemCount, ItemId, ItemLimitType, Retcode, UnixMillis};
use tracing::{debug, warn};

use crate::battle_pass;
use crate::send_to;
use crate::shop::{ShopRules, refresh};

/// The package and crystal mall tabs, the ones that list products.
pub const SHOP_TYPE_PACKAGE: u32 = 902;
pub const SHOP_TYPE_MCOIN: u32 = 903;

/// Not 0: the 7.2 client leaves the card's counts blank at 0.
const CARD_PRODUCT_TYPE_HCOIN: u32 = 1;

const PRODUCT_PARAM: &str = "CONST_VALUE_PRODUCT_PARAM";
/// Slot of the last crystal product refresh, in unix seconds.
const MCOIN_REFRESH_SLOT: usize = 4;

/// `BattlePass` is the admin unlock, and an order names its play product row as `Play`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Product {
    Mcoin { config_id: u32 },
    Card { config_id: u32 },
    BattlePass,
    Play { config_id: u32 },
}

/// One card's run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Card {
    pub expire: UnixMillis,
    pub last_reward: UnixMillis,
}

#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct Recharge {
    pub cards: BTreeMap<u32, Card>,
    /// Purchases by mcoin config id.
    ///
    /// Only the first carries `mcoinFirst`.
    pub mcoin_bought: BTreeMap<u32, u32>,
    /// When `mcoin_bought` was last cleared.
    pub mcoin_refreshed: UnixMillis,
}

/// The admin grant after its permission check, or a checked free order.
pub fn grant_product(world: &mut World, player: Entity, product: Product) -> Result<(), Retcode> {
    let data = world.resource::<GameData>().0.clone();
    if !product_exists(&data, product) {
        return Err(Retcode::FAIL);
    }

    refresh_mcoin_limits(world, player);
    card_daily_reward(world, player);

    match product {
        Product::Mcoin { config_id } => grant_mcoin(world, player, config_id),
        Product::Card { config_id } => grant_card(world, player, config_id),
        Product::BattlePass => battle_pass::unlock_paid(world, player),
        Product::Play { config_id } => grant_play(world, player, config_id),
    }
}

/// Looks the product up before anything touches the counts or the card days.
fn product_exists(data: &ResourcePack, product: Product) -> bool {
    let tables = data.shop();
    match product {
        Product::Mcoin { config_id } => tables.mcoin_products.get(config_id).is_some(),
        Product::Card { config_id } => tables
            .card_products
            .get(config_id)
            .is_some_and(|row| row.card_product_type == CardProductType::Hcoin),
        Product::BattlePass => true,
        Product::Play { config_id } => tables
            .play_products
            .get(config_id)
            .is_some_and(|row| row.play_type != ProductPlayType::Other),
    }
}

/// The base plus the first-purchase bonus or the later one.
fn grant_mcoin(world: &mut World, player: Entity, config_id: u32) -> Result<(), Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let row = data.shop().mcoin_products.get(config_id);
    let row = row.ok_or(Retcode::FAIL)?;

    let mut state = world.get::<Recharge>(player).cloned().unwrap_or_default();
    let bought = state.mcoin_bought.entry(config_id).or_default();
    let bonus = if *bought == 0 {
        row.mcoin_first
    } else {
        row.mcoin_non_first
    };
    *bought = bought.saturating_add(1);
    world.entity_mut(player).insert(state);

    let mcoin = row.mcoin_num.saturating_add(bonus);
    add_mcoin(world, player, mcoin);
    let card_days = welkin_remain_days(world, player);
    finish_order(world, player, config_id, mcoin, card_days);

    Ok(())
}

/// Past `totalLimitDays` it pays `replaceMcoinNum` crystals instead.
fn grant_card(world: &mut World, player: Entity, config_id: u32) -> Result<(), Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let row = data.shop().card_products.get(config_id);
    let row = row.filter(|row| row.card_product_type == CardProductType::Hcoin);
    let row = row.ok_or(Retcode::FAIL)?;
    let now = world.resource::<WallClock>().now();
    let rules = *world.resource::<DailyRules>();
    let mut state = world.get::<Recharge>(player).cloned().unwrap_or_default();
    let today = refresh::day_index(now, rules);
    let running = state.cards.get(&config_id).copied();
    let running = running.filter(|card| today < refresh::day_index(card.expire, rules));
    let past_limit = running.filter(|card| remain_days(*card, now, rules) > row.total_limit_days);
    if let Some(card) = past_limit {
        let card_days = remain_days(card, now, rules);
        add_mcoin(world, player, row.replace_mcoin_num);
        finish_order(world, player, config_id, row.replace_mcoin_num, card_days);
        return Ok(());
    }

    let days = u64::from(row.days) * DAY_MS;
    let renewed = match running {
        Some(card) => Card {
            expire: UnixMillis(card.expire.0.saturating_add(days)),
            ..card
        },
        None => Card {
            expire: UnixMillis(now.0.saturating_add(days)),
            last_reward: UnixMillis(0),
        },
    };

    state.cards.insert(config_id, renewed);
    world.entity_mut(player).insert(state);
    add_mcoin(world, player, row.mcoin_base);
    card_daily_reward(world, player);

    let rewarded = world.get::<Recharge>(player);
    let card = rewarded.and_then(|state| state.cards.get(&config_id).copied());
    let card = card.unwrap_or(renewed);
    let card_days = remain_days(card, now, rules);
    finish_order(world, player, config_id, row.mcoin_base, card_days);

    Ok(())
}

const DAY_MS: u64 = 86_400_000;

/// The order finishes with no crystals.
fn grant_play(world: &mut World, player: Entity, config_id: u32) -> Result<(), Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let row = data.shop().play_products.get(config_id);
    let row = row.ok_or(Retcode::FAIL)?;
    battle_pass::purchase::buy(world, player, row.play_type)?;

    let card_days = welkin_remain_days(world, player);
    finish_order(world, player, config_id, 0, card_days);

    Ok(())
}

/// Sends the order notify, then the save every grant asks for.
fn finish_order(world: &mut World, player: Entity, config_id: u32, mcoin: u32, card_days: u32) {
    let data = world.resource::<GameData>().0.clone();
    let product_id = data.shop().product_id(config_id).unwrap_or_default();
    let notify = OrderFinishNotify {
        product_id: product_id.to_owned(),
        card_product_remain_days: card_days,
        add_mcoin: mcoin,
        ..OrderFinishNotify::default()
    };

    send_to(world, player, notify);
    save(world, player);
}

/// The Welkin card's days left, 0 without one.
fn welkin_remain_days(world: &World, player: Entity) -> u32 {
    let data = &world.resource::<GameData>().0;
    let now = world.resource::<WallClock>().now();
    let rules = *world.resource::<DailyRules>();
    let state = world.get::<Recharge>(player);
    let mut cards = data.shop().card_products.iter();
    let welkin = cards.find(|row| row.card_product_type == CardProductType::Hcoin);
    let card = welkin.and_then(|row| state?.cards.get(&row.config_id).copied());

    card.map_or(0, |card| remain_days(card, now, rules))
}

/// Every purchase count clears once the const's time passes.
fn refresh_mcoin_limits(world: &mut World, player: Entity) {
    let data = world.resource::<GameData>().0.clone();
    let now = world.resource::<WallClock>().now();
    let mut state = world.get::<Recharge>(player).cloned().unwrap_or_default();
    if !mcoin_refresh_due(&state, &data, now) {
        return;
    }

    state.mcoin_bought.clear();
    state.mcoin_refreshed = now;
    world.entity_mut(player).insert(state);
}

/// Whether the const time is newer than the last clear and already passed.
///
/// Never due without the const.
fn mcoin_refresh_due(state: &Recharge, data: &ResourcePack, now: UnixMillis) -> bool {
    let refresh_s = data
        .item()
        .const_values
        .u32_at(PRODUCT_PARAM, MCOIN_REFRESH_SLOT);
    let refresh = refresh_s.map(|secs| UnixMillis(u64::from(secs) * 1000));

    refresh.is_some_and(|at| at > state.mcoin_refreshed && at <= now)
}

fn save(world: &mut World, player: Entity) {
    if let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) {
        request(world, RequestSave { uid });
    }
}

/// The claim days left, today's counted until it is claimed.
pub fn remain_days(card: Card, now: UnixMillis, rules: DailyRules) -> u32 {
    let today = refresh::day_index(now, rules);
    let next_claim = today.max(refresh::day_index(card.last_reward, rules) + 1);
    let left = refresh::day_index(card.expire, rules) - next_claim;

    u32::try_from(left.max(0)).unwrap_or(u32::MAX)
}

/// A claim stamped at a later clock blocks until its own day has passed.
fn claimed_today(card: Card, now: UnixMillis, rules: DailyRules) -> bool {
    refresh::day_index(card.last_reward, rules) >= refresh::day_index(now, rules)
}

/// 661, the one top-up refusal the 7.2 client singles out.
const REFUSED_TOP_UP: Retcode = Retcode::RESIN_EXCEED_LIMIT;

/// Checks the recharge, then runs its order at once and free, or 661 when `free_recharge` is off.
pub(crate) fn on_recharge(world: &mut World, ctx: &HandlerCtx, req: RechargeReq) {
    let player = ctx.player;
    if !world.resource::<ShopRules>().free_recharge {
        let rsp = RechargeRsp {
            retcode: REFUSED_TOP_UP.0,
            ..RechargeRsp::default()
        };
        world.resource_mut::<Outbox>().respond(ctx, rsp);
        return;
    }

    refresh_mcoin_limits(world, player);

    let checked = check_order(world, player, &req);
    let rsp = RechargeRsp {
        product_id: requested_id(&req).to_owned(),
        retcode: checked.err().unwrap_or(Retcode::SUCC).0,
        ..RechargeRsp::default()
    };

    world.resource_mut::<Outbox>().respond(ctx, rsp);

    let Ok(product) = checked else {
        return;
    };

    if let Err(code) = grant_product(world, player, product) {
        warn!("free order {product:?} refused after its check: {code:?}");
    }
}

/// The reply names the client's product, refused or not.
fn requested_id(req: &RechargeReq) -> &str {
    let ids = [
        req.mcoin_product
            .as_ref()
            .map(|product| &product.product_id),
        req.card_product.as_ref().map(|product| &product.product_id),
        req.play_product.as_ref().map(|product| &product.product_id),
        req.concert_product
            .as_ref()
            .map(|product| &product.product_id),
    ];
    let mut ids = ids.into_iter().flatten();

    ids.find(|id| !id.is_empty()).map_or("", String::as_str)
}

/// Checks the recharge, refusing a concert product since it has no table here.
fn check_order(world: &mut World, player: Entity, req: &RechargeReq) -> Result<Product, Retcode> {
    let mcoin = req.mcoin_product.as_ref();
    if let Some(mcoin) = mcoin.filter(|mcoin| !mcoin.product_id.is_empty()) {
        return check_mcoin(world, player, mcoin);
    }

    let card = req.card_product.as_ref();
    if let Some(card) = card.filter(|card| !card.product_id.is_empty()) {
        return check_card(world, player, card);
    }

    let play = req.play_product.as_ref();
    if let Some(play) = play.filter(|play| !play.product_id.is_empty()) {
        return check_play(world, player, play);
    }

    Err(Retcode::FAIL)
}

/// The client's copy of the row and of the purchase count must match ours.
fn check_mcoin(
    world: &World,
    player: Entity,
    client: &ShopMcoinProduct,
) -> Result<Product, Retcode> {
    let data = &world.resource::<GameData>().0;
    let tables = data.shop();
    let config_id = tables.config_id(&client.product_id).ok_or(Retcode::FAIL)?;
    let row = tables.mcoin_products.get(config_id).ok_or(Retcode::FAIL)?;
    let state = world.get::<Recharge>(player);
    let bought = state.and_then(|state| state.mcoin_bought.get(&config_id).copied());

    let ours = (row.mcoin_num, row.mcoin_non_first, row.mcoin_first);
    let theirs = (
        client.mcoin_base,
        client.mcoin_non_first,
        client.mcoin_first,
    );
    let same_row = client.price_tier == row.price_tier && ours == theirs;
    if !same_row || client.bought_num != bought.unwrap_or(0) {
        return Err(Retcode::FAIL);
    }

    Ok(Product::Mcoin { config_id })
}

/// A run already past `totalLimitDays` is refused.
fn check_card(world: &World, player: Entity, client: &ShopCardProduct) -> Result<Product, Retcode> {
    let data = &world.resource::<GameData>().0;
    let tables = data.shop();
    let config_id = tables.config_id(&client.product_id).ok_or(Retcode::FAIL)?;
    let row = tables.card_products.get(config_id);
    let row = row.filter(|row| row.card_product_type == CardProductType::Hcoin);
    let row = row.ok_or(Retcode::FAIL)?;
    let ours = (row.mcoin_base, row.hcoin_per_day);
    let theirs = (client.mcoin_base, client.hcoin_per_day);
    if client.price_tier != row.price_tier || ours != theirs {
        return Err(Retcode::FAIL);
    }

    let now = world.resource::<WallClock>().now();
    let rules = *world.resource::<DailyRules>();
    let state = world.get::<Recharge>(player);
    let card = state.and_then(|state| state.cards.get(&config_id).copied());
    if card.is_some_and(|card| remain_days(card, now, rules) > row.total_limit_days) {
        return Err(Retcode::FAIL);
    }

    Ok(Product::Card { config_id })
}

/// The tier must match, then the pass is checked on the schedule the client names.
fn check_play(world: &mut World, player: Entity, client: &PlayProduct) -> Result<Product, Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let tables = data.shop();
    let config_id = tables.config_id(&client.product_id).ok_or(Retcode::FAIL)?;
    let row = tables.play_products.get(config_id).ok_or(Retcode::FAIL)?;
    if client.price_tier != row.price_tier {
        return Err(Retcode::FAIL);
    }

    battle_pass::purchase::check_purchase(world, player, client.schedule_id, row.play_type)?;

    Ok(Product::Play { config_id })
}

/// No resin card product exists in the 7.2 data.
pub(crate) fn on_take_resin_card_daily_reward(
    _: &mut World,
    _: &HandlerCtx,
    req: TakeResinCardDailyRewardReq,
) -> TakeResinCardDailyRewardRsp {
    TakeResinCardDailyRewardRsp {
        retcode: Retcode::FAIL.0,
        product_config_id: req.product_config_id,
        ..TakeResinCardDailyRewardRsp::default()
    }
}

pub(crate) fn on_login(world: &mut World, player: Entity) {
    refresh_mcoin_limits(world, player);
    card_daily_reward(world, player);
}

pub(crate) fn on_player_event(world: &mut World, event: &PlayerEvent) {
    match event.kind {
        PlayerEventKind::DailyRefresh { .. } => {
            refresh_mcoin_limits(world, event.player);
            card_daily_reward(world, event.player);
        }
        PlayerEventKind::ItemUsed { item, count } => on_item_used(world, event.player, item, count),
        _ => {}
    }
}

/// One Welkin card run per item, as a purchase: the item is already gone, so a failure only logs.
fn on_item_used(world: &mut World, player: Entity, item: ItemId, count: u32) {
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.item().materials.get(item) else {
        return;
    };
    if !row
        .item_use
        .iter()
        .any(|item_use| item_use.use_op == ItemUseOp::GainCardProduct)
    {
        return;
    }

    let mut cards = data.shop().card_products.iter();
    let Some(welkin) = cards.find(|row| row.card_product_type == CardProductType::Hcoin) else {
        warn!("item {item} used with no Welkin card row");
        return;
    };

    for _ in 0..count {
        if let Err(retcode) =
            grant_product(world, player, Product::Card { config_id: welkin.config_id })
        {
            warn!("item {item} used but its Welkin card failed: {retcode:?}");
        }
    }
}

/// Each running card's primogems, once a day.
pub(crate) fn card_daily_reward(world: &mut World, player: Entity) {
    let Some(mut state) = world.get::<Recharge>(player).cloned() else {
        return;
    };

    let data = world.resource::<GameData>().0.clone();
    let now = world.resource::<WallClock>().now();
    let rules = *world.resource::<DailyRules>();
    let reason = ActionReason::limited(
        ActionReasonType::RECHARGE_CARD_DAILY,
        ItemLimitType::MONTH_CARD,
    );

    let mut rewarded = false;
    for (&config_id, card) in &mut state.cards {
        let Some(row) = data.shop().card_products.get(config_id) else {
            continue;
        };

        let claimed = claimed_today(*card, now, rules);
        let idle = remain_days(*card, now, rules) == 0;
        if row.card_product_type != CardProductType::Hcoin || claimed || idle {
            continue;
        }

        let line = [ItemCount {
            item: Currency::Primogem.item_id(),
            count: row.hcoin_per_day,
        }];

        if check_grant(world, player, &line, reason).is_err() {
            debug!("card {config_id} daily reward skipped: the bag cannot take it");
            continue;
        }

        item::grant(world, player, &line, reason);
        card.last_reward = now;
        rewarded = true;
        let notify = CardProductRewardNotify {
            product_id: data
                .shop()
                .product_id(config_id)
                .unwrap_or_default()
                .to_owned(),
            hcoin: row.hcoin_per_day,
            remain_days: remain_days(*card, now, rules),
            ..CardProductRewardNotify::default()
        };

        send_to(world, player, notify);
    }

    if rewarded {
        world.entity_mut(player).insert(state);
        save(world, player);
    }
}

/// Sends the recharge data in the login burst.
///
/// The 7.2 client asks the sdk for prices only after this.
pub(crate) fn notify_all(world: &mut World, player: Entity) {
    let notify = recharge_data(world, player);
    send_to(world, player, notify);
}

/// Sends every product, plus the battle pass products whose price the 7.2 client reads here.
fn recharge_data(world: &World, player: Entity) -> PlayerRechargeDataNotify {
    let data = &world.resource::<GameData>().0;
    let tables = data.shop();
    let mcoin = tables.mcoin_products.iter();
    let mcoin = mcoin.map(|row| (row.config_id, row.price_tier.as_str()));
    let card = tables.card_products.iter();
    let card = card.map(|row| (row.config_id, row.price_tier.as_str()));
    let play = tables.battle_pass_products();
    let play = play.map(|row| (row.config_id, row.price_tier.as_str()));
    let rows = mcoin.chain(card).chain(play);
    let tiers = product_tiers(rows, |config_id| tables.product_id(config_id));

    PlayerRechargeDataNotify {
        product_price_tier_list: tiers
            .into_iter()
            .map(|(product_id, price_tier)| ProductPriceTier {
                product_id: product_id.to_owned(),
                price_tier: price_tier.to_owned(),
                ..ProductPriceTier::default()
            })
            .collect(),
        card_product_remain_days: welkin_remain_days(world, player),
        ..PlayerRechargeDataNotify::default()
    }
}

/// By product id.
///
/// A row without one is skipped and the first row wins a shared id.
fn product_tiers<'a>(
    rows: impl Iterator<Item = (u32, &'a str)>,
    product_id: impl Fn(u32) -> Option<&'a str>,
) -> BTreeMap<&'a str, &'a str> {
    let mut tiers = BTreeMap::new();
    for (config_id, price_tier) in rows {
        if let Some(product_id) = product_id(config_id) {
            tiers.entry(product_id).or_insert(price_tier);
        }
    }

    tiers
}

/// Each row's amounts and the player's purchases of it.
pub(crate) fn mcoin_products(
    world: &World,
    player: Entity,
    listed: impl Fn(u32) -> bool,
) -> Vec<ShopMcoinProduct> {
    let data = &world.resource::<GameData>().0;
    let tables = data.shop();
    let now = world.resource::<WallClock>().now();
    let state = world.get::<Recharge>(player);
    // Listed after the limit refresh, so a due clear already shows.
    let state = state.filter(|state| !mcoin_refresh_due(state, data, now));
    let bought = |config_id: u32| state.and_then(|state| state.mcoin_bought.get(&config_id));
    let rows = tables.mcoin_products.iter();
    let rows = rows.filter(|row| listed(row.config_id));

    rows.map(|row| ShopMcoinProduct {
        product_id: tables
            .product_id(row.config_id)
            .unwrap_or_default()
            .to_owned(),
        price_tier: row.price_tier.clone(),
        mcoin_base: row.mcoin_num,
        mcoin_first: row.mcoin_first,
        mcoin_non_first: row.mcoin_non_first,
        bought_num: bought(row.config_id).copied().unwrap_or(0),
        ..ShopMcoinProduct::default()
    })
    .collect()
}

pub(crate) fn card_products(
    world: &World,
    player: Entity,
    listed: impl Fn(u32) -> bool,
) -> Vec<ShopCardProduct> {
    let data = &world.resource::<GameData>().0;
    let tables = data.shop();
    let now = world.resource::<WallClock>().now();
    let rules = *world.resource::<DailyRules>();
    let state = world.get::<Recharge>(player);
    let remain = |row: &ProductCardRow| {
        let card = state.and_then(|state| state.cards.get(&row.config_id));
        card.map_or(0, |card| remain_days(*card, now, rules))
    };

    let hcoin = tables
        .card_products
        .iter()
        .filter(|row| row.card_product_type == CardProductType::Hcoin && listed(row.config_id));

    hcoin
        .map(|row| ShopCardProduct {
            product_id: tables
                .product_id(row.config_id)
                .unwrap_or_default()
                .to_owned(),
            price_tier: row.price_tier.clone(),
            mcoin_base: row.mcoin_base,
            hcoin_per_day: row.hcoin_per_day,
            days: row.days,
            remain_reward_days: remain(row),
            card_product_type: CARD_PRODUCT_TYPE_HCOIN,
            ..ShopCardProduct::default()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::event::emit_player;
    use open_shen_proto::Packet;
    use open_shen_proto::game::{BattlePassBuySuccNotify, RechargeReq};

    use super::*;
    use crate::battle_pass::Track;
    use crate::testing::*;

    const PRIMOGEM: open_shen_types::ItemId = Currency::Primogem.item_id();
    const GENESIS: open_shen_types::ItemId = Currency::Genesis.item_id();

    fn grant_card(harness: &mut Harness) -> Result<(), Retcode> {
        let player = harness.player;
        let granted = grant_product(
            &mut harness.world,
            player,
            Product::Card { config_id: CARD },
        );
        harness.settle();

        granted
    }

    fn grant_mcoin(harness: &mut Harness) -> Result<(), Retcode> {
        let player = harness.player;
        let granted = grant_product(
            &mut harness.world,
            player,
            Product::Mcoin { config_id: MCOIN },
        );
        harness.settle();

        granted
    }

    fn daily_refresh(harness: &mut Harness, now: &str) {
        harness.set_now(at(now));
        let player = harness.player;
        emit_player(
            &mut harness.world,
            player,
            PlayerEventKind::DailyRefresh { boundaries: 1 },
        );
        harness.settle();
    }

    fn card(harness: &Harness) -> Card {
        harness.world.get::<Recharge>(harness.player).unwrap().cards[&CARD]
    }

    /// The reply, and everything sent, the reply included.
    fn top_up(harness: &mut Harness, req: RechargeReq) -> (RechargeRsp, Vec<Packet>) {
        let ctx = harness.ctx();
        on_recharge(&mut harness.world, &ctx, req);
        harness.settle();

        let sent = harness.sent();
        let mut replies = sent.iter().cloned();
        let rsp = replies.find_map(|packet| RechargeRsp::try_from(packet).ok());

        (rsp.expect("a recharge reply"), sent)
    }

    /// The crystal pack as the mall lists it, which is what a client sends back.
    fn client_mcoin(harness: &Harness) -> RechargeReq {
        let listed = mcoin_products(&harness.world, harness.player, |_| true);
        RechargeReq {
            mcoin_product: listed.into_iter().next(),
            ..RechargeReq::default()
        }
    }

    fn client_card(harness: &Harness) -> RechargeReq {
        let listed = card_products(&harness.world, harness.player, |_| true);
        RechargeReq {
            card_product: listed.into_iter().next(),
            ..RechargeReq::default()
        }
    }

    fn client_play(product_id: &str, price_tier: &str, schedule_id: u32) -> RechargeReq {
        let play = PlayProduct {
            product_id: product_id.to_owned(),
            price_tier: price_tier.to_owned(),
            schedule_id,
            ..PlayProduct::default()
        };
        RechargeReq { play_product: Some(play), ..RechargeReq::default() }
    }

    fn in_season() -> Harness {
        let mut harness = Harness::new();
        harness.open_season(SEASON, SCHEDULE);
        harness.sent();

        harness
    }

    #[test]
    fn a_top_up_with_free_recharge_off_is_refused_with_the_code_the_7_2_client_singles_out() {
        let mut harness = Harness::new();
        harness.world.resource_mut::<ShopRules>().free_recharge = false;
        let req = client_mcoin(&harness);

        let (rsp, sent) = top_up(&mut harness, req);

        assert_eq!(rsp.retcode, 661);
        assert!(rsp.product_id.is_empty());
        assert_eq!((sent.len(), harness.count(GENESIS)), (1, 0));
    }

    #[test]
    fn a_free_crystal_pack_pays_the_first_purchase_bonus_then_the_normal_one() {
        let mut harness = Harness::new();
        let first_req = client_mcoin(&harness);
        let (first, sent) = top_up(&mut harness, first_req);
        let after_first = harness.count(GENESIS);
        let second_req = client_mcoin(&harness);

        let (second, _) = top_up(&mut harness, second_req);

        assert_eq!(
            (first.retcode, first.product_id.as_str()),
            (0, "mcoin_product")
        );
        assert_eq!(second.retcode, 0);
        assert_eq!((after_first, harness.count(GENESIS)), (600, 930));
        assert!(matches!(sent[0], Packet::RechargeRsp(_)));
        let finish = sent
            .into_iter()
            .find_map(|packet| OrderFinishNotify::try_from(packet).ok());
        assert_eq!(finish.map(|finish| finish.add_mcoin), Some(600));
    }

    #[test]
    fn a_crystal_pack_bought_from_a_stale_page_is_refused() {
        let mut harness = Harness::new();
        let stale = client_mcoin(&harness);
        top_up(&mut harness, stale.clone());

        let (rsp, sent) = top_up(&mut harness, stale);

        assert_eq!(rsp.retcode, Retcode::FAIL.0);
        assert_eq!(rsp.product_id, "mcoin_product");
        assert_eq!((sent.len(), harness.count(GENESIS)), (1, 600));
    }

    #[test]
    fn a_free_welkin_runs_the_card_and_pays_its_crystals_and_todays_primogems() {
        let mut harness = Harness::new();
        let req = client_card(&harness);

        let (rsp, _) = top_up(&mut harness, req);

        assert_eq!((rsp.retcode, rsp.product_id.as_str()), (0, CARD_PRODUCT));
        assert_eq!((harness.count(GENESIS), harness.count(PRIMOGEM)), (300, 90));
        assert_eq!(card(&harness).expire, at("2026-12-18 12:00:00"));
    }

    #[test]
    fn a_free_welkin_past_the_total_limit_is_refused_rather_than_replaced() {
        let mut harness = Harness::new();
        for _ in 0..7 {
            grant_card(&mut harness).unwrap();
        }

        let req = client_card(&harness);

        let (rsp, _) = top_up(&mut harness, req);

        assert_eq!(rsp.retcode, Retcode::FAIL.0);
        assert_eq!(harness.count(GENESIS), 7 * 300);
    }

    #[test]
    fn a_free_gnostic_hymn_unlocks_the_paid_track_once() {
        let mut harness = in_season();
        let hymn = || client_play(BP_NORMAL_PRODUCT, "Tier_10", SCHEDULE);

        let (rsp, sent) = top_up(&mut harness, hymn());
        let (again, _) = top_up(&mut harness, hymn());

        assert_eq!(
            (rsp.retcode, rsp.product_id.as_str()),
            (0, BP_NORMAL_PRODUCT)
        );
        assert_eq!(again.retcode, Retcode::BATTLE_PASS_HAS_BUYED.0);
        assert_eq!(
            (harness.pass().track, harness.pass().extra_taken),
            (Track::Paid, false)
        );
        let finish = sent
            .into_iter()
            .find_map(|packet| OrderFinishNotify::try_from(packet).ok())
            .expect("an order finish notify");
        assert_eq!(
            (finish.product_id.as_str(), finish.add_mcoin),
            (BP_NORMAL_PRODUCT, 0)
        );
    }

    #[test]
    fn a_free_gnostic_chorus_unlocks_the_paid_track_with_its_points_and_reward() {
        let mut harness = in_season();
        let chorus = client_play(BP_EXTRA_PRODUCT, "Tier_20", SCHEDULE);

        let (rsp, sent) = top_up(&mut harness, chorus);

        let pass = harness.pass();
        assert_eq!(rsp.retcode, 0);
        assert_eq!((pass.track, pass.extra_taken), (Track::Paid, true));
        assert_eq!((pass.level, pass.point), (1, 500));
        assert_eq!(harness.count(GEM), 7);
        let bought = sent
            .into_iter()
            .find_map(|packet| BattlePassBuySuccNotify::try_from(packet).ok())
            .expect("a battle pass purchase notify");
        assert_eq!(
            (bought.add_point, bought.item_list.len()),
            (EXTRA_POINTS, 1)
        );
        assert_eq!(bought.item_list[0].count, 7);
    }

    #[test]
    fn the_upgrade_needs_the_hymn_and_adds_the_chorus_once() {
        let mut harness = in_season();
        let upgrade = || client_play(BP_UPGRADE_PRODUCT, "Tier_12", SCHEDULE);

        let (early, _) = top_up(&mut harness, upgrade());
        top_up(
            &mut harness,
            client_play(BP_NORMAL_PRODUCT, "Tier_10", SCHEDULE),
        );
        let (upgraded, _) = top_up(&mut harness, upgrade());
        let (again, _) = top_up(&mut harness, upgrade());

        assert_eq!(early.retcode, Retcode::FAIL.0);
        assert_eq!(upgraded.retcode, 0);
        assert_eq!(again.retcode, Retcode::BATTLE_PASS_HAS_BUYED.0);
        assert!(harness.pass().extra_taken);
        assert_eq!(harness.count(GEM), 7);
    }

    #[test]
    fn a_pass_with_no_season_another_schedule_a_wrong_tier_or_a_discount_type_is_refused() {
        let mut idle = Harness::new();
        let mut harness = in_season();
        let hymn =
            |price_tier, schedule_id| client_play(BP_NORMAL_PRODUCT, price_tier, schedule_id);

        let (no_season, _) = top_up(&mut idle, hymn("Tier_10", SCHEDULE));
        let (other_schedule, _) = top_up(&mut harness, hymn("Tier_10", OLD_SCHEDULE));
        let (wrong_tier, _) = top_up(&mut harness, hymn("Tier_12", SCHEDULE));
        let discount = client_play(BP_NORMAL_DISCOUNT_PRODUCT, "Tier_bp_5", SCHEDULE);
        let (discounted, _) = top_up(&mut harness, discount);

        assert_eq!(no_season.retcode, Retcode::BATTLE_PASS_NO_SCHEDULE.0);
        assert_eq!(other_schedule.retcode, Retcode::BATTLE_PASS_NO_SCHEDULE.0);
        assert_eq!(wrong_tier.retcode, Retcode::FAIL.0);
        assert_eq!(discounted.retcode, Retcode::FAIL.0);
        assert_eq!(harness.pass().track, Track::Free);
    }

    #[test]
    fn a_card_grant_runs_the_card_and_gives_its_crystals_and_todays_primogems() {
        let mut harness = Harness::new();

        grant_card(&mut harness).unwrap();

        assert_eq!((harness.count(GENESIS), harness.count(PRIMOGEM)), (300, 90));
        assert_eq!(card(&harness).expire, at("2026-12-18 12:00:00"));
        let sent = harness.sent();
        let reward = sent
            .iter()
            .position(|packet| matches!(packet, Packet::CardProductRewardNotify(_)));
        let finish = sent
            .iter()
            .position(|packet| matches!(packet, Packet::OrderFinishNotify(_)));
        assert!(reward.is_some() && reward < finish);
        let Some(Packet::OrderFinishNotify(finish)) = finish.map(|at| &sent[at]) else {
            panic!("an order finish notify expected");
        };

        assert_eq!(finish.product_id, CARD_PRODUCT);
        assert_eq!(
            (finish.add_mcoin, finish.card_product_remain_days),
            (300, 29)
        );
    }

    #[test]
    fn using_the_welkin_item_runs_the_card_once_per_item() {
        let mut harness = Harness::new();
        let player = harness.player;
        let used = PlayerEventKind::ItemUsed { item: WELKIN_ITEM, count: 2 };
        emit_player(&mut harness.world, player, used);
        harness.settle();

        assert_eq!((harness.count(GENESIS), harness.count(PRIMOGEM)), (600, 90));
        assert_eq!(card(&harness).expire, at("2027-01-17 12:00:00"));
    }

    #[test]
    fn a_card_renewed_the_day_before_its_expiry_day_pays_that_day_once() {
        let mut harness = Harness::new();
        grant_card(&mut harness).unwrap();
        daily_refresh(&mut harness, "2026-12-17 05:00:00");

        grant_card(&mut harness).unwrap();

        assert_eq!(harness.count(PRIMOGEM), 180);
        assert_eq!(card(&harness).expire, at("2027-01-17 12:00:00"));
    }

    #[test]
    fn the_card_daily_reward_is_granted_once_per_reset_day() {
        let mut harness = Harness::new();
        grant_card(&mut harness).unwrap();
        harness.sent();

        daily_refresh(&mut harness, "2026-11-19 04:00:00");
        daily_refresh(&mut harness, "2026-11-19 12:00:00");

        assert_eq!(harness.count(PRIMOGEM), 180);
        let rewards = harness.sent_of::<CardProductRewardNotify>();
        assert_eq!(rewards.len(), 1);
        assert_eq!((rewards[0].hcoin, rewards[0].remain_days), (90, 28));
    }

    #[test]
    fn a_claim_at_a_later_clock_blocks_a_relog_after_the_clock_went_back() {
        let mut harness = Harness::new();
        grant_card(&mut harness).unwrap();
        harness.set_now(at("2026-11-19 12:00:00"));
        harness.login();
        let shifted = welkin_remain_days(&harness.world, harness.player);
        let restarted = WallClock::new(at("2026-11-18 13:00:00"));
        harness.world.insert_resource(restarted);

        harness.relog();

        assert_eq!(harness.count(PRIMOGEM), 180);
        let rewound = welkin_remain_days(&harness.world, harness.player);
        assert_eq!((shifted, rewound), (28, 28));
    }

    #[test]
    fn a_claim_at_a_later_clock_blocks_through_that_day_after_a_live_rewind() {
        let mut harness = Harness::new();
        grant_card(&mut harness).unwrap();
        daily_refresh(&mut harness, "2026-11-19 12:00:00");
        harness.sent();

        rewind_wall_clock(&mut harness.world, at("2026-11-18 13:00:00"));
        harness.settle();
        daily_refresh(&mut harness, "2026-11-18 13:00:00");
        let rewards = harness.sent_of::<CardProductRewardNotify>();
        let listed = card_products(&harness.world, harness.player, |_| true);
        daily_refresh(&mut harness, "2026-11-19 12:00:00");
        let on_the_claimed_day = harness.count(PRIMOGEM);
        daily_refresh(&mut harness, "2026-11-20 05:00:00");

        assert!(rewards.is_empty());
        assert_eq!(listed[0].remain_reward_days, 28);
        assert_eq!((on_the_claimed_day, harness.count(PRIMOGEM)), (180, 270));
    }

    #[test]
    fn an_expired_card_gives_nothing_and_a_new_grant_starts_over() {
        let mut harness = Harness::new();
        grant_card(&mut harness).unwrap();

        daily_refresh(&mut harness, "2026-12-19 04:00:00");
        let before = harness.count(PRIMOGEM);
        grant_card(&mut harness).unwrap();

        assert_eq!(before, 90);
        assert_eq!(card(&harness).expire, at("2027-01-18 04:00:00"));
    }

    #[test]
    fn a_card_grant_past_the_total_limit_gives_its_replacement_crystals() {
        let mut harness = Harness::new();
        for _ in 0..7 {
            grant_card(&mut harness).unwrap();
        }

        harness.sent();

        let replaced = grant_card(&mut harness);

        assert_eq!(replaced, Ok(()));
        assert_eq!(card(&harness).expire, at("2027-06-16 12:00:00"));
        assert_eq!(harness.count(GENESIS), 7 * 300 + 330);
        let finish = harness.sent_of::<OrderFinishNotify>();
        assert_eq!(finish.len(), 1);
        assert_eq!(
            (finish[0].add_mcoin, finish[0].card_product_remain_days),
            (330, 209)
        );
    }

    #[test]
    fn a_card_grant_past_the_total_limit_still_pays_the_unclaimed_days_primogems() {
        let mut harness = Harness::new();
        for _ in 0..7 {
            grant_card(&mut harness).unwrap();
        }

        harness.set_now(at("2026-11-19 12:00:00"));
        harness.sent();

        grant_card(&mut harness).unwrap();

        assert_eq!(harness.count(PRIMOGEM), 180);
        assert_eq!(harness.count(GENESIS), 7 * 300 + 330);
        let finish = harness.sent_of::<OrderFinishNotify>();
        assert_eq!(
            (finish[0].add_mcoin, finish[0].card_product_remain_days),
            (330, 208)
        );
    }

    #[test]
    fn an_mcoin_grant_adds_the_first_purchase_bonus_once_then_the_non_first_bonus() {
        let mut harness = Harness::new();

        grant_mcoin(&mut harness).unwrap();
        let first = harness.count(GENESIS);
        grant_mcoin(&mut harness).unwrap();

        assert_eq!((first, harness.count(GENESIS)), (600, 930));
        let state = harness.world.get::<Recharge>(harness.player).unwrap();
        assert_eq!(state.mcoin_bought[&MCOIN], 2);
        let finish = harness.sent_of::<OrderFinishNotify>();
        assert_eq!(finish.len(), 2);
        assert_eq!(finish[0].product_id, "mcoin_product");
        assert_eq!((finish[0].add_mcoin, finish[1].add_mcoin), (600, 330));
    }

    #[test]
    fn the_const_refresh_time_clears_the_purchase_counts_once() {
        let mut harness = Harness::new();
        grant_mcoin(&mut harness).unwrap();
        grant_mcoin(&mut harness).unwrap();
        harness.set_now(at("2026-11-26 12:00:00"));

        let listed = mcoin_products(&harness.world, harness.player, |_| true);
        grant_mcoin(&mut harness).unwrap();
        grant_mcoin(&mut harness).unwrap();

        assert_eq!(listed[0].bought_num, 0);
        assert_eq!(harness.count(GENESIS), 2 * (600 + 330));
        let state = harness.world.get::<Recharge>(harness.player).unwrap();
        assert_eq!(state.mcoin_bought[&MCOIN], 2);
        assert_eq!(state.mcoin_refreshed, at("2026-11-26 12:00:00"));
    }

    #[test]
    fn an_mcoin_order_finish_carries_the_welkin_days_left() {
        let mut harness = Harness::new();
        grant_card(&mut harness).unwrap();
        harness.sent();

        grant_mcoin(&mut harness).unwrap();

        let finish = harness.sent_of::<OrderFinishNotify>();
        assert_eq!(finish[0].card_product_remain_days, 29);
    }

    #[test]
    fn a_battle_pass_order_finish_carries_the_welkin_days_left() {
        let mut harness = in_season();
        grant_card(&mut harness).unwrap();
        harness.sent();
        let hymn = client_play(BP_NORMAL_PRODUCT, "Tier_10", SCHEDULE);

        let (_, sent) = top_up(&mut harness, hymn);

        let finish = sent
            .into_iter()
            .find_map(|packet| OrderFinishNotify::try_from(packet).ok())
            .expect("an order finish notify");
        assert_eq!(finish.card_product_remain_days, 29);
    }

    #[test]
    fn granting_the_paid_pass_needs_a_season() {
        let mut harness = Harness::new();
        let player = harness.player;

        let idle = grant_product(&mut harness.world, player, Product::BattlePass);
        harness.open_season(SEASON, SCHEDULE);
        let running = grant_product(&mut harness.world, player, Product::BattlePass);

        assert_eq!(idle, Err(Retcode::BATTLE_PASS_NO_SCHEDULE));
        assert_eq!(running, Ok(()));
        assert_eq!(harness.pass().track, Track::Paid);
    }

    #[test]
    fn an_unknown_mcoin_or_card_is_refused() {
        let mut harness = Harness::new();
        let player = harness.player;

        let mcoin = grant_product(&mut harness.world, player, Product::Mcoin { config_id: 7 });
        let card = grant_product(&mut harness.world, player, Product::Card { config_id: 7 });

        assert_eq!((mcoin, card), (Err(Retcode::FAIL), Err(Retcode::FAIL)));
        assert_eq!(harness.count(GENESIS), 0);
    }

    #[test]
    fn an_unknown_product_neither_pays_the_card_day_nor_clears_the_counts() {
        let mut harness = Harness::new();
        grant_card(&mut harness).unwrap();
        grant_mcoin(&mut harness).unwrap();
        harness.set_now(at("2026-11-26 12:00:00"));
        let player = harness.player;

        let unknown = grant_product(&mut harness.world, player, Product::Mcoin { config_id: 7 });

        assert_eq!(unknown, Err(Retcode::FAIL));
        assert_eq!(harness.count(PRIMOGEM), 90);
        let state = harness.world.get::<Recharge>(player).unwrap();
        assert_eq!(state.mcoin_bought[&MCOIN], 1);
    }

    #[test]
    fn the_recharge_data_lists_every_product_by_id_with_its_tier() {
        let harness = Harness::new();

        let notify = recharge_data(&harness.world, harness.player);

        let tiers: Vec<_> = notify
            .product_price_tier_list
            .iter()
            .map(|tier| (tier.product_id.as_str(), tier.price_tier.as_str()))
            .collect();
        let expected = [
            (BP_EXTRA_DISCOUNT_PRODUCT, "Tier_bp_15"),
            (BP_EXTRA_PRODUCT, "Tier_20"),
            (BP_NORMAL_DISCOUNT_PRODUCT, "Tier_bp_5"),
            (BP_NORMAL_PRODUCT, "Tier_10"),
            (BP_UPGRADE_PRODUCT, "Tier_12"),
            (CARD_PRODUCT, "Tier_5"),
            ("mcoin_product", "Tier_1"),
        ];
        assert_eq!(tiers, expected);
        assert_eq!(notify.card_product_remain_days, 0);
    }

    #[test]
    fn product_tiers_skip_rows_without_an_id_and_keep_the_first_of_a_shared_one() {
        let rows = [(1, "Tier_1"), (2, "Tier_5"), (3, "Tier_15")];
        let ids = |config_id| match config_id {
            1 | 2 => Some("shared"),
            _ => None,
        };

        let tiers = product_tiers(rows.into_iter(), ids);

        assert_eq!(
            tiers.into_iter().collect::<Vec<_>>(),
            [("shared", "Tier_1")]
        );
    }

    #[test]
    fn the_recharge_data_carries_the_welkin_days_left() {
        let mut harness = Harness::new();
        grant_card(&mut harness).unwrap();

        let notify = recharge_data(&harness.world, harness.player);

        assert_eq!(notify.card_product_remain_days, 29);
    }

    #[test]
    fn the_mall_lists_the_products_with_the_card_days_left() {
        let mut harness = Harness::new();
        grant_card(&mut harness).unwrap();
        grant_mcoin(&mut harness).unwrap();
        let player = harness.player;

        let mcoin = mcoin_products(&harness.world, player, |_| true);
        let cards = card_products(&harness.world, player, |_| true);

        assert_eq!(
            (mcoin[0].product_id.as_str(), mcoin[0].mcoin_non_first),
            ("mcoin_product", 30)
        );
        let amounts = (mcoin[0].mcoin_base, mcoin[0].mcoin_first);
        assert_eq!((amounts, mcoin[0].bought_num), ((300, 300), 1));
        assert_eq!(
            (cards[0].product_id.as_str(), cards[0].remain_reward_days),
            (CARD_PRODUCT, 29)
        );
        assert_eq!(
            (cards[0].mcoin_base, cards[0].hcoin_per_day, cards[0].days),
            (300, 90, 30)
        );
    }

    #[test]
    fn the_welkin_card_is_listed_as_an_hcoin_card() {
        let harness = Harness::new();

        let cards = card_products(&harness.world, harness.player, |_| true);

        assert_eq!(cards[0].card_product_type, 1);
    }
}
