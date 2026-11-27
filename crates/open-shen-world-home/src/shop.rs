//! The weekend merchant, official `HomeLimitedShopComp`: window, goods roll, buys and spot.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    HomeLimitedShopGoods, HomeLimitedShopInfo, HomeLimitedShopInfoChangeNotify, ItemParam, Vector,
};
use open_shen_resources::{HomeLeastShopRow, HomeLimitShopRow, HomeTables};
use open_shen_types::{GadgetId, ItemId, Retcode, SceneId, TimeZone, Uid, UnixMillis, Vec3};
use tracing::warn;

use crate::arrangement::{Pose, SceneArrangement};
use crate::events::HomeShopRefreshed;
use crate::module::{HomeModules, ModuleState, current_module};
use crate::root::{HomeLevel, home_root};
use crate::scenes::respawn_live;
use crate::visitors::{HomeRole, role};

const WEEKEND_DJINN_PARAM: &str = "CONST_VALUE_HOME_WEEKEND_DJINN_PARAM";
const QUEST_FINISH: &str = "HOMEWORLD_LIMIT_SHOP_COND_TYPE_QUEST_FINISH";
const DAY_MS: u64 = 86_400_000;
const WEEK_MS: u64 = 7 * DAY_MS;

/// On the root, saved in `world-home/limited-shop`, shared by the owner and every visitor.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct HomeLimitedShop {
    /// The week start of the last refresh.
    pub last_refresh: UnixMillis,
    /// This period's goods id and bought count, all buyers.
    pub goods: BTreeMap<u32, u32>,
    /// Pool id and the goods already rolled this cycle.
    pub pool_record: BTreeMap<u32, BTreeSet<u32>>,
    /// Module id and the merchant's spot in it.
    pub djinn: BTreeMap<u32, DjinnSpot>,
}

/// A spot of a scene's default save: scene, block and index in its `weekendDjinnInfoList`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DjinnSpot {
    pub scene_id: SceneId,
    pub block: u32,
    pub index: u32,
}

/// 030's preset copies `[game.daily] timezone` here; the week starts with 054's.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct HomeWeekClock {
    pub timezone: TimeZone,
}

/// 030's preset builds this from `[game.home] limited_shop_pools`, for packs without the table.
#[derive(Resource, Clone, Debug, Default)]
pub struct HomeShopPools {
    pub rows: Vec<HomeLeastShopRow>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShopTime {
    pub open: UnixMillis,
    pub close: UnixMillis,
    pub guest_open: UnixMillis,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuyPlan {
    pub goods: u32,
    pub count: u32,
    /// `costItems * count`, paid by the buyer.
    pub cost: Vec<(ItemId, u32)>,
    /// `itemID * count`, granted to the buyer.
    pub grant: Vec<(ItemId, u32)>,
}

/// The pool rows of `level`: the pack's when it has any, else `fallback`'s.
pub fn pool_rows(
    tables: &HomeTables,
    fallback: &HomeShopPools,
    level: u32,
) -> Vec<HomeLeastShopRow> {
    let rows = tables.least_shop.get(level);
    if !tables.least_shop.is_empty() {
        return rows.to_vec();
    }
    fallback
        .rows
        .iter()
        .filter(|row| row.level == level)
        .copied()
        .collect()
}

/// Official `getWeekTime(now, 0)`: Monday 00:00 in the region's time zone.
pub fn week_start(now: UnixMillis, zone: TimeZone) -> UnixMillis {
    zone.day_start(zone.monday(now, 0), 0)
}

/// Official `getShopTime` after `rewriteHomeLimitedShopTime`; `params` is the const's slots.
pub fn shop_time(now: UnixMillis, zone: TimeZone, params: &[u32]) -> ShopTime {
    let week = zone.monday(now, 0) * DAY_MS as i64;
    let now = zone.to_local(now);
    let week_ms = WEEK_MS as i64;
    let slot = |index: usize| i64::from(params.get(index).copied().unwrap_or(0)) * 1000;
    let (open, mut close, mut guest_open) = (week + slot(1), week + slot(2), week + slot(3));
    if close < open {
        close += week_ms;
    }
    if guest_open < open {
        guest_open += week_ms;
    }
    let shift = |at: i64| {
        let at = if now >= close {
            at + week_ms
        } else if now + week_ms < close {
            at - week_ms
        } else {
            at
        };
        zone.from_local(at)
    };
    ShopTime {
        open: shift(open),
        close: shift(close),
        guest_open: shift(guest_open),
    }
}

/// Official `isOpen`: the owner from the open time, a visitor from the guest open time.
pub fn check_open(world: &World, uid: Uid, now: UnixMillis) -> Result<ShopTime, Retcode> {
    let zone = world.resource::<HomeWeekClock>().timezone;
    let time = shop_time(now, zone, &params(world));
    let from = match role(world, uid) {
        HomeRole::Owner => time.open,
        HomeRole::Visitor => time.guest_open,
    };
    if now >= from && now < time.close {
        Ok(time)
    } else {
        Err(Retcode::HOME_LIMITED_SHOP_CLOSE)
    }
}

pub fn goods_list(world: &World) -> Vec<(u32, u32)> {
    shop(world).map_or_else(Vec::new, |shop| {
        shop.goods
            .iter()
            .map(|(goods, bought)| (*goods, *bought))
            .collect()
    })
}

/// Official `fillShopInfo`: this week's times and the realm's merchant spot, open or not.
pub fn shop_info(world: &World) -> HomeLimitedShopInfo {
    let owner = world.resource::<WorldOwner>().uid;
    let data = world.resource::<GameData>().0.clone();
    let spot = current_module(world).and_then(|module| shop(world)?.djinn.get(&module.module_id));
    let pose = spot.and_then(|spot| spot_pose(data.home(), *spot));

    fill_info(owner, shop_time_now(world), pose)
}

/// 075's copy of the merchant for the owner's current realm, read outside the home.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OwnerShopCopy {
    pub last_refresh: UnixMillis,
    /// `None` before the owner chose a first realm.
    pub module_id: Option<u32>,
    pub home_level: u32,
    pub spot: Option<DjinnSpot>,
}

/// A spot rolled outside the home, for 075 to keep with the copy's new `last_refresh`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OwnerSpotRoll {
    pub last_refresh: UnixMillis,
    pub module_id: u32,
    pub spot: DjinnSpot,
}

