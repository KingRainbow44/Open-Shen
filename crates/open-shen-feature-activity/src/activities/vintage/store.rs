//! Vintage market stores: their rounds and store play.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_player_watcher::{self as watcher, WatcherId, WatcherKind, WatcherStatus};
use open_shen_proto::game::{
    Retcode, VintageMarketFinishStorePlayReq, VintageMarketFinishStorePlayRsp,
    VintageMarketStartStorePlayReq, VintageMarketStartStorePlayRsp,
    VintageMarketStoreChooseStrategyReq, VintageMarketStoreChooseStrategyRsp,
    VintageMarketStoreInfo, VintageMarketStoreOpInfo, VintageMarketStoreUnlockSlotReq,
    VintageMarketStoreUnlockSlotRsp, VintageMarketStoreViewStrategyReq,
    VintageMarketStoreViewStrategyRsp,
};
use open_shen_resources::{
    ActivityCondItem, VintageEventKind, VintageMarketEffect, VintageMarketTables,
    VintageRoundStore, VintageStoreRow, WatcherTriggerType, reward,
};
use open_shen_types::Uid;
use tracing::{debug, warn};

use crate::activities::vintage::market::{self, COIN_A, COIN_B, COIN_C};
use crate::activities::vintage::store_effect::{self as effect, Buffed, Income, ReturnCoinB};
use crate::activities::vintage::{self, opening_vintage};
use crate::cond::{Notify, in_own_world, update_record_conds};
use crate::ids::ActivityId;
use crate::info::{send_coin_info, send_info};
use crate::proto::{
    VintageDetailBin, VintageMarketBin, VintageNpcEventBin, VintageRandomPoolBin, VintageStoreBin,
};
use crate::record::{Activities, read_detail, write_detail};

/// A store settles three attrs.
///
/// All three at their aim earn the round's reward factor.
const ATTR_COUNT: usize = 3;

/// The market execs of the vintage's cond `meetExec`s.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum VintageExec {
    CloseContent,
    OpenMarketContent,
    CloseMarketContent,
    FinishMarketContent,
    OpenStore(u32),
    OpenStoreContent,
    /// A param of 0 interrupts and any other resumes.
    InterruptStoreContent(u32),
    FinishStoreContent,
    UnlockStrategyModule,
    UnlockHelpModule,
    RefreshHelpCd,
}

/// On the player while a settle updates the conds.
#[derive(Component)]
struct StoreSettling;

/// One store past its settle, before the coins move.
struct StoreSettle {
    store_id: u32,
    adds: Vec<u32>,
    /// Clamped to each attr's max.
    attrs: Vec<u32>,
    cost: u32,
    reward_factor: f32,
    fixed_income: u32,
}

/// What an attr's next aim draws from its template.
struct AimDraw {
    template: u32,
    adds: Vec<u32>,
    rest: Vec<u32>,
}

/// The market cases of the exec.
///
/// Each sends the info.
pub(crate) fn run_exec(world: &mut World, player: Entity, activity: ActivityId, exec: VintageExec) {
    if exec == VintageExec::CloseContent {
        vintage::close_content(world, player, activity);
        send_info(world, player, activity);

        return;
    }

    let Some(mut detail) = read_detail::<VintageDetailBin>(world, player, activity) else {
        return;
    };

    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().vintage_market;
    let coin_b = held(&detail.coins, COIN_B);

    let market = detail.market.get_or_insert_default();
    let first_finish = exec == VintageExec::FinishStoreContent && !market.store_content_finished;
    match exec {
        VintageExec::CloseContent => {}
        VintageExec::OpenMarketContent => market.content_open = true,
        VintageExec::CloseMarketContent => market.content_open = false,
        VintageExec::FinishMarketContent => market.content_finished = true,
        VintageExec::OpenStore(store_id) => {
            let mut rng = world.resource_mut::<WorldRng>();
            open_store(tables, market, &mut detail.coins, store_id, &mut rng);
        }
        VintageExec::OpenStoreContent => {
            let mut rng = world.resource_mut::<WorldRng>();
            open_store_content(tables, market, &mut rng);
        }
        VintageExec::InterruptStoreContent(param) => market.store_content_interrupted = param == 0,
        VintageExec::FinishStoreContent => market.store_content_finished = true,
        VintageExec::UnlockStrategyModule => market.strategy_module_open = true,
        VintageExec::UnlockHelpModule => market.help_module_open = true,
        VintageExec::RefreshHelpCd => market.next_help_round = 0,
    }

    write_detail(world, player, activity, &detail);

    if held(&detail.coins, COIN_B) != coin_b {
        send_coin_info(world, player, activity);
    }

    if first_finish {
        let kind = WatcherTriggerType::VintageMarketContentFinish;
        watcher::report(world, player, kind, 0, 1);
    }

    send_info(world, player, activity);
}

/// Its default coin B, attrs and aims, then its aims for the round.
fn open_store(
    tables: &VintageMarketTables,
    market: &mut VintageMarketBin,
    coins: &mut BTreeMap<u32, u32>,
    store_id: u32,
    rng: &mut WorldRng,
) {
    let Some(row) = tables.stores.get(store_id) else {
        warn!("vintage store {store_id} has no store row, not opened");
        return;
    };

    if market.stores.contains_key(&store_id) {
        debug!("vintage store {store_id} is open already");
        return;
    }

    let coin = coins.entry(COIN_B).or_default();
    let Some(total) = coin.checked_add(row.default_coin) else {
        warn!("vintage store {store_id} not opened, coin B would overflow");
        return;
    };

    *coin = total;

    let defaults = row.attr_list.iter().map(|attr| attr.default_value);
    let store = VintageStoreBin {
        attrs: defaults.clone().collect(),
        aims: defaults.collect(),
        ..VintageStoreBin::default()
    };

    market.stores.insert(store_id, store);
    roll_aims(tables, market, &[store_id], rng);
}

/// The first round and a help skill, once.
fn open_store_content(
    tables: &VintageMarketTables,
    market: &mut VintageMarketBin,
    rng: &mut WorldRng,
) {
    if market.round != 0 {
        debug!(
            "vintage store content is open already, round {}",
            market.round
        );
        return;
    }

    next_round(tables, market, rng);

    let skills: Vec<u32> = tables.help_skills.iter().map(|row| row.id).collect();
    if let Some(&skill) = skills.get(index_below(rng, skills.len())) {
        market.help_skill = skill;
    }
}

/// The last round moves on without new aims, past it nothing moves.
fn next_round(tables: &VintageMarketTables, market: &mut VintageMarketBin, rng: &mut WorldRng) {
    let max = tables.max_round();
    if market.round > max {
        warn!(
            "vintage store round {} is past the last round {max}",
            market.round
        );
        return;
    }

    let rolls = market.round < max;
    market.round += 1;
    market.round_tips_viewed = false;
    if rolls {
        let stores: Vec<u32> = market.stores.keys().copied().collect();
        roll_aims(tables, market, &stores, rng);
    }
}

/// Every store draws its next template row, or none moves.
fn roll_aims(
    tables: &VintageMarketTables,
    market: &mut VintageMarketBin,
    stores: &[u32],
    rng: &mut WorldRng,
) {
    if market.round == 0 {
        return;
    }

    let mut draws = Vec::with_capacity(stores.len());
    for &store_id in stores {
        let Some(draw) = draw_aim(tables, market, store_id, rng) else {
            warn!(
                "vintage store {store_id} drew no aim in round {}, none moves",
                market.round
            );
            return;
        };

        draws.push((store_id, draw));
    }

    for (store_id, draw) in draws {
        let Some(store) = market.stores.get_mut(&store_id) else {
            continue;
        };

        for (aim, add) in store.aims.iter_mut().zip(draw.adds) {
            *aim = aim.saturating_add(add);
        }

        let pool = VintageRandomPoolBin { ids: draw.rest, ..VintageRandomPoolBin::default() };
        store.random_pools.insert(draw.template, pool);
    }
}

/// The store's saved pool for its round template, else the template's rows shuffled.
fn draw_aim(
    tables: &VintageMarketTables,
    market: &VintageMarketBin,
    store_id: u32,
    rng: &mut WorldRng,
) -> Option<AimDraw> {
    let store = market.stores.get(&store_id)?;
    tables.stores.get(store_id)?;
    let template = tables
        .round_store(market.round, store_id)?
        .random_template_id;
    let rows = tables.template_pool(template);
    if rows.is_empty() {
        return None;
    }

    let saved = store.random_pools.get(&template).map(|pool| &pool.ids);
    let mut pool = match saved.filter(|ids| !ids.is_empty()) {
        Some(ids) => ids.clone(),
        None => shuffled(rows, rng),
    };

    let id = pool.remove(0);
    let row = tables.attr_templates.get(id)?;
    if row.add_attr_list.len() != store.aims.len() {
        return None;
    }

    Some(AimDraw {
        template,
        adds: row.add_attr_list.clone(),
        rest: pool,
    })
}