/// Official `LimitedShop::fillShopInfo` outside the home: a missing or stale spot is rolled.
pub fn owner_shop_info(
    world: &mut World,
    uid: Uid,
    copy: OwnerShopCopy,
) -> (HomeLimitedShopInfo, Option<OwnerSpotRoll>) {
    let time = shop_time_now(world);
    let now = world.resource::<WallClock>().now();
    let zone = world.resource::<HomeWeekClock>().timezone;
    let period = week_start(time.open, zone);
    // Official `checkRefreshTime` drops the copied spots once a newer week has opened.
    let stale = refresh_due(copy.last_refresh, period) && now >= time.open;
    let last_refresh = if stale { period } else { copy.last_refresh };

    let kept = copy.spot.filter(|_| !stale);
    let rolled = match (kept, copy.module_id) {
        (None, Some(module_id)) => {
            let data = world.resource::<GameData>().0.clone();
            roll_outside_spot(data.home(), module_id, copy.home_level, uid, period).map(|spot| {
                OwnerSpotRoll {
                    last_refresh,
                    module_id,
                    spot,
                }
            })
        }
        _ => None,
    };
    let spot = kept.or(rolled.map(|roll| roll.spot));
    let data = world.resource::<GameData>().0.clone();
    let pose = spot.and_then(|spot| spot_pose(data.home(), spot));

    (fill_info(uid, time, pose), rolled)
}

/// Official `randomDjinnPos` over the realm's unlocked blocks at `home_level`, as in the home.
pub(crate) fn roll_outside_spot(
    tables: &HomeTables,
    module_id: u32,
    home_level: u32,
    owner: Uid,
    week: UnixMillis,
) -> Option<DjinnSpot> {
    let module = ModuleState::new(tables, module_id, home_level).ok()?;
    check_spot(tables, &module, None, owner, week)
}

/// Official `randomModuleIndex`'s seed, so the home and the menu outside it pick the same spot.
fn spot_seed(owner: Uid, module_id: u32, week: UnixMillis) -> u64 {
    let week_secs = (week.0 / 1000) as u32;
    u64::from(owner.0.wrapping_add(module_id).wrapping_add(week_secs))
}

/// Official `findWeekendDjinnPosConfig`: the spot in the scene's default save.
fn spot_pose(tables: &HomeTables, spot: DjinnSpot) -> Option<Pose> {
    let save = tables.default_saves.get(&spot.scene_id)?;
    let blocks = &save.block_arrangement_info_list;
    let block = blocks.iter().find(|block| block.block_id == spot.block)?;
    let djinn = block.weekend_djinn_info_list.get(spot.index as usize)?;

    Some(Pose {
        pos: djinn.pos,
        rot: djinn.rot,
    })
}

fn shop_time_now(world: &World) -> ShopTime {
    let now = world.resource::<WallClock>().now();
    let zone = world.resource::<HomeWeekClock>().timezone;
    shop_time(now, zone, &params(world))
}

fn fill_info(uid: Uid, time: ShopTime, pose: Option<Pose>) -> HomeLimitedShopInfo {
    let secs = |at: UnixMillis| u32::try_from(at.0 / 1000).unwrap_or(u32::MAX);
    let vector = |at: Vec3| Vector {
        x: at.x,
        y: at.y,
        z: at.z,
        ..Vector::default()
    };

    HomeLimitedShopInfo {
        djinn_pos: pose.map(|pose| vector(pose.pos)),
        djinn_rot: pose.map(|pose| vector(pose.rot)),
        next_guest_open_time: secs(time.guest_open),
        next_open_time: secs(time.open),
        next_close_time: secs(time.close),
        uid: uid.0,
        ..HomeLimitedShopInfo::default()
    }
}

/// This period's goods with their bought counts, as the client lists them.
pub fn goods_infos(world: &World) -> Vec<HomeLimitedShopGoods> {
    let data = world.resource::<GameData>().0.clone();
    let rows = goods_list(world).into_iter().filter_map(|(goods, bought)| {
        let row = data.home().limit_shop.get(goods)?;
        Some(goods_info(row, bought))
    });
    rows.collect()
}

/// Official `buyGoods`' checks; the seam answers the goods' quest conds from the buyer's side.
pub fn check_buy(
    world: &World,
    uid: Uid,
    goods: u32,
    count: u32,
    now: UnixMillis,
    quest_finished: &dyn Fn(u32) -> bool,
) -> Result<BuyPlan, Retcode> {
    check_open(world, uid, now)?;
    if count == 0 {
        return Err(Retcode::FAIL);
    }
    let data = world.resource::<GameData>().0.clone();
    let row = data
        .home()
        .limit_shop
        .get(goods)
        .ok_or(Retcode::NOT_FOUND_CONFIG)?;
    let bought = *shop(world)
        .and_then(|shop| shop.goods.get(&goods))
        .ok_or(Retcode::FAIL)?;
    if bought
        .checked_add(count)
        .is_none_or(|total| total > row.buy_limit)
    {
        return Err(Retcode::FAIL);
    }
    let conds_met = row.cond.iter().all(|cond| {
        cond.condition == QUEST_FINISH
            && cond
                .condition_param
                .first()
                .is_some_and(|quest| quest_finished(*quest))
    });
    if !conds_met {
        return Err(Retcode::FAIL);
    }
    let cost = row
        .cost_items
        .iter()
        .map(|cost| Some((cost.item, cost.count.checked_mul(count)?)))
        .collect::<Option<Vec<_>>>()
        .ok_or(Retcode::FAIL)?;

    Ok(BuyPlan {
        goods,
        count,
        cost,
        grant: vec![(row.item_id, count)],
    })
}