pub(crate) fn shuffled(mut ids: Vec<u32>, rng: &mut WorldRng) -> Vec<u32> {
    for end in (1..ids.len()).rev() {
        ids.swap(end, index_below(rng, end + 1));
    }

    ids
}

fn index_below(rng: &mut WorldRng, len: usize) -> usize {
    let bound = u32::try_from(len).unwrap_or(u32::MAX);
    rng.below(bound.max(1)) as usize
}

/// Checks the market content can be played.
pub(crate) fn check_market(
    world: &World,
    player: Entity,
    detail: &VintageDetailBin,
) -> Result<(), Retcode> {
    if detail.is_content_closed {
        return Err(Retcode::VINTAGE_CONTENT_CLOSED);
    }

    if !detail
        .market
        .as_ref()
        .is_some_and(|market| market.content_open)
    {
        return Err(Retcode::FAIL);
    }

    if !in_own_world(world, player) {
        return Err(Retcode::MP_IN_MP_MODE);
    }

    Ok(())
}

fn check_store(world: &World, player: Entity, detail: &VintageDetailBin) -> Result<(), Retcode> {
    check_market(world, player, detail)?;
    let market = detail.market.clone().unwrap_or_default();
    if market.store_content_finished {
        return Err(Retcode::VINTAGE_STORE_CONTENT_FINISHED);
    }

    if market.store_content_interrupted {
        return Err(Retcode::VINTAGE_STORE_CONTENT_INTERRUPT);
    }

    if market.stores.is_empty() {
        return Err(Retcode::FAIL);
    }

    Ok(())
}

/// The opening vintage and its record, past `check`.
pub(crate) fn open_market(
    world: &World,
    player: Entity,
    check: fn(&World, Entity, &VintageDetailBin) -> Result<(), Retcode>,
) -> Result<(ActivityId, VintageDetailBin), Retcode> {
    let activity = opening_vintage(world, player).ok_or(Retcode::ACTIVITY_CLOSE)?;
    let detail = read_detail::<VintageDetailBin>(world, player, activity).unwrap_or_default();
    check(world, player, &detail)?;

    Ok((activity, detail))
}

pub(crate) fn on_start_store_play(
    world: &mut World,
    ctx: &HandlerCtx,
    req: VintageMarketStartStorePlayReq,
) -> VintageMarketStartStorePlayRsp {
    let outcome = start_store_play(world, ctx.player, req.store_round);
    let (prev_round_coin_b, prev_round_coin_c) = outcome.unwrap_or_default();

    VintageMarketStartStorePlayRsp {
        store_round: outcome.map_or(0, |_| req.store_round),
        prev_round_coin_b,
        prev_round_coin_c,
        retcode: outcome.err().unwrap_or(Retcode::SUCC).0,
        ..VintageMarketStartStorePlayRsp::default()
    }
}

/// The current round marks its tips viewed.
///
/// The previous B and C.
fn start_store_play(world: &mut World, player: Entity, round: u32) -> Result<(u32, u32), Retcode> {
    let (activity, mut detail) = open_market(world, player, check_store)?;
    let max = world
        .resource::<GameData>()
        .0
        .activity()
        .vintage_market
        .max_round();
    let market = detail.market.get_or_insert_default();
    if round != market.round || round > max {
        return Err(Retcode::FAIL);
    }

    market.round_tips_viewed = true;
    let prev = (market.prev_coin_b, market.prev_coin_c);
    write_detail(world, player, activity, &detail);
    send_info(world, player, activity);

    Ok(prev)
}

pub(crate) fn on_finish_store_play(
    world: &mut World,
    ctx: &HandlerCtx,
    req: VintageMarketFinishStorePlayReq,
) -> VintageMarketFinishStorePlayRsp {
    let mut rsp = VintageMarketFinishStorePlayRsp {
        store_round: req.store_round,
        ..VintageMarketFinishStorePlayRsp::default()
    };
    if let Err(code) = finish_store_play(world, ctx.player, &req, &mut rsp) {
        rsp.retcode = code.0;
    }

    rsp
}

/// Finishes a store play, in order: checks, every store's settle, then the coins.
fn finish_store_play(
    world: &mut World,
    player: Entity,
    req: &VintageMarketFinishStorePlayReq,
    rsp: &mut VintageMarketFinishStorePlayRsp,
) -> Result<(), Retcode> {
    let (activity, mut detail) = open_market(world, player, check_store)?;
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().vintage_market;
    let consts = tables.consts.get(activity.0);
    let coin_a = held(&detail.coins, COIN_A);
    let coin_b = held(&detail.coins, COIN_B);

    let market = detail.market.get_or_insert_default();
    if req.store_round != market.round || req.store_round > tables.max_round() {
        return Err(Retcode::FAIL);
    }

    let consts = consts.ok_or(Retcode::FAIL)?;
    check_strategies(market, &req.store_op_list)?;
    let helper = check_help(tables, market, &req.store_op_list)?;

    let mut rng = world.resource_mut::<WorldRng>();
    let (settles, returned) = settle_stores(tables, market, req, coin_a, &mut rng, rsp)?;

    let cost = settles
        .iter()
        .fold(0, |sum: u32, settle| sum.saturating_add(settle.cost));
    let paid_b = coin_b.checked_sub(cost);
    let paid_b = paid_b.ok_or(Retcode::VINTAGE_VIRTUAL_COIN_NOT_ENOUGH)?;
    let (total_a, total_b) = total_income(tables, market.round, &settles, rsp);
    rsp.round_total_income = total_a;
    rsp.round_coin_b_income = total_b;
    rsp.display_return_coin_b = returned.displayed;

    let new_a = coin_a.checked_add(total_a).ok_or(Retcode::FAIL)?;
    let new_b = paid_b.checked_add(total_b);
    let new_b = new_b.and_then(|total| total.checked_add(returned.returned));
    let new_b = new_b.ok_or(Retcode::FAIL)?;

    let prev_c = held(&detail.coins, COIN_C);
    market.prev_coin_b = paid_b;
    market.prev_coin_c = prev_c;
    add_settled_attrs(market, &settles);
    detail.coins.insert(COIN_A, new_a);
    detail.coins.insert(COIN_B, new_b);

    next_round(tables, market, &mut rng);
    market.round_incomes.push(total_a);
    if helper.is_some() {
        market.next_help_round = market.round.saturating_add(consts.help_cd_round);
    }

    rsp.trigger_env_event_list = open_env_events(tables, market);
    rsp.trigger_npc_event_list = open_npc_events(tables, market);
    write_detail(world, player, activity, &detail);

    if let Some(helper) = helper {
        market::send_dividend(
            world,
            player,
            activity,
            helper,
            consts.help_reward_count_limit,
        );
    }

    report_settled_coins(world, player, activity, new_a, prev_c, rsp);

    Ok(())
}

/// Settles every store of the request, refusing when a store's attr ends too low.
fn settle_stores(
    tables: &VintageMarketTables,
    market: &VintageMarketBin,
    req: &VintageMarketFinishStorePlayReq,
    coin_a: u32,
    rng: &mut WorldRng,
    rsp: &mut VintageMarketFinishStorePlayRsp,
) -> Result<(Vec<StoreSettle>, ReturnCoinB), Retcode> {
    let mut settles = Vec::with_capacity(req.store_op_list.len());
    let mut low = Vec::new();
    let mut returned = ReturnCoinB::default();
    let mut roll = |percent| rng.chance(percent, 100);
    for op in &req.store_op_list {
        match settle_store(tables, market, op, coin_a, &mut roll, &mut returned)? {
            Some(settle) => settles.push(settle),
            None => low.push(op.store_id),
        }
    }

    if !low.is_empty() {
        rsp.low_attr_store_list = low;
        return Err(Retcode::VINTAGE_STORE_ATTR_TOO_SMALL);
    }

    Ok((settles, returned))
}

/// The round's coin A and B income, with each store's coin A income in the reply.
fn total_income(
    tables: &VintageMarketTables,
    market_round: u32,
    settles: &[StoreSettle],
    rsp: &mut VintageMarketFinishStorePlayRsp,
) -> (u32, u32) {
    let (mut total_a, mut total_b) = (0_u32, 0_u32);
    for settle in settles {
        let Some(round) = tables.round_store(market_round, settle.store_id) else {
            continue;
        };

        let (income_a, income_b) =
            store_income(tables, round.fixed_income, round.income_factor, settle);
        rsp.store_income_map.insert(settle.store_id, income_a);
        total_a = total_a.saturating_add(income_a);
        total_b = total_b.saturating_add(income_b);
    }

    (total_a, total_b)
}

fn add_settled_attrs(market: &mut VintageMarketBin, settles: &[StoreSettle]) {
    for settle in settles {
        let Some(store) = market.stores.get_mut(&settle.store_id) else {
            continue;
        };

        for (attr, add) in store.attrs.iter_mut().zip(&settle.adds) {
            *attr = attr.saturating_add(*add);
        }
    }
}

/// Reports coin A, updates the conds with the settle marked, and fills the coin C change.
fn report_settled_coins(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    new_a: u32,
    prev_c: u32,
    rsp: &mut VintageMarketFinishStorePlayRsp,
) {
    market::report_coin_a(world, player, new_a);
    world.entity_mut(player).insert(StoreSettling);
    update_record_conds(world, player, activity, Notify::Send);
    world.entity_mut(player).remove::<StoreSettling>();

    let detail = read_detail::<VintageDetailBin>(world, player, activity).unwrap_or_default();
    let coin_c = held(&detail.coins, COIN_C).saturating_add(coin_c_owed(world, player, activity));
    rsp.round_delta_coin_c = coin_c.saturating_sub(prev_c);
    send_info(world, player, activity);
    send_coin_info(world, player, activity);
}

/// Coin C of the auto-grant watchers this settle finished.
///
/// Their grant lands after the reply.
fn coin_c_owed(world: &World, player: Entity, activity: ActivityId) -> u32 {
    let data = &world.resource::<GameData>().0;
    let tables = data.activity();
    let record = world
        .get::<Activities>(player)
        .and_then(|all| all.get(activity));
    let (Some(row), Some(record)) = (tables.activities.get(activity.0), record) else {
        return 0;
    };

    let mut owed: u32 = 0;
    for &id in &row.watchers {
        let Some(config) = tables.watchers.get(id) else {
            continue;
        };

        let live = WatcherId::new(WatcherKind::Activity, id);
        let progress = watcher::progress(world, player, live);
        let finished = progress.is_some_and(|progress| progress.status == WatcherStatus::Finished);
        if !config.is_auto_grant || !finished || record.finished_watchers.contains(&id) {
            continue;
        }

        let Ok(items) = reward::items(data, config.reward_id) else {
            continue;
        };

        for line in items.iter().filter(|line| line.item.0 == COIN_C) {
            owed = owed.saturating_add(line.count);
        }
    }

    owed
}

/// One op per open store, each strategy once.
fn check_strategies(
    market: &VintageMarketBin,
    ops: &[VintageMarketStoreOpInfo],
) -> Result<BTreeMap<u32, Vec<u32>>, Retcode> {
    if ops.len() != market.stores.len() {
        return Err(Retcode::FAIL);
    }

    let mut used = BTreeSet::new();
    let mut chosen = BTreeMap::new();
    for op in ops {
        let store = market.stores.get(&op.store_id).ok_or(Retcode::FAIL)?;
        if chosen.contains_key(&op.store_id) || op.strategy_list.len() > store.slot_count as usize {
            return Err(Retcode::FAIL);
        }

        for &id in &op.strategy_list {
            if id == 0 || !market.unlocked_strategies.contains(&id) || !used.insert(id) {
                return Err(Retcode::FAIL);
            }
        }

        chosen.insert(op.store_id, op.strategy_list.clone());
    }

    Ok(chosen)
}

/// One helper at most, out of cooldown.
fn check_help(
    tables: &VintageMarketTables,
    market: &VintageMarketBin,
    ops: &[VintageMarketStoreOpInfo],
) -> Result<Option<Uid>, Retcode> {
    let mut helper = None;
    for op in ops.iter().filter(|op| op.help_uid != 0) {
        let known = tables.help_skills.contains(op.help_skill_id);
        if helper.is_some() || !known || market.round < market.next_help_round {
            return Err(Retcode::FAIL);
        }
        helper = Some(Uid(op.help_uid));
    }

    Ok(helper)
}

/// One store's settle.
///
/// `None` when an attr ends under its round's low limit.
fn settle_store(
    tables: &VintageMarketTables,
    market: &VintageMarketBin,
    op: &VintageMarketStoreOpInfo,
    coin_a: u32,
    roll: &mut dyn FnMut(u32) -> bool,
    returned: &mut ReturnCoinB,
) -> Result<Option<StoreSettle>, Retcode> {
    let store = market.stores.get(&op.store_id).ok_or(Retcode::FAIL)?;
    let row = tables.stores.get(op.store_id).ok_or(Retcode::FAIL)?;
    let round = tables.round_store(market.round, op.store_id);
    let round = round.ok_or(Retcode::FAIL)?;
    check_attr_counts(store, row, round, op.add_attr_list.len())?;

    let (mut attrs, costs) = raised_attrs(tables, store, op)?;

    let help_skill = if op.help_uid == 0 {
        0
    } else {
        op.help_skill_id
    };

    let effects = store_effects(tables, help_skill, &op.strategy_list, &market.env_events)?;
    effect::on_attrs(&effects, &market.env_events, &mut attrs)?;
    let mut aims: Vec<Buffed> = store
        .aims
        .iter()
        .map(|&base| Buffed { base, buff: 0 })
        .collect();
    effect::on_aims(&effects, op.store_id, &mut aims)?;

    let Some(Reached { actual, finished }) = reached_aims(row, round, &store.aims, &aims, &attrs)?
    else {
        return Ok(None);
    };

    effect::on_return_coin_b(&effects, &finished, &costs, roll, returned)?;
    let mut income = Income::default();
    effect::on_income(&effects, &finished, coin_a, &market.env_events, &mut income)?;
    let reward_factor = reward_factor(round, finished.len(), income.factor)?;

    Ok(Some(StoreSettle {
        store_id: op.store_id,
        adds: op.add_attr_list.clone(),
        attrs: actual,
        cost: costs
            .iter()
            .fold(0, |sum: u32, cost| sum.saturating_add(*cost)),
        reward_factor,
        fixed_income: income.fixed,
    }))
}

/// Fails unless every per-attr list of the store, its row and the round holds one entry per attr.
fn check_attr_counts(
    store: &VintageStoreBin,
    row: &VintageStoreRow,
    round: &VintageRoundStore,
    count: usize,
) -> Result<(), Retcode> {
    let lengths = [
        store.attrs.len(),
        store.aims.len(),
        row.attr_list.len(),
        round.attr_low_limit_factors.len(),
    ];
    if lengths.iter().any(|&len| len != count) {
        return Err(Retcode::FAIL);
    }

    Ok(())
}

/// The round's reward factor, full only when every attr finished, plus the income bonus.
fn reward_factor(round: &VintageRoundStore, finished: usize, bonus: f32) -> Result<f32, Retcode> {
    let base_factor = if finished == ATTR_COUNT {
        round.reward_factor
    } else {
        1.0
    };

    let reward_factor = bonus + base_factor;
    if reward_factor < 0.0 {
        return Err(Retcode::FAIL);
    }

    Ok(reward_factor)
}

/// Each attr raised by the op, with the cost of its raise.
fn raised_attrs(
    tables: &VintageMarketTables,
    store: &VintageStoreBin,
    op: &VintageMarketStoreOpInfo,
) -> Result<(Vec<Buffed>, Vec<u32>), Retcode> {
    let count = op.add_attr_list.len();
    let mut attrs = Vec::with_capacity(count);
    let mut costs = Vec::with_capacity(count);
    for (index, (&attr, &add)) in store.attrs.iter().zip(&op.add_attr_list).enumerate() {
        let level = attr.checked_add(add).ok_or(Retcode::FAIL)?;
        costs.push(level_cost(tables, op.store_id, index, attr, level)?);
        attrs.push(Buffed { base: level, buff: 0 });
    }

    Ok((attrs, costs))
}

/// What a store's attrs reached against their aims.
struct Reached {
    /// Each attr clamped to its max.
    actual: Vec<u32>,
    /// Indexes of the attrs that reach their aim.
    finished: Vec<usize>,
}