/// Official `buyGoods` tail: the bought count for every buyer, then the goods to everyone else.
pub fn apply_buy(world: &mut World, uid: Uid, plan: &BuyPlan) {
    let Some(root) = home_root(world) else {
        return;
    };
    let Some(mut shop) = world.get_mut::<HomeLimitedShop>(root) else {
        return;
    };
    let bought = shop.goods.entry(plan.goods).or_default();
    *bought = bought.saturating_add(plan.count);
    let bought = *bought;

    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.home().limit_shop.get(plan.goods) else {
        return;
    };
    let notify = HomeLimitedShopInfoChangeNotify {
        goods_list: vec![goods_info(row, bought)],
        ..HomeLimitedShopInfoChangeNotify::default()
    };
    send(world, Recipient::World { except: Some(uid) }, notify);
}

/// Official `fillGoodsInfo`; `disable_type` is the buyer's shop state, not the home's.
fn goods_info(row: &HomeLimitShopRow, bought: u32) -> HomeLimitedShopGoods {
    let item = |item: ItemId, count| ItemParam {
        item_id: item.0,
        count,
        ..ItemParam::default()
    };
    HomeLimitedShopGoods {
        goods_item: Some(item(row.item_id, 1)),
        cost_item_list: row
            .cost_items
            .iter()
            .map(|cost| item(cost.item, cost.count))
            .collect(),
        bought_num: bought,
        goods_id: row.goods_id,
        buy_limit: row.buy_limit,
        ..HomeLimitedShopGoods::default()
    }
}

/// Official `checkRefreshTime` then `checkDjinnInfo`; run on the home's timer and before requests.
pub fn check_refresh(world: &mut World, now: UnixMillis) {
    let Some(root) = home_root(world) else {
        return;
    };
    let zone = world.resource::<HomeWeekClock>().timezone;
    let time = shop_time(now, zone, &params(world));
    let period = week_start(time.open, zone);
    let data = world.resource::<GameData>().0.clone();
    let level = world.get::<HomeLevel>(root).map_or(1, |level| level.level);
    let pools = pool_rows(data.home(), world.resource::<HomeShopPools>(), level);
    let modules = world.get::<HomeModules>(root).cloned().unwrap_or_default();
    let mut shop = world
        .get::<HomeLimitedShop>(root)
        .cloned()
        .unwrap_or_default();
    let before = shop.clone();

    if refresh_due(shop.last_refresh, period) && now >= time.open {
        let rows: Vec<&HomeLimitShopRow> = data.home().limit_shop.iter().collect();
        let mut rng = world.resource_mut::<WorldRng>();
        shop.goods = roll(&rows, &pools, &mut shop.pool_record, &mut rng);
        shop.djinn.clear();
        shop.last_refresh = period;
    }
    let owner = world.resource::<WorldOwner>().uid;
    for module in modules.modules.values() {
        let spot = shop.djinn.get(&module.module_id).copied();
        match check_spot(data.home(), module, spot, owner, period) {
            Some(spot) => shop.djinn.insert(module.module_id, spot),
            None => shop.djinn.remove(&module.module_id),
        };
    }
    if shop == before {
        return;
    }

    let event = HomeShopRefreshed {
        owner,
        refresh: shop.last_refresh,
        djinn: shop
            .djinn
            .iter()
            .map(|(module, spot)| (*module, *spot))
            .collect(),
    };
    let spot_moved = modules
        .current
        .is_some_and(|module| shop.djinn.get(&module) != before.djinn.get(&module));
    world.entity_mut(root).insert(shop);
    emit(world, event);
    if spot_moved {
        respawn_live(world);
    }
}

/// A wall timer at the next open or close: the merchant comes or goes and the goods may roll.
pub(crate) fn start_timer(world: &mut World) {
    let Some(root) = home_root(world) else {
        return;
    };
    let now = world.resource::<WallClock>().now();
    let zone = world.resource::<HomeWeekClock>().timezone;
    let time = shop_time(now, zone, &params(world));
    let next = if now < time.open {
        time.open
    } else {
        time.close
    };

    let spec = TimerSpec {
        clock: Clock::Wall,
        delay: Duration::from_millis(next.0.saturating_sub(now.0)),
        repeat: Repeat::Once,
        owner: root,
        callback: on_timer,
        payload: 0,
    };
    if let Err(error) = schedule(world, spec) {
        warn!("home shop timer not scheduled: {error}");
    }
}

fn on_timer(world: &mut World, _: Fired) {
    let now = world.resource::<WallClock>().now();
    check_refresh(world, now);
    respawn_live(world);
    start_timer(world);
}