/// The attrs reached against their aims, `None` when one ends under its low limit.
fn reached_aims(
    row: &VintageStoreRow,
    round: &VintageRoundStore,
    store_aims: &[u32],
    aims: &[Buffed],
    attrs: &[Buffed],
) -> Result<Option<Reached>, Retcode> {
    let mut actual = Vec::with_capacity(attrs.len());
    let mut finished = Vec::new();
    for (index, (aim, attr)) in aims.iter().zip(attrs).enumerate() {
        let aim = total(*aim).ok_or(Retcode::FAIL)?;
        let attr = total(*attr).ok_or(Retcode::VINTAGE_STORE_ATTR_LESS_THAN_ZERO)?;
        let least = (aim as f32 * round.attr_low_limit_factors[index]).floor() as u32;
        if attr < least {
            return Ok(None);
        }

        let attr = attr.min(row.attr_list[index].max_value);
        if store_aims[index] <= attr {
            finished.push(index);
        }

        actual.push(attr);
    }

    Ok(Some(Reached { actual, finished }))
}

/// The cost of an attr's raise: the cumulative cost difference, both levels in the table.
fn level_cost(
    tables: &VintageMarketTables,
    store_id: u32,
    index: usize,
    from: u32,
    to: u32,
) -> Result<u32, Retcode> {
    let high = tables.attr_cost(store_id, index, to).ok_or(Retcode::FAIL)?;
    let low = tables
        .attr_cost(store_id, index, from)
        .ok_or(Retcode::FAIL)?;

    high.checked_sub(low).ok_or(Retcode::FAIL)
}

/// The store effect order: the help skill, the strategies, then the open env events.
fn store_effects<'a>(
    tables: &'a VintageMarketTables,
    help_skill: u32,
    strategies: &[u32],
    envs: &BTreeMap<u32, u32>,
) -> Result<Vec<&'a VintageMarketEffect>, Retcode> {
    let mut effects = Vec::new();
    if help_skill != 0 {
        let row = tables.help_skills.get(help_skill).ok_or(Retcode::FAIL)?;
        effects.push(&row.effect);
    }

    for &id in strategies {
        let row = tables.skills.get(id).ok_or(Retcode::FAIL)?;
        effects.extend(&row.effect_list);
    }

    for &id in envs.keys() {
        let row = tables.env_events.get(id).ok_or(Retcode::FAIL)?;
        effects.extend(&row.effect_list);
    }

    Ok(effects)
}

/// The store income, floored: coin A from the attrs, coin B from the round and coin A.
fn store_income(
    tables: &VintageMarketTables,
    fixed_income: u32,
    income_factor: f32,
    settle: &StoreSettle,
) -> (u32, u32) {
    let attrs = settle.attrs.iter();
    let product: f32 = attrs
        .map(|&attr| attr as f32 * tables.attr_factor(attr))
        .sum();
    let coin_a = product * settle.reward_factor + settle.fixed_income as f32;
    let coin_b = fixed_income as f32 + coin_a * income_factor;

    (coin_a.floor() as u32, coin_b.floor() as u32)
}

fn total(value: Buffed) -> Option<u32> {
    u32::try_from(i64::from(value.base) + i64::from(value.buff)).ok()
}

/// Expired envs drop, the finished round's envs open.
fn open_env_events(tables: &VintageMarketTables, market: &mut VintageMarketBin) -> Vec<u32> {
    let round = market.round;
    if round == 0 {
        return Vec::new();
    }

    market.env_events.retain(|_, last| *last >= round);

    let mut opened = Vec::new();
    for id in tables.round_events(round - 1, VintageEventKind::Env) {
        let Some(row) = tables.env_events.get(id) else {
            warn!("vintage env event {id} has no row");
            continue;
        };

        if row.duration == 0 || market.env_events.contains_key(&id) {
            continue;
        }

        market
            .env_events
            .insert(id, round.saturating_add(row.duration - 1));
        opened.push(id);
    }

    opened
}

/// The finished round's npc events open until their last round.
fn open_npc_events(tables: &VintageMarketTables, market: &mut VintageMarketBin) -> Vec<u32> {
    let round = market.round;
    if round == 0 {
        return Vec::new();
    }

    let mut opened = Vec::new();
    for id in tables.round_events(round - 1, VintageEventKind::Npc) {
        let Some(row) = tables.npc_events.get(id) else {
            warn!("vintage npc event {id} has no row");
            continue;
        };

        if row.duration == 0 || market.npc_events.contains_key(&id) {
            continue;
        }

        let event = VintageNpcEventBin {
            last_round: round.saturating_add(row.duration - 1),
            ..VintageNpcEventBin::default()
        };

        market.npc_events.insert(id, event);
        opened.push(id);
    }

    opened
}

pub(crate) fn on_unlock_slot(
    world: &mut World,
    ctx: &HandlerCtx,
    req: VintageMarketStoreUnlockSlotReq,
) -> VintageMarketStoreUnlockSlotRsp {
    let outcome = unlock_slot(world, ctx.player, req.store_id);

    VintageMarketStoreUnlockSlotRsp {
        store_id: req.store_id,
        slot_count: outcome.unwrap_or(0),
        retcode: outcome.err().unwrap_or(Retcode::SUCC).0,
        ..VintageMarketStoreUnlockSlotRsp::default()
    }
}

/// Unlocks a slot: the next `slotCost` of coin C buys one more.
fn unlock_slot(world: &mut World, player: Entity, store_id: u32) -> Result<u32, Retcode> {
    let (activity, mut detail) = open_market(world, player, check_store)?;
    let data = world.resource::<GameData>().0.clone();
    let row = data.activity().vintage_market.stores.get(store_id);
    let coin_c = held(&detail.coins, COIN_C);

    let market = detail.market.get_or_insert_default();
    let store = market.stores.get_mut(&store_id).ok_or(Retcode::FAIL)?;
    let row = row.ok_or(Retcode::FAIL)?;
    let cost = row.slot_cost.get(store.slot_count as usize);
    let cost = *cost.ok_or(Retcode::FAIL)?;
    let left = coin_c.checked_sub(cost);
    let left = left.ok_or(Retcode::VINTAGE_VIRTUAL_COIN_NOT_ENOUGH)?;

    store.slot_count += 1;

    let slot_count = store.slot_count;

    detail.coins.insert(COIN_C, left);
    write_detail(world, player, activity, &detail);
    send_info(world, player, activity);
    send_coin_info(world, player, activity);

    Ok(slot_count)
}

pub(crate) fn on_choose_strategy(
    world: &mut World,
    ctx: &HandlerCtx,
    req: VintageMarketStoreChooseStrategyReq,
) -> VintageMarketStoreChooseStrategyRsp {
    let outcome = choose_strategy(world, ctx.player, &req.store_op_list);

    VintageMarketStoreChooseStrategyRsp {
        retcode: outcome.err().unwrap_or(Retcode::SUCC).0,
        ..VintageMarketStoreChooseStrategyRsp::default()
    }
}

/// Each store keeps the strategies its op names.
fn choose_strategy(
    world: &mut World,
    player: Entity,
    ops: &[VintageMarketStoreOpInfo],
) -> Result<(), Retcode> {
    let (activity, mut detail) = open_market(world, player, check_store)?;
    let market = detail.market.get_or_insert_default();
    let mut chosen = check_strategies(market, ops)?;

    for (store_id, store) in &mut market.stores {
        store.strategies = chosen.remove(store_id).unwrap_or_default();
    }

    write_detail(world, player, activity, &detail);
    send_info(world, player, activity);

    Ok(())
}

pub(crate) fn on_view_strategy(
    world: &mut World,
    ctx: &HandlerCtx,
    req: VintageMarketStoreViewStrategyReq,
) -> VintageMarketStoreViewStrategyRsp {
    let outcome = view_strategies(world, ctx.player, &req.strategy_list);

    VintageMarketStoreViewStrategyRsp {
        strategy_id: req.strategy_id,
        retcode: outcome.err().unwrap_or(Retcode::SUCC).0,
        ..VintageMarketStoreViewStrategyRsp::default()
    }
}

/// Unlocked strategies, none named twice, join the viewed.
fn view_strategies(world: &mut World, player: Entity, ids: &[u32]) -> Result<(), Retcode> {
    let (activity, mut detail) = open_market(world, player, check_store)?;
    let market = detail.market.get_or_insert_default();
    let viewing: BTreeSet<u32> = ids.iter().copied().collect();
    let locked = viewing
        .iter()
        .any(|id| !market.unlocked_strategies.contains(id));
    if viewing.is_empty() || viewing.len() != ids.len() || locked {
        return Err(Retcode::FAIL);
    }

    let mut viewed: BTreeSet<u32> = market.viewed_strategies.iter().copied().collect();
    viewed.extend(viewing);
    market.viewed_strategies = viewed.into_iter().collect();
    write_detail(world, player, activity, &detail);
    send_info(world, player, activity);

    Ok(())
}

/// `param[0]` below the store round.
pub(crate) fn round_met(detail: &VintageDetailBin, item: &ActivityCondItem) -> bool {
    let param = item.params.first();
    let least = param.and_then(|param| param.trim().parse::<u32>().ok());
    let round = detail.market.as_ref().map_or(0, |market| market.round);

    least.is_some_and(|least| least < round)
}

/// Inside a settle, or once finished.
pub(crate) fn settle_met(world: &World, player: Entity, detail: &VintageDetailBin) -> bool {
    let finished = detail.market.as_ref();
    let finished = finished.is_some_and(|market| market.store_content_finished);

    world.get::<StoreSettling>(player).is_some() || finished
}

/// The open stores.
pub(crate) fn store_infos(market: &VintageMarketBin) -> Vec<VintageMarketStoreInfo> {
    let stores = market.stores.iter();
    let info = stores.map(|(&store_id, store)| VintageMarketStoreInfo {
        store_id,
        cur_attr_list: store.attrs.clone(),
        next_aim_attr_list: store.aims.clone(),
        strategy_list: store.strategies.clone(),
        slot_count: store.slot_count,
        ..VintageMarketStoreInfo::default()
    });

    info.collect()
}

fn held(coins: &BTreeMap<u32, u32>, coin: u32) -> u32 {
    coins.get(&coin).copied().unwrap_or(0)
}

#[cfg(test)]
pub(crate) mod tests {
    use open_shen_player_core::item::AppliedVirtual;
    use open_shen_proto::game::{
        ActivityCoinInfoNotify, ActivityTakeWatcherRewardReq, ActivityTakeWatcherRewardRsp,
    };
    use open_shen_resources::{
        ActivityCondExec, ActivityCondRow, ActivityWatcherRow, DropTables, LogicType,
        NewActivityActionType, NewActivityCondType, ResourcePack, RewardRow, Table, TriggerConfig,
        TypeName, VintageAttrFactorRow, VintageAttrTemplateRow, VintageAttrUpgradeCost,
        VintageAttrUpgradeRow, VintageDealRow, VintageEnvEventRow, VintageEventRow,
        VintageEventTrigger, VintageHelpSkillRow, VintageMarketConstRow,
        VintageMarketEffectType as Effect, VintageNpcEventBranch, VintageNpcEventRow,
        VintageRoundRow, VintageRoundStore, VintageSkillRow, VintageStoreAttr, VintageStoreRow,
        VintageTraderDemand,
    };
    use open_shen_types::{ItemCount, ItemId, RewardId, TalkId};

    use super::*;
    use crate::activities::vintage::market::SendVintageDividend;
    use crate::testing::*;

    pub(crate) const NPC_EVENT: u32 = 401;
    pub(crate) const NPC_TALK: TalkId = TalkId(4_009_001);
    pub(crate) const NPC_REWARD: RewardId = RewardId(3_057_409);
    pub(crate) const TRADER: u32 = 30_235;
    pub(crate) const HELPER: Uid = Uid(20_002);
    const ENV_EVENT: u32 = 301;
    const HELP_SKILL: u32 = 601;
    const STRATEGIES: [u32; 2] = [501, 502];
    const CONTENT_FINISH_WATCHER: u32 = 12_016_049;
    const POPULARITY_REWARD: RewardId = RewardId(3_057_408);
    /// An auto-grant coin A watcher paying coin C, rows 12016042 to 12016048.
    const COIN_C_WATCHER: u32 = 12_016_042;
    const COIN_C_REWARD: RewardId = RewardId(3_057_419);
    const RETURN_STRATEGY: u32 = 503;
    /// Store round past 2 inside a settle: row 2016029 with its finish exec.
    const COND_STORE_SETTLE: u32 = 2_016_029;

    fn effect(effect_type: Effect, params: &[u32]) -> VintageMarketEffect {
        VintageMarketEffect {
            effect_type: TypeName::Known(effect_type),
            params: params.to_vec(),
        }
    }

    /// Stores 1 and 2 at 100 a attr.
    ///
    /// Rounds 1 to 3, and an attr level's cumulative cost is itself.
    fn market_tables() -> VintageMarketTables {
        let attr = VintageStoreAttr { default_value: 100, max_value: 150 };
        let store = |store_id| VintageStoreRow {
            store_id,
            attr_list: vec![attr; 3],
            default_coin: 2000,
            slot_cost: vec![100, 200],
        };

        let round_store = |random_template_id| VintageRoundStore {
            attr_low_limit_factors: vec![0.5; 3],
            fixed_income: 1000,
            income_factor: 0.5,
            random_template_id,
            reward_factor: 1.5,
        };

        let round = |id| VintageRoundRow {
            id,
            store_list: vec![round_store(11), round_store(21)],
        };

        let cost = VintageAttrUpgradeCost { cost: vec![10; 3] };
        let upgrade =
            |level| VintageAttrUpgradeRow { id: level, store_config: vec![cost.clone(); 2] };
        let template = |id, template_id, add_attr_list| VintageAttrTemplateRow {
            id,
            template_id,
            add_attr_list,
        };

        let factor = |id, attr_value, factor| VintageAttrFactorRow { id, attr_value, factor };
        let event = |id, effect_type, effect_param| VintageEventRow {
            id,
            trigger_type: TypeName::Known(VintageEventTrigger::Round),
            trigger_param: 1,
            effect_type: TypeName::Known(effect_type),
            effect_param,
        };

        let env = VintageEnvEventRow {
            id: ENV_EVENT,
            duration: 2,
            effect_list: vec![effect(Effect::AttrAddFixed, &[1, 10])],
        };

        let npc = VintageNpcEventRow {
            id: NPC_EVENT,
            duration: 1,
            branch_list: vec![VintageNpcEventBranch { talk_id: NPC_TALK, reward_id: NPC_REWARD }],
            reward_skill_list: STRATEGIES.to_vec(),
        };

        let skills = vec![
            VintageSkillRow {
                id: STRATEGIES[0],
                effect_list: vec![effect(Effect::AttrAddFixed, &[2, 20])],
            },
            VintageSkillRow {
                id: STRATEGIES[1],
                effect_list: vec![effect(Effect::RewardFactor, &[10])],
            },
            VintageSkillRow {
                id: RETURN_STRATEGY,
                effect_list: vec![effect(Effect::ProbReturnCostWhenAttrGeAim, &[1, 50, 100])],
            },
        ];
        let help = VintageHelpSkillRow {
            id: HELP_SKILL,
            effect: effect(Effect::AimAttrSubFixed, &[1, 1, 50]),
        };

        let consts = VintageMarketConstRow {
            id: VINTAGE,
            help_cd_round: 2,
            help_reward: 1000,
            help_reward_count_limit: 1,
            help_display_count_limit: 2,
        };

        VintageMarketTables {
            stores: Table::from_rows("stores", vec![store(1), store(2)]).unwrap(),
            rounds: Table::from_rows("rounds", (1..=3).map(round).collect()).unwrap(),
            attr_upgrades: Table::from_rows(
                "upgrades",
                (0..=30).map(|n| upgrade(n * 10)).collect(),
            )
            .unwrap(),
            attr_templates: Table::from_rows(
                "templates",
                vec![
                    template(1, 11, vec![10, 0, 0]),
                    template(2, 11, vec![0, 10, 0]),
                    template(3, 21, vec![0, 0, 0]),
                ],
            )
            .unwrap(),
            attr_factors: Table::from_rows("factors", vec![factor(1, 0, 1.0), factor(2, 120, 2.0)])
                .unwrap(),
            events: Table::from_rows(
                "events",
                vec![
                    event(1, VintageEventKind::Env, ENV_EVENT),
                    event(2, VintageEventKind::Npc, NPC_EVENT),
                ],
            )
            .unwrap(),
            env_events: Table::from_rows("envs", vec![env]).unwrap(),
            npc_events: Table::from_rows("npcs", vec![npc]).unwrap(),
            skills: Table::from_rows("skills", skills).unwrap(),
            help_skills: Table::from_rows("help skills", vec![help]).unwrap(),
            consts: Table::from_rows("consts", vec![consts]).unwrap(),
        }
    }