/// Official `refreshShopGoods`: per pool, distinct goods by weight, repeating only after a cycle.
pub(crate) fn roll(
    rows: &[&HomeLimitShopRow],
    pools: &[HomeLeastShopRow],
    record: &mut BTreeMap<u32, BTreeSet<u32>>,
    rng: &mut WorldRng,
) -> BTreeMap<u32, u32> {
    let mut goods = BTreeMap::new();
    for pool in pools {
        let candidates: Vec<&HomeLimitShopRow> = rows
            .iter()
            .copied()
            .filter(|row| row.pool_id == pool.pool_id)
            .collect();
        let record = record.entry(pool.pool_id).or_default();
        let mut fresh: Vec<&HomeLimitShopRow> = candidates
            .iter()
            .copied()
            .filter(|row| !record.contains(&row.goods_id))
            .collect();
        let mut picked = Vec::new();
        if (fresh.len() as u32) < pool.count {
            // A cycle ends: the rest of it goes first, then the record starts over.
            picked.append(&mut fresh);
            record.clear();
            fresh = candidates
                .iter()
                .copied()
                .filter(|row| !picked.iter().any(|done| done.goods_id == row.goods_id))
                .collect();
        }
        while (picked.len() as u32) < pool.count && !fresh.is_empty() {
            let weights: Vec<(usize, u32)> = fresh
                .iter()
                .enumerate()
                .map(|(index, row)| (index, row.weight))
                .collect();
            let Some(&index) = rng.pick_weighted(&weights) else {
                break;
            };
            picked.push(fresh.remove(index));
        }
        for row in picked {
            record.insert(row.goods_id);
            goods.insert(row.goods_id, 0);
        }
    }
    goods
}

/// Official `checkDjinnInfo` and `randomDjinnPos`: the scene config's spots, not the save's.
pub(crate) fn check_spot(
    tables: &HomeTables,
    module: &ModuleState,
    spot: Option<DjinnSpot>,
    owner: Uid,
    week: UnixMillis,
) -> Option<DjinnSpot> {
    let spots: Vec<DjinnSpot> = module
        .scenes
        .values()
        .filter_map(|scene| Some((scene, tables.default_saves.get(&scene.scene_id)?)))
        .flat_map(|(scene, save)| {
            let unlocked = save.block_arrangement_info_list.iter().filter(|block| {
                let stored = scene.blocks.get(&block.block_id);
                stored.is_some_and(|stored| stored.unlocked)
            });
            unlocked.flat_map(move |block| {
                (0..block.weekend_djinn_info_list.len()).map(move |index| DjinnSpot {
                    scene_id: scene.scene_id,
                    block: block.block_id,
                    index: index as u32,
                })
            })
        })
        .collect();
    if let Some(spot) = spot.filter(|spot| spots.contains(spot)) {
        return Some(spot);
    }
    if spots.is_empty() {
        return None;
    }
    let mut rng = WorldRng::from_seed(spot_seed(owner, module.module_id, week));
    Some(spots[rng.below(spots.len() as u32) as usize])
}

/// Where the merchant stands in `arrangement` while the shop is open, if its spot is there.
pub(crate) fn merchant_pose(world: &World, arrangement: &SceneArrangement) -> Option<Pose> {
    let owner = world.resource::<WorldOwner>().uid;
    let now = world.resource::<WallClock>().now();
    check_open(world, owner, now).ok()?;
    let modules = world.get::<HomeModules>(home_root(world)?)?;
    let spot = shop(world)?.djinn.get(&modules.current?)?;
    if spot.scene_id != arrangement.scene_id {
        return None;
    }
    let block = arrangement.blocks.get(&spot.block)?;
    block.weekend_djinn.get(spot.index as usize).copied()
}

/// A newer period opened; a `last` in a later period (a rewound clock) holds through it.
fn refresh_due(last: UnixMillis, period: UnixMillis) -> bool {
    period > last
}

/// `CONST_VALUE_HOME_WEEKEND_DJINN_PARAM[0]`.
pub(crate) fn merchant_gadget(world: &World) -> GadgetId {
    GadgetId(params(world).first().copied().unwrap_or_default())
}

fn params(world: &World) -> Vec<u32> {
    let data = world.resource::<GameData>().0.clone();
    (0..4)
        .map_while(|slot| data.item().const_values.u32_at(WEEKEND_DJINN_PARAM, slot))
        .collect()
}