    /// The test pack with the market, `TRADER` asking five `MARKET_QUEST_ITEM` at 140 coin A.
    pub(crate) fn store_pack() -> ResourcePack {
        let mut tables = activity_tables();
        tables.vintage_market = market_tables();
        let deal = VintageDealRow {
            item_id: MARKET_QUEST_ITEM,
            trader_config: vec![VintageTraderDemand { id: TRADER, num: 5, price: 140 }],
        };

        tables.vintage_deals = Table::from_rows("deals", vec![deal]).unwrap();

        let mut activities: Vec<_> = tables.activities.iter().cloned().collect();
        for row in activities
            .iter_mut()
            .filter(|row| row.activity_id == VINTAGE)
        {
            row.cond_group.push(COND_STORE_SETTLE);
            row.watchers
                .extend([CONTENT_FINISH_WATCHER, COIN_C_WATCHER]);
        }

        tables.activities = Table::from_rows("activities", activities).unwrap();
        let item = |cond_type, params: &[&str]| ActivityCondItem {
            cond_type: TypeName::Known(cond_type),
            params: params.iter().map(|param| (*param).into()).collect(),
        };

        let settle = ActivityCondRow {
            cond_id: COND_STORE_SETTLE,
            items: vec![
                item(NewActivityCondType::VintageStoreRound, &["2"]),
                item(NewActivityCondType::VintageStoreRoundSettle, &[]),
            ],
            cond_comb: LogicType::None,
            meet_exec: vec![ActivityCondExec {
                exec_type: TypeName::Known(NewActivityActionType::VintageFinishMarketShopContent),
                param: Vec::new(),
            }],
            ..ActivityCondRow::default()
        };

        let mut conds: Vec<_> = tables.conds.iter().cloned().collect();
        conds.push(settle);
        tables.conds = Table::from_rows("conds", conds).unwrap();
        let finish = ActivityWatcherRow {
            id: CONTENT_FINISH_WATCHER,
            trigger_config: TriggerConfig {
                trigger: TypeName::Known(WatcherTriggerType::VintageMarketContentFinish),
                params: Default::default(),
            },
            progress: 1,
            reward_id: POPULARITY_REWARD,
            ..ActivityWatcherRow::default()
        };

        let mut coin_a_params: [Box<str>; 5] = Default::default();
        coin_a_params[0] = "10000".into();
        let coin_c = ActivityWatcherRow {
            id: COIN_C_WATCHER,
            trigger_config: TriggerConfig {
                trigger: TypeName::Known(WatcherTriggerType::VintageMarketCoinA),
                params: coin_a_params,
            },
            progress: 1,
            reward_id: COIN_C_REWARD,
            is_auto_grant: true,
            ..ActivityWatcherRow::default()
        };

        let mut watchers: Vec<_> = tables.watchers.iter().cloned().collect();
        watchers.extend([finish, coin_c]);
        tables.watchers = Table::from_rows("watchers", watchers).unwrap();

        let coin = |item, count| ItemCount { item: ItemId(item), count };
        let reward = |reward_id, reward_item_list| RewardRow { reward_id, reward_item_list };
        let popularity = AppliedVirtual::VintagePopularity.item_id().0;
        let rewards = vec![
            reward(NPC_REWARD, vec![coin(COIN_A, 500), coin(COIN_C, 50)]),
            reward(POPULARITY_REWARD, vec![coin(popularity, 20)]),
            reward(COIN_C_REWARD, vec![coin(COIN_C, 100)]),
        ];
        let mut pack = test_pack();
        pack.set_activity(tables);
        pack.set_drops(DropTables {
            rewards: Table::from_rows("rewards", rewards).unwrap(),
            ..DropTables::default()
        });

        pack
    }

    pub(crate) fn detail(harness: &Harness) -> VintageDetailBin {
        let detail = read_detail(&harness.world, harness.player, ActivityId(VINTAGE));
        detail.unwrap_or_default()
    }

    pub(crate) fn market(harness: &Harness) -> VintageMarketBin {
        detail(harness).market.unwrap_or_default()
    }

    pub(crate) fn coin(harness: &Harness, coin: u32) -> u32 {
        detail(harness).coins.get(&coin).copied().unwrap_or(0)
    }

    pub(crate) fn edit(harness: &mut Harness, change: impl FnOnce(&mut VintageDetailBin)) {
        let mut detail = detail(harness);
        change(&mut detail);
        write_detail(
            &mut harness.world,
            harness.player,
            ActivityId(VINTAGE),
            &detail,
        );
    }

    pub(crate) fn exec(harness: &mut Harness, exec: VintageExec) {
        run_exec(
            &mut harness.world,
            harness.player,
            ActivityId(VINTAGE),
            exec,
        );
        harness.settle();
    }

    /// The market and stores 1 and 2 open in round 1, every aim 100.
    pub(crate) fn opened() -> Harness {
        let mut harness = Harness::open_in(VINTAGE, store_pack());
        exec(&mut harness, VintageExec::OpenMarketContent);
        exec(&mut harness, VintageExec::OpenStore(1));
        exec(&mut harness, VintageExec::OpenStore(2));
        exec(&mut harness, VintageExec::OpenStoreContent);
        edit(&mut harness, |detail| {
            let market = detail.market.get_or_insert_default();
            for store in market.stores.values_mut() {
                store.aims = vec![100; 3];
            }
        });

        harness.sent();

        harness
    }

    fn op(store_id: u32, add_attr_list: &[u32], strategy_list: &[u32]) -> VintageMarketStoreOpInfo {
        VintageMarketStoreOpInfo {
            store_id,
            add_attr_list: add_attr_list.to_vec(),
            strategy_list: strategy_list.to_vec(),
            ..VintageMarketStoreOpInfo::default()
        }
    }

    fn finish(
        harness: &mut Harness,
        store_round: u32,
        store_op_list: Vec<VintageMarketStoreOpInfo>,
    ) -> VintageMarketFinishStorePlayRsp {
        let req = VintageMarketFinishStorePlayReq {
            store_round,
            store_op_list,
            ..VintageMarketFinishStorePlayReq::default()
        };

        harness.request(req.into())
    }

    fn plain_ops() -> Vec<VintageMarketStoreOpInfo> {
        vec![op(1, &[20, 0, 0], &[]), op(2, &[0, 0, 0], &[])]
    }

    #[test]
    fn the_market_execs_open_the_market_its_stores_and_the_first_round() {
        let mut harness = Harness::open_in(VINTAGE, store_pack());
        exec(&mut harness, VintageExec::OpenMarketContent);
        exec(&mut harness, VintageExec::OpenStore(1));
        exec(&mut harness, VintageExec::OpenStore(1));
        exec(&mut harness, VintageExec::OpenStore(2));
        assert_eq!(market(&harness).round, 0);
        assert_eq!(market(&harness).stores[&1].aims, [100; 3]);

        exec(&mut harness, VintageExec::OpenStoreContent);
        exec(&mut harness, VintageExec::OpenStoreContent);

        let market = market(&harness);
        assert!(market.content_open);
        assert_eq!((market.round, market.help_skill), (1, HELP_SKILL));
        assert_eq!(coin(&harness, COIN_B), 4000);

        let store = &market.stores[&1];
        assert_eq!((&store.attrs, store.slot_count), (&vec![100; 3], 0));
        assert_eq!(store.aims.iter().sum::<u32>(), 310);
        assert_eq!(store.random_pools[&11].ids.len(), 1);
        assert_eq!(market.stores[&2].aims, [100; 3]);
    }

    #[test]
    fn the_flag_execs_run_and_the_finish_reports_once() {
        let mut harness = opened();
        exec(&mut harness, VintageExec::InterruptStoreContent(0));
        assert!(market(&harness).store_content_interrupted);
        exec(&mut harness, VintageExec::InterruptStoreContent(1));
        assert!(!market(&harness).store_content_interrupted);
        edit(&mut harness, |detail| {
            detail.market.get_or_insert_default().next_help_round = 4
        });

        exec(&mut harness, VintageExec::RefreshHelpCd);
        exec(&mut harness, VintageExec::UnlockStrategyModule);
        exec(&mut harness, VintageExec::UnlockHelpModule);

        exec(&mut harness, VintageExec::FinishStoreContent);
        exec(&mut harness, VintageExec::FinishStoreContent);

        let market = market(&harness);
        assert_eq!(market.next_help_round, 0);
        assert!(market.strategy_module_open && market.help_module_open);
        assert!(market.store_content_finished);
        assert_eq!(harness.watcher_cur(CONTENT_FINISH_WATCHER), 1);
        exec(&mut harness, VintageExec::CloseContent);
        assert!(detail(&harness).is_content_closed);
    }