fn shop(world: &World) -> Option<&HomeLimitedShop> {
    world.get::<HomeLimitedShop>(home_root(world)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::module::{change_module, choose_first_module};
    use crate::root::HomeUnlocks;
    use crate::testing::{EXTERIOR, GUEST, MONDAY, OWNER, SECOND_EXTERIOR, tables, world};

    const HOUR_MS: u64 = 3_600_000;
    const PARAMS: [u32; 4] = [77015005, 360_000, 14_400, 446_400];

    fn at(ms: u64) -> UnixMillis {
        UnixMillis(MONDAY.0 + ms)
    }

    fn shop_world() -> World {
        let mut world = world();
        choose_first_module(&mut world, 1).unwrap();
        world
    }

    fn goods_of(world: &World) -> BTreeMap<u32, u32> {
        shop(world).unwrap().goods.clone()
    }

    #[test]
    fn the_week_starts_on_monday_in_the_configured_time_zone() {
        let utc = TimeZone::default();
        assert_eq!(week_start(at(3 * DAY_MS), utc), MONDAY);
        assert_eq!(week_start(MONDAY, utc), MONDAY);
        assert_eq!(
            week_start(at(3 * DAY_MS), "Etc/GMT-1".parse().unwrap()),
            UnixMillis(MONDAY.0 - HOUR_MS)
        );
    }

    #[test]
    fn shop_time_puts_the_close_in_the_next_week() {
        let time = shop_time(at(2 * DAY_MS), TimeZone::default(), &PARAMS);

        assert_eq!(time.open, at(4 * DAY_MS + 4 * HOUR_MS));
        assert_eq!(time.guest_open, at(5 * DAY_MS + 4 * HOUR_MS));
        assert_eq!(time.close, at(WEEK_MS + 4 * HOUR_MS));
    }

    #[test]
    fn a_now_past_the_close_moves_the_window_a_week_on() {
        let next_monday = at(WEEK_MS + 5 * HOUR_MS);
        let early_monday = at(WEEK_MS + 2 * HOUR_MS);

        assert_eq!(
            shop_time(next_monday, TimeZone::default(), &PARAMS).open,
            at(WEEK_MS + 4 * DAY_MS + 4 * HOUR_MS)
        );
        assert_eq!(
            shop_time(early_monday, TimeZone::default(), &PARAMS).open,
            at(4 * DAY_MS + 4 * HOUR_MS)
        );
    }

    #[test]
    fn a_visitor_cannot_buy_before_the_guest_open_time() {
        let mut world = shop_world();
        let friday = at(4 * DAY_MS + 5 * HOUR_MS);
        let saturday = at(5 * DAY_MS + 5 * HOUR_MS);
        check_refresh(&mut world, friday);
        let goods = *goods_of(&world).keys().next().unwrap();

        assert!(check_open(&world, OWNER, friday).is_ok());
        assert_eq!(
            check_open(&world, GUEST, friday),
            Err(Retcode::HOME_LIMITED_SHOP_CLOSE)
        );
        assert_eq!(
            check_buy(&world, GUEST, goods, 1, friday, &|_| true),
            Err(Retcode::HOME_LIMITED_SHOP_CLOSE)
        );
        assert!(check_buy(&world, GUEST, goods, 1, saturday, &|_| true).is_ok());
        assert_eq!(
            check_open(&world, OWNER, at(2 * DAY_MS)),
            Err(Retcode::HOME_LIMITED_SHOP_CLOSE)
        );
    }

    #[test]
    fn the_shop_info_names_this_weeks_times_and_lists_the_goods() {
        let mut world = shop_world();
        let friday = at(4 * DAY_MS + 5 * HOUR_MS);
        world.resource_mut::<WallClock>().set(friday);
        check_refresh(&mut world, friday);

        let info = shop_info(&world);
        let goods = goods_infos(&world);

        let secs = |ms: u64| ((MONDAY.0 + ms) / 1000) as u32;
        assert_eq!(info.uid, OWNER.0);
        assert_eq!(info.next_open_time, secs(4 * DAY_MS + 4 * HOUR_MS));
        assert_eq!(info.next_guest_open_time, secs(5 * DAY_MS + 4 * HOUR_MS));
        assert_eq!(info.next_close_time, secs(WEEK_MS + 4 * HOUR_MS));
        assert_eq!(goods.len(), goods_of(&world).len());
        assert!(goods.iter().all(|goods| goods.bought_num == 0));
    }

    #[test]
    fn a_spot_pose_is_read_from_the_scenes_default_save() {
        let tables = tables();
        let missing = DjinnSpot {
            index: 1,
            ..spot(2)
        };

        let pose = spot_pose(&tables, spot(2)).unwrap();

        assert_eq!(pose.pos, Vec3::new(2.0, 0.0, 0.0));
        assert_eq!(spot_pose(&tables, missing), None);
        assert_eq!(spot_pose(&tables, spot(9)), None);
    }

    #[test]
    fn the_shop_info_in_the_home_carries_the_merchant_spot_outside_the_window() {
        let mut world = shop_world();
        let thursday = at(3 * DAY_MS);
        world.resource_mut::<WallClock>().set(thursday);
        check_refresh(&mut world, thursday);
        let spot = shop(&world).unwrap().djinn[&1];

        let info = shop_info(&world);

        assert_eq!(
            check_open(&world, OWNER, thursday),
            Err(Retcode::HOME_LIMITED_SHOP_CLOSE)
        );
        assert_eq!(info.djinn_pos.map(|pos| pos.x), Some(spot.block as f32));
        assert!(info.djinn_rot.is_some());
    }

    fn copy(last_refresh: UnixMillis, spot: Option<DjinnSpot>) -> OwnerShopCopy {
        OwnerShopCopy {
            last_refresh,
            module_id: Some(1),
            home_level: 1,
            spot,
        }
    }

    fn spot(block: u32) -> DjinnSpot {
        DjinnSpot {
            scene_id: EXTERIOR,
            block,
            index: 0,
        }
    }

    #[test]
    fn a_fresh_copy_spot_is_kept_without_a_roll() {
        let mut world = world();
        world
            .resource_mut::<WallClock>()
            .set(at(4 * DAY_MS + 5 * HOUR_MS));

        let (info, rolled) = owner_shop_info(&mut world, GUEST, copy(MONDAY, Some(spot(2))));

        let secs = |ms: u64| ((MONDAY.0 + ms) / 1000) as u32;
        assert_eq!(info.uid, GUEST.0);
        assert_eq!(info.next_open_time, secs(4 * DAY_MS + 4 * HOUR_MS));
        assert_eq!(info.djinn_pos.map(|pos| pos.x), Some(2.0));
        assert!(info.djinn_rot.is_some());
        assert_eq!(rolled, None);
    }

    #[test]
    fn a_missing_copy_spot_rolls_one_and_hands_it_back() {
        let mut world = world();
        world
            .resource_mut::<WallClock>()
            .set(at(4 * DAY_MS + 5 * HOUR_MS));

        let (info, rolled) = owner_shop_info(&mut world, OWNER, copy(MONDAY, None));
        let (_, never_refreshed) = owner_shop_info(&mut world, OWNER, copy(UnixMillis(0), None));

        let roll = OwnerSpotRoll {
            last_refresh: MONDAY,
            module_id: 1,
            spot: spot(1),
        };
        assert_eq!(info.djinn_pos.map(|pos| pos.x), Some(1.0));
        assert_eq!(rolled, Some(roll));
        assert_eq!(never_refreshed, Some(roll));
    }

    #[test]
    fn a_stale_copy_spot_rerolls_with_the_new_weeks_refresh() {
        let mut world = world();
        world
            .resource_mut::<WallClock>()
            .set(at(WEEK_MS + 4 * DAY_MS + 5 * HOUR_MS));
        let stale = OwnerShopCopy {
            home_level: 2,
            ..copy(MONDAY, Some(spot(7)))
        };

        let (info, rolled) = owner_shop_info(&mut world, OWNER, stale);

        let secs = |ms: u64| ((MONDAY.0 + ms) / 1000) as u32;
        let rolled = rolled.unwrap();
        assert_eq!(
            info.next_open_time,
            secs(WEEK_MS + 4 * DAY_MS + 4 * HOUR_MS)
        );
        assert_eq!(rolled.last_refresh, at(WEEK_MS));
        assert_ne!(rolled.spot, spot(7));
        assert_eq!(
            info.djinn_pos.map(|pos| pos.x),
            Some(rolled.spot.block as f32)
        );
    }

    #[test]
    fn a_copy_refreshed_in_a_later_week_keeps_its_spot_until_that_week_has_passed() {
        let mut world = world();
        world
            .resource_mut::<WallClock>()
            .set(at(4 * DAY_MS + 5 * HOUR_MS));
        let later = copy(at(2 * WEEK_MS), Some(spot(7)));

        let (_, rolled) = owner_shop_info(&mut world, OWNER, later);

        assert_eq!(rolled, None);
    }

    #[test]
    fn a_copy_without_a_realm_rolls_nothing() {
        let mut world = world();
        world
            .resource_mut::<WallClock>()
            .set(at(4 * DAY_MS + 5 * HOUR_MS));
        let no_realm = OwnerShopCopy {
            module_id: None,
            ..copy(MONDAY, None)
        };

        let (info, rolled) = owner_shop_info(&mut world, OWNER, no_realm);

        assert_eq!(info.djinn_pos, None);
        assert_eq!(rolled, None);
    }

    #[test]
    fn the_outside_roll_stays_among_the_unlocked_blocks_spots() {
        let tables = tables();
        let mut seen = BTreeSet::new();
        for week in 0..32 {
            let week = at(week * WEEK_MS);
            assert_eq!(roll_outside_spot(&tables, 1, 1, OWNER, week), Some(spot(1)));
            let rolled = roll_outside_spot(&tables, 1, 2, OWNER, week).unwrap();
            assert_eq!((rolled.scene_id, rolled.index), (EXTERIOR, 0));
            seen.insert(rolled.block);
        }

        assert_eq!(seen, BTreeSet::from([1, 2]));
        assert_eq!(roll_outside_spot(&tables, 9, 2, OWNER, MONDAY), None);
    }

    #[test]
    fn the_home_and_the_menu_outside_it_roll_the_same_merchant_spot() {
        let mut seen = BTreeSet::new();
        for week in 0..16 {
            let friday = at(week * WEEK_MS + 4 * DAY_MS + 5 * HOUR_MS);
            let mut home = world();
            let root = home_root(&home).unwrap();
            home.get_mut::<HomeLevel>(root).unwrap().level = 2;
            choose_first_module(&mut home, 1).unwrap();
            home.resource_mut::<WallClock>().set(friday);
            check_refresh(&mut home, friday);
            let in_home = shop(&home).unwrap().djinn[&1];

            let mut outside = world();
            outside.resource_mut::<WallClock>().set(friday);
            let never_rolled = OwnerShopCopy {
                home_level: 2,
                ..copy(UnixMillis(0), None)
            };
            let (_, rolled) = owner_shop_info(&mut outside, OWNER, never_rolled);

            assert_eq!(rolled.map(|roll| roll.spot), Some(in_home));
            seen.insert(in_home.block);
        }

        assert_eq!(seen, BTreeSet::from([1, 2]));
    }

    #[test]
    fn a_copy_refreshed_inside_the_home_stays_fresh_outside_in_the_same_time_zone() {
        let mut world = shop_world();
        let friday = at(4 * DAY_MS + 5 * HOUR_MS);
        world.insert_resource(HomeWeekClock {
            timezone: "Etc/GMT-8".parse().unwrap(),
        });
        world.resource_mut::<WallClock>().set(friday);
        check_refresh(&mut world, friday);

        let last_refresh = shop(&world).unwrap().last_refresh;
        let (info, rolled) = owner_shop_info(&mut world, GUEST, copy(last_refresh, Some(spot(2))));

        assert_eq!(last_refresh, UnixMillis(MONDAY.0 - 8 * HOUR_MS));
        assert!(info.djinn_pos.is_some());
        assert_eq!(rolled, None);
    }

    #[test]
    fn the_shop_refreshes_once_per_period_after_the_open_time() {
        let mut world = world();
        world.resource_mut::<WallClock>().set(at(2 * DAY_MS));
        choose_first_module(&mut world, 1).unwrap();
        check_refresh(&mut world, at(2 * DAY_MS));
        assert!(goods_of(&world).is_empty());

        check_refresh(&mut world, at(4 * DAY_MS + 5 * HOUR_MS));
        let first = goods_of(&world);
        assert_eq!(first.len(), 3);
        let root = home_root(&world).unwrap();
        world
            .get_mut::<HomeLimitedShop>(root)
            .unwrap()
            .goods
            .values_mut()
            .for_each(|n| *n = 1);

        check_refresh(&mut world, at(6 * DAY_MS));
        assert!(goods_of(&world).values().all(|bought| *bought == 1));
        check_refresh(&mut world, at(WEEK_MS + 4 * DAY_MS + 5 * HOUR_MS));
        assert!(goods_of(&world).values().all(|bought| *bought == 0));
    }

    #[test]
    fn a_refresh_stamped_in_a_later_week_holds_its_goods_until_that_week_has_passed() {
        let mut world = world();
        world
            .resource_mut::<WallClock>()
            .set(at(4 * DAY_MS + 5 * HOUR_MS));
        choose_first_module(&mut world, 1).unwrap();
        check_refresh(&mut world, at(4 * DAY_MS + 5 * HOUR_MS));
        let root = home_root(&world).unwrap();
        let mut limited = world.get_mut::<HomeLimitedShop>(root).unwrap();
        limited.goods.values_mut().for_each(|n| *n = 1);
        limited.last_refresh = at(2 * WEEK_MS);

        check_refresh(&mut world, at(6 * DAY_MS));
        let held = goods_of(&world).values().all(|bought| *bought == 1);
        check_refresh(&mut world, at(3 * WEEK_MS + 4 * DAY_MS + 5 * HOUR_MS));

        assert!(held);
        assert!(goods_of(&world).values().all(|bought| *bought == 0));
        assert_eq!(shop(&world).unwrap().last_refresh, at(3 * WEEK_MS));
    }

    #[test]
    fn a_roll_picks_the_pool_count_without_repeating_recorded_goods() {
        let tables = tables();
        let rows: Vec<&HomeLimitShopRow> = tables.limit_shop.iter().collect();
        let pools = [HomeLeastShopRow {
            level: 1,
            pool_id: 1,
            count: 2,
        }];
        let mut record = BTreeMap::from([(1, BTreeSet::from([101]))]);
        let mut rng = WorldRng::from_seed(3);

        let goods = roll(&rows, &pools, &mut record, &mut rng);

        assert_eq!(goods.keys().copied().collect::<Vec<_>>(), [102, 103]);
        assert_eq!(record[&1], BTreeSet::from([101, 102, 103]));
    }

    #[test]
    fn a_short_pool_fills_from_the_whole_pool_and_clears_its_record() {
        let tables = tables();
        let rows: Vec<&HomeLimitShopRow> = tables.limit_shop.iter().collect();
        let pools = [HomeLeastShopRow {
            level: 1,
            pool_id: 1,
            count: 2,
        }];
        let mut record = BTreeMap::from([(1, BTreeSet::from([101, 102]))]);
        let mut rng = WorldRng::from_seed(3);

        let goods = roll(&rows, &pools, &mut record, &mut rng);

        assert_eq!(goods.len(), 2);
        assert!(goods.contains_key(&103));
        assert_eq!(&record[&1], &goods.keys().copied().collect::<BTreeSet<_>>());
    }

    #[test]
    fn pool_rows_reads_the_config_pools_only_when_the_pack_has_no_rows() {
        let mut tables = tables();
        let fallback = HomeShopPools {
            rows: vec![
                HomeLeastShopRow {
                    level: 1,
                    pool_id: 9,
                    count: 1,
                },
                HomeLeastShopRow {
                    level: 2,
                    pool_id: 8,
                    count: 1,
                },
            ],
        };

        assert_eq!(pool_rows(&tables, &fallback, 1).len(), 2);
        assert_eq!(pool_rows(&tables, &fallback, 1)[0].pool_id, 1);
        tables.least_shop = Default::default();
        assert_eq!(pool_rows(&tables, &fallback, 1), [fallback.rows[0]]);
    }

    #[test]
    fn buying_past_the_buy_limit_across_buyers_is_refused() {
        let mut world = shop_world();
        let saturday = at(5 * DAY_MS + 5 * HOUR_MS);
        check_refresh(&mut world, saturday);
        let goods = *goods_of(&world).keys().find(|goods| **goods < 200).unwrap();

        let plan = check_buy(&world, OWNER, goods, 1, saturday, &|_| true).unwrap();
        assert_eq!(plan.cost, [(ItemId(204), 100)]);
        assert_eq!(plan.grant, [(ItemId(goods * 10), 1)]);
        apply_buy(&mut world, OWNER, &plan);
        let plan = check_buy(&world, GUEST, goods, 1, saturday, &|_| true).unwrap();
        apply_buy(&mut world, GUEST, &plan);

        assert_eq!(
            check_buy(&world, OWNER, goods, 1, saturday, &|_| true),
            Err(Retcode::FAIL)
        );
        assert_eq!(goods_of(&world)[&goods], 2);
    }

    #[test]
    fn a_buy_of_nothing_is_refused() {
        let mut world = shop_world();
        let saturday = at(5 * DAY_MS + 5 * HOUR_MS);
        check_refresh(&mut world, saturday);
        let goods = *goods_of(&world).keys().next().unwrap();

        assert_eq!(
            check_buy(&world, OWNER, goods, 0, saturday, &|_| true),
            Err(Retcode::FAIL)
        );
    }

    #[test]
    fn a_module_chosen_or_changed_while_open_has_its_merchant_at_once() {
        let mut world = world();
        world
            .resource_mut::<WallClock>()
            .set(at(5 * DAY_MS + 5 * HOUR_MS));
        let merchant = |world: &World, scene: SceneId| {
            let arrangement = &current_module(world).unwrap().scenes[&scene];
            merchant_pose(world, arrangement)
        };

        choose_first_module(&mut world, 1).unwrap();
        assert!(merchant(&world, EXTERIOR).is_some());

        let root = home_root(&world).unwrap();
        let mut unlocks = world.get_mut::<HomeUnlocks>(root).unwrap();
        unlocks.modules.insert(2);
        change_module(&mut world, OWNER, 2).unwrap();
        assert!(merchant(&world, SECOND_EXTERIOR).is_some());
    }

    #[test]
    fn a_buy_count_that_overflows_is_refused() {
        let mut world = shop_world();
        let saturday = at(5 * DAY_MS + 5 * HOUR_MS);
        check_refresh(&mut world, saturday);
        let goods = *goods_of(&world).keys().find(|goods| **goods < 200).unwrap();
        let root = home_root(&world).unwrap();
        let mut shop = world.get_mut::<HomeLimitedShop>(root).unwrap();
        shop.goods.insert(goods, 1);

        assert_eq!(
            check_buy(&world, OWNER, goods, u32::MAX, saturday, &|_| true),
            Err(Retcode::FAIL)
        );
    }

    #[test]
    fn a_buy_notifies_the_other_players_of_the_goods() {
        let mut world = shop_world();
        let saturday = at(5 * DAY_MS + 5 * HOUR_MS);
        check_refresh(&mut world, saturday);
        let goods = *goods_of(&world).keys().find(|goods| **goods < 200).unwrap();
        let plan = check_buy(&world, GUEST, goods, 1, saturday, &|_| true).unwrap();

        apply_buy(&mut world, GUEST, &plan);

        let sent = world.resource_mut::<Outbox>().take();
        assert_eq!(sent.len(), 1);
        assert_eq!(
            sent[0].to,
            Recipient::World {
                except: Some(GUEST)
            }
        );
        let notify = HomeLimitedShopInfoChangeNotify::try_from(sent[0].packet.clone()).unwrap();
        let listed = &notify.goods_list[0];
        assert_eq!(
            (listed.goods_id, listed.bought_num, listed.buy_limit),
            (goods, 1, 2)
        );
        assert_eq!(listed.cost_item_list[0].count, 100);
    }

    #[test]
    fn the_shop_timer_fires_at_each_close_and_open() {
        let mut world = shop_world();
        let close = at(4 * HOUR_MS);
        let open = at(4 * DAY_MS + 4 * HOUR_MS);

        start_timer(&mut world);
        assert_eq!(next_deadline(&world), Some(close));
        world.resource_mut::<WallClock>().set(close);
        fire_due(&mut world, &mut |_| {});
        assert_eq!(next_deadline(&world), Some(open));
        world.resource_mut::<WallClock>().set(open);
        fire_due(&mut world, &mut |_| {});

        assert_eq!(goods_of(&world).len(), 3);
        assert_eq!(next_deadline(&world), Some(at(WEEK_MS + 4 * HOUR_MS)));
    }

    #[test]
    fn a_goods_quest_cond_not_finished_refuses_the_buy() {
        let mut world = shop_world();
        let saturday = at(5 * DAY_MS + 5 * HOUR_MS);
        check_refresh(&mut world, saturday);
        let root = home_root(&world).unwrap();
        world
            .get_mut::<HomeLimitedShop>(root)
            .unwrap()
            .goods
            .insert(202, 0);

        assert_eq!(
            check_buy(&world, OWNER, 202, 1, saturday, &|quest| quest != 7000),
            Err(Retcode::FAIL)
        );
        assert!(check_buy(&world, OWNER, 202, 1, saturday, &|_| true).is_ok());
    }

    #[test]
    fn the_merchant_spot_is_rerolled_when_its_position_is_gone() {
        let tables = tables();
        let mut module = ModuleState::new(&tables, 1, 1).unwrap();
        let gone = DjinnSpot {
            scene_id: EXTERIOR,
            block: 2,
            index: 0,
        };

        let past_the_config = DjinnSpot { index: 1, ..gone };

        let spot = check_spot(&tables, &module, Some(gone), OWNER, MONDAY).unwrap();
        assert_eq!((spot.scene_id, spot.block, spot.index), (EXTERIOR, 1, 0));
        assert_eq!(
            check_spot(&tables, &module, Some(past_the_config), OWNER, MONDAY),
            Some(spot)
        );
        assert_eq!(
            check_spot(&tables, &module, Some(spot), OWNER, MONDAY),
            Some(spot)
        );

        let exterior = module.scenes.get_mut(&EXTERIOR).unwrap();
        exterior.blocks.get_mut(&1).unwrap().unlocked = false;
        assert_eq!(
            check_spot(&tables, &module, Some(spot), OWNER, MONDAY),
            None
        );
    }

    #[test]
    fn a_save_without_weekend_djinn_spots_still_rolls_the_configs_spot() {
        let mut world = shop_world();
        let thursday = at(3 * DAY_MS);
        world.resource_mut::<WallClock>().set(thursday);
        let root = home_root(&world).unwrap();
        world.entity_mut(root).remove::<HomeLimitedShop>();
        let mut modules = world.get_mut::<HomeModules>(root).unwrap();
        let module = modules.modules.get_mut(&1).unwrap();
        let blocks = module
            .scenes
            .values_mut()
            .flat_map(|scene| scene.blocks.values_mut());
        blocks.for_each(|block| block.weekend_djinn.clear());

        check_refresh(&mut world, thursday);

        assert_eq!(shop(&world).unwrap().djinn.get(&1), Some(&spot(1)));
        assert_eq!(shop_info(&world).djinn_pos.map(|pos| pos.x), Some(1.0));
    }
}