    #[test]
    fn each_round_draws_every_store_s_aims_from_its_template_pool() {
        let tables = market_tables();
        let mut rng = WorldRng::from_seed(7);
        let mut market = VintageMarketBin::default();
        let mut coins = BTreeMap::new();
        open_store(&tables, &mut market, &mut coins, 1, &mut rng);

        let aim_sum = |market: &VintageMarketBin| market.stores[&1].aims.iter().sum::<u32>();

        let mut sums = Vec::new();
        for _ in 0..5 {
            next_round(&tables, &mut market, &mut rng);
            sums.push((market.round, aim_sum(&market)));
        }

        assert_eq!(sums, [(1, 310), (2, 320), (3, 330), (4, 330), (4, 330)]);
        let mut aims = market.stores[&1].aims.clone();
        aims.sort_unstable();
        assert_eq!(aims[0], 100);
    }

    #[test]
    fn one_store_without_a_round_template_holds_every_store_s_aims() {
        let tables = market_tables();
        let mut rng = WorldRng::from_seed(7);
        let mut market = VintageMarketBin::default();
        let mut coins = BTreeMap::new();
        open_store(&tables, &mut market, &mut coins, 1, &mut rng);

        let stray = VintageStoreBin { aims: vec![1; 3], ..VintageStoreBin::default() };
        market.stores.insert(3, stray);

        next_round(&tables, &mut market, &mut rng);

        assert_eq!(market.round, 1);
        assert_eq!(market.stores[&1].aims, [100; 3]);
    }

    #[test]
    fn the_store_checks_run_in_a_fixed_order() {
        let start = |harness: &mut Harness| {
            let req = VintageMarketStartStorePlayReq {
                store_round: 1,
                ..VintageMarketStartStorePlayReq::default()
            };
            let rsp: VintageMarketStartStorePlayRsp = harness.request(req.into());

            rsp.retcode
        };

        let mut closed = Harness::open_in(VINTAGE, store_pack());
        assert_eq!(start(&mut closed), Retcode::FAIL.0);
        let mut harness = opened();
        let codes = [
            Retcode::VINTAGE_CONTENT_CLOSED,
            Retcode::VINTAGE_STORE_CONTENT_FINISHED,
            Retcode::VINTAGE_STORE_CONTENT_INTERRUPT,
            Retcode::FAIL,
        ];

        let mut seen = Vec::new();
        for step in 0..codes.len() {
            let mut each = opened();
            edit(&mut each, |detail| {
                let market = detail.market.get_or_insert_default();
                match step {
                    0 => detail.is_content_closed = true,
                    1 => market.store_content_finished = true,
                    2 => market.store_content_interrupted = true,
                    _ => market.stores.clear(),
                }
            });

            seen.push(start(&mut each));
        }

        assert_eq!(seen, codes.map(|code| code.0));
        assert_eq!(start(&mut harness), 0);
    }

    #[test]
    fn starting_the_current_round_answers_the_previous_coins_and_views_its_tips() {
        let mut harness = opened();
        edit(&mut harness, |detail| {
            let market = detail.market.get_or_insert_default();
            (market.prev_coin_b, market.prev_coin_c) = (3980, 40);
        });

        let start = |harness: &mut Harness, store_round| {
            let req = VintageMarketStartStorePlayReq {
                store_round,
                ..VintageMarketStartStorePlayReq::default()
            };
            let rsp: VintageMarketStartStorePlayRsp = harness.request(req.into());

            (
                rsp.store_round,
                rsp.prev_round_coin_b,
                rsp.prev_round_coin_c,
                rsp.retcode,
            )
        };

        assert_eq!(start(&mut harness, 2), (0, 0, 0, Retcode::FAIL.0));
        assert_eq!(start(&mut harness, 1), (1, 3980, 40, 0));
        assert!(market(&harness).round_tips_viewed);
    }

    #[test]
    fn a_finish_pays_the_raise_adds_the_income_and_moves_the_round() {
        let mut harness = opened();

        let rsp = finish(&mut harness, 1, plain_ops());

        assert_eq!((rsp.retcode, rsp.store_round), (0, 1));
        assert_eq!(rsp.store_income_map, BTreeMap::from([(1, 660), (2, 450)]));
        assert_eq!(
            (rsp.round_total_income, rsp.round_coin_b_income),
            (1110, 2555)
        );
        assert_eq!(
            (rsp.trigger_env_event_list, rsp.trigger_npc_event_list),
            (vec![ENV_EVENT], vec![NPC_EVENT])
        );
        assert_eq!(
            (coin(&harness, COIN_A), coin(&harness, COIN_B)),
            (1110, 6535)
        );

        let market = market(&harness);
        assert_eq!((market.round, market.prev_coin_b), (2, 3980));
        assert_eq!(market.stores[&1].attrs, [120, 100, 100]);
        assert_eq!(market.round_incomes, [1110]);
        assert_eq!(market.env_events, BTreeMap::from([(ENV_EVENT, 3)]));
        assert_eq!(market.npc_events[&NPC_EVENT].last_round, 2);
        assert_eq!(harness.sent_of::<ActivityCoinInfoNotify>().len(), 1);
    }

    #[test]
    fn an_attr_under_its_aim_settles_without_the_round_reward_factor() {
        let mut harness = opened();
        edit(&mut harness, |detail| {
            let market = detail.market.get_or_insert_default();
            market.stores.get_mut(&2).unwrap().aims = vec![120, 100, 100];
        });

        let rsp = finish(&mut harness, 1, plain_ops());

        assert_eq!(rsp.store_income_map, BTreeMap::from([(1, 660), (2, 300)]));
    }

    #[test]
    fn a_raised_attr_settles_clamped_to_its_max_and_keeps_the_raw_level() {
        let mut harness = opened();
        let ops = vec![op(1, &[60, 0, 0], &[]), op(2, &[0; 3], &[])];

        let rsp = finish(&mut harness, 1, ops);

        assert_eq!((rsp.retcode, rsp.store_income_map[&1]), (0, 750));
        assert_eq!(market(&harness).stores[&1].attrs, [160, 100, 100]);
    }

    #[test]
    fn a_help_skill_s_aim_buff_never_finishes_an_attr_under_its_base_aim() {
        let mut harness = opened();
        edit(&mut harness, |detail| {
            let market = detail.market.get_or_insert_default();
            market.stores.get_mut(&1).unwrap().aims = vec![140, 100, 100];
        });

        let mut ops = vec![op(1, &[0; 3], &[]), op(2, &[0; 3], &[])];
        ops[0].help_uid = HELPER.0;
        ops[0].help_skill_id = HELP_SKILL;

        let rsp = finish(&mut harness, 1, ops);

        assert_eq!((rsp.retcode, rsp.store_income_map[&1]), (0, 300));
    }

    #[test]
    fn an_open_env_event_raises_its_attr_in_every_store_s_settle() {
        let mut harness = opened();
        edit(&mut harness, |detail| {
            let market = detail.market.get_or_insert_default();
            market.env_events.insert(ENV_EVENT, 1);
        });

        let rsp = finish(&mut harness, 1, plain_ops());

        assert_eq!(rsp.store_income_map, BTreeMap::from([(1, 690), (2, 465)]));
    }

    #[test]
    fn a_return_strategy_pays_a_finished_attr_s_raise_back_in_coin_b() {
        let mut harness = opened();
        edit(&mut harness, |detail| {
            let market = detail.market.get_or_insert_default();
            market.unlocked_strategies = vec![RETURN_STRATEGY];
            market.stores.get_mut(&1).unwrap().slot_count = 1;
        });

        let ops = vec![op(1, &[20, 0, 0], &[RETURN_STRATEGY]), op(2, &[0; 3], &[])];

        let rsp = finish(&mut harness, 1, ops);

        assert_eq!((rsp.retcode, rsp.display_return_coin_b), (0, 20));
        assert_eq!(coin(&harness, COIN_B), 6555);
    }

    #[test]
    fn the_coin_c_delta_counts_what_the_coin_a_watchers_pay_in_the_settle() {
        let mut harness = opened();
        edit(&mut harness, |detail| {
            detail.coins.insert(COIN_A, 9_000);
            detail.coins.insert(COIN_C, 40);
        });

        let rsp = finish(&mut harness, 1, plain_ops());

        assert_eq!(rsp.round_delta_coin_c, 100);
        assert_eq!(coin(&harness, COIN_C), 140);
        assert_eq!(market(&harness).prev_coin_c, 40);
    }

    #[test]
    fn opening_a_store_sends_its_coin_b_once() {
        let mut harness = Harness::open_in(VINTAGE, store_pack());
        exec(&mut harness, VintageExec::OpenMarketContent);
        harness.sent();

        exec(&mut harness, VintageExec::OpenStore(1));
        let opened = harness.sent_of::<ActivityCoinInfoNotify>();
        exec(&mut harness, VintageExec::OpenStore(1));

        assert_eq!(opened.len(), 1);
        assert_eq!(opened[0].activity_coin_map[&COIN_B], 2000);
        assert!(harness.sent_of::<ActivityCoinInfoNotify>().is_empty());
    }

    #[test]
    fn the_content_finish_watcher_s_popularity_reward_can_be_claimed() {
        let mut harness = opened();
        exec(&mut harness, VintageExec::FinishStoreContent);
        let req = ActivityTakeWatcherRewardReq {
            activity_id: VINTAGE,
            watcher_id: CONTENT_FINISH_WATCHER,
            ..ActivityTakeWatcherRewardReq::default()
        };

        let rsp: ActivityTakeWatcherRewardRsp = harness.request(req.into());

        let popularity = AppliedVirtual::VintagePopularity.item_id().0;
        assert_eq!(rsp.retcode, 0);
        assert_eq!(coin(&harness, popularity), 20);
    }

    #[test]
    fn the_settle_cond_meets_inside_the_settle_and_finishes_the_store_content() {
        let mut harness = opened();
        finish(&mut harness, 1, plain_ops());
        assert!(!market(&harness).store_content_finished);

        let rsp = finish(&mut harness, 2, plain_ops());

        assert_eq!(rsp.retcode, 0);
        assert!(market(&harness).store_content_finished);
        assert_eq!(harness.watcher_cur(CONTENT_FINISH_WATCHER), 1);
        let rsp = finish(&mut harness, 3, plain_ops());
        assert_eq!(rsp.retcode, Retcode::VINTAGE_STORE_CONTENT_FINISHED.0);
    }

    #[test]
    fn a_store_under_its_low_limit_fails_the_finish_and_is_listed() {
        let mut harness = opened();
        edit(&mut harness, |detail| {
            let market = detail.market.get_or_insert_default();
            market.stores.get_mut(&2).unwrap().aims = vec![300, 100, 100];
        });

        let rsp = finish(&mut harness, 1, plain_ops());

        assert_eq!(rsp.retcode, Retcode::VINTAGE_STORE_ATTR_TOO_SMALL.0);
        assert_eq!(rsp.low_attr_store_list, [2]);
        assert_eq!((market(&harness).round, coin(&harness, COIN_B)), (1, 4000));
    }

    #[test]
    fn a_finish_refuses_a_missing_store_a_locked_or_reused_strategy_and_a_stale_round() {
        let mut harness = opened();
        edit(&mut harness, |detail| {
            let market = detail.market.get_or_insert_default();
            market.unlocked_strategies = vec![STRATEGIES[0]];
            for store in market.stores.values_mut() {
                store.slot_count = 1;
            }
        });

        let one = STRATEGIES[0];
        let refusals = [
            (1, vec![op(1, &[0; 3], &[])]),
            (1, vec![op(1, &[0; 3], &[]), op(1, &[0; 3], &[])]),
            (
                1,
                vec![op(1, &[0; 3], &[STRATEGIES[1]]), op(2, &[0; 3], &[])],
            ),
            (1, vec![op(1, &[0; 3], &[one]), op(2, &[0; 3], &[one])]),
            (1, vec![op(1, &[0; 3], &[one, one]), op(2, &[0; 3], &[])]),
            (1, vec![op(1, &[5, 0, 0], &[]), op(2, &[0; 3], &[])]),
            (2, plain_ops()),
        ];

        let codes: Vec<i32> = refusals
            .into_iter()
            .map(|(round, ops)| finish(&mut harness, round, ops).retcode)
            .collect();

        assert_eq!(codes, [Retcode::FAIL.0; 7]);
        assert_eq!(market(&harness).round, 1);
        let rsp = finish(
            &mut harness,
            1,
            vec![op(1, &[0; 3], &[one]), op(2, &[0; 3], &[])],
        );
        assert_eq!(rsp.store_income_map[&1], 660);
    }

    #[test]
    fn a_help_op_sets_the_cooldown_and_sends_the_helper_a_dividend() {
        let mut harness = opened();
        let mut ops = plain_ops();
        ops[0].help_uid = HELPER.0;
        ops[0].help_skill_id = HELP_SKILL;

        let rsp = finish(&mut harness, 1, ops.clone());

        assert_eq!(rsp.retcode, 0);
        assert_eq!(market(&harness).next_help_round, 4);
        let sent = SendVintageDividend {
            from: UID,
            to: HELPER,
            schedule_id: 1,
            max_length: 1,
        };

        assert_eq!(harness.caught().vintage_dividends, [sent]);
        let rsp = finish(&mut harness, 2, ops);
        assert_eq!(rsp.retcode, Retcode::FAIL.0);
    }

    #[test]
    fn unlocking_a_slot_pays_the_next_slot_cost_of_coin_c() {
        let mut harness = opened();
        edit(&mut harness, |detail| {
            detail.coins.insert(COIN_C, 150);
        });

        let unlock = |harness: &mut Harness| {
            let req = VintageMarketStoreUnlockSlotReq {
                store_id: 1,
                ..VintageMarketStoreUnlockSlotReq::default()
            };
            let rsp: VintageMarketStoreUnlockSlotRsp = harness.request(req.into());

            (rsp.store_id, rsp.slot_count, rsp.retcode)
        };

        let first = unlock(&mut harness);
        let short = unlock(&mut harness);
        edit(&mut harness, |detail| {
            detail.coins.insert(COIN_C, 200);
        });

        let second = unlock(&mut harness);
        let none_left = unlock(&mut harness);

        let not_enough = Retcode::VINTAGE_VIRTUAL_COIN_NOT_ENOUGH.0;
        assert_eq!(first, (1, 1, 0));
        assert_eq!(short, (1, 0, not_enough));
        assert_eq!((second, none_left), ((1, 2, 0), (1, 0, Retcode::FAIL.0)));
        assert_eq!(coin(&harness, COIN_C), 0);
    }

    #[test]
    fn choosing_keeps_each_store_s_strategies_and_viewing_needs_unlocked_ones() {
        let mut harness = opened();
        edit(&mut harness, |detail| {
            let market = detail.market.get_or_insert_default();
            market.unlocked_strategies = STRATEGIES.to_vec();
            for store in market.stores.values_mut() {
                store.slot_count = 1;
            }
        });

        let choose = |harness: &mut Harness, ops| {
            let req = VintageMarketStoreChooseStrategyReq {
                store_op_list: ops,
                ..VintageMarketStoreChooseStrategyReq::default()
            };
            let rsp: VintageMarketStoreChooseStrategyRsp = harness.request(req.into());

            rsp.retcode
        };

        let view = |harness: &mut Harness, strategy_list: &[u32]| {
            let req = VintageMarketStoreViewStrategyReq {
                strategy_list: strategy_list.to_vec(),
                strategy_id: 9,
                ..VintageMarketStoreViewStrategyReq::default()
            };
            let rsp: VintageMarketStoreViewStrategyRsp = harness.request(req.into());

            (rsp.strategy_id, rsp.retcode)
        };

        let [one, two] = STRATEGIES;

        let chosen = choose(&mut harness, vec![op(1, &[], &[one]), op(2, &[], &[two])]);
        let reused = choose(&mut harness, vec![op(1, &[], &[one]), op(2, &[], &[one])]);
        let views = [
            view(&mut harness, &[one]),
            view(&mut harness, &[]),
            view(&mut harness, &[two, two]),
            view(&mut harness, &[503]),
        ];

        assert_eq!((chosen, reused), (0, Retcode::FAIL.0));

        let market = market(&harness);
        assert_eq!(
            (&market.stores[&1].strategies, &market.stores[&2].strategies),
            (&vec![one], &vec![two])
        );

        let fail = Retcode::FAIL.0;
        assert_eq!(views, [(9, 0), (9, fail), (9, fail), (9, fail)]);
        assert_eq!(market.viewed_strategies, [one]);
    }

    #[test]
    fn the_store_round_cond_holds_once_the_round_passes_its_param() {
        let item = |param: &str| ActivityCondItem {
            cond_type: TypeName::Known(NewActivityCondType::VintageStoreRound),
            params: vec![param.into()],
        };
        let detail = VintageDetailBin {
            market: Some(VintageMarketBin { round: 3, ..VintageMarketBin::default() }),
            ..VintageDetailBin::default()
        };

        let met = ["2", "3", "", "x"].map(|param| round_met(&detail, &item(param)));

        assert_eq!(met, [true, false, false, false]);
    }
}
