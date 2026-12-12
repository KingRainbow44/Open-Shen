//! `DoGachaReq`: check, pay, roll and grant as one transaction, then the record and the save.

pub(crate) mod card;
pub mod history;
pub mod roll;

use std::collections::BTreeMap;

use open_shen_ecs::checks::{self, Check, GachaPull, Verdict};
use open_shen_ecs::prelude::*;
use open_shen_player_core::avatar::{self, AddNotify, ObtainOutcome};
use open_shen_player_core::intent::RequestSave;
use open_shen_player_core::item::{
    self, ActionReason, Cost, CostToken, check_cost, check_grant, pay,
};
use open_shen_player_watcher::{Step, WatcherConfig, report_with};
use open_shen_proto::game::{
    ActionReasonType, DoGachaReq, DoGachaRsp, GachaItem, GachaTransferItem, ItemParam,
};
use open_shen_resources::{GachaTables, ResourcePack, TokenOutcome, WatcherTriggerType};
use open_shen_types::{AvatarId, ItemCount, ItemId, ItemLimitType, Retcode, Uid};
use tracing::error;

use crate::banner::{Banner, BannerSet, BannerWindows};
use crate::handlers::{
    SINGLE_PULL, TEN_PULL, check_restrict, cost_of, find_open, general_restrict, is_locked,
    own_record, record_for, store_own_record, store_record, times_limit,
};
use crate::state::{GachaRecord, GachaState};
use crate::types::{GachaItemType, GachaType, Rarity};
use crate::wish::card::{AvatarCard, avatar_card, client_item};
use crate::wish::history::AppendGachaRecords;
use crate::wish::roll::{PityState, Pulled, RollTables, UpResult, roll_one};

const GACHA: ActionReasonType = ActionReasonType::GACHA;

/// A refusal carries the moved-on random the client echoes next.
///
/// A locked one is a bare 141.
pub(crate) fn on_do_gacha(world: &mut World, ctx: &HandlerCtx, req: DoGachaReq) -> DoGachaRsp {
    if is_locked(world, ctx.player) {
        return DoGachaRsp {
            retcode: Retcode::OPEN_STATE_NOT_OPEN.0,
            ..DoGachaRsp::default()
        };
    }

    let mut rsp = do_gacha(world, ctx, &req).unwrap_or_else(|retcode| {
        let state = world.get::<GachaState>(ctx.player);
        DoGachaRsp {
            retcode: retcode.0,
            new_gacha_random: state.map_or(0, |state| state.random),
            daily_gacha_times: state.map_or(0, |state| state.daily.times),
            gacha_times: req.gacha_times,
            gacha_type: req.gacha_type,
            gacha_schedule_id: req.gacha_schedule_id,
            ..DoGachaRsp::default()
        }
    });
    rsp.is_under_general_restrict = general_restrict(world);

    rsp
}

/// Every check answers before anything is paid, and nothing after `pay` fails.
fn do_gacha(world: &mut World, ctx: &HandlerCtx, req: &DoGachaReq) -> Result<DoGachaRsp, Retcode> {
    let player = ctx.player;
    let times = checked_times(world, player, req)?;

    let set = world.resource::<BannerSet>().clone();
    let windows = world.resource::<BannerWindows>().clone();
    let (schedule_id, gacha_type) = (req.gacha_schedule_id, req.gacha_type);
    let banner = find_open(world, player, &set, &windows, schedule_id, gacha_type)?;
    let newbie = banner.gacha_type() == GachaType::Newbie;
    if newbie && times == SINGLE_PULL {
        return Err(Retcode::GACHA_INVALID_TIMES);
    }

    // Step 1: Price the pulls and run every check before anything is paid.
    let (mut record, rules) = record_for(world, player, &banner);
    let mut own = own_record(world, player, &banner);
    let counted = own.as_ref().unwrap_or(&record);
    let token = check_pulls(world, player, &banner, counted, times)?;
    let pull = GachaPull {
        uid: ctx.uid,
        schedule_id: banner.schedule_id,
        gacha_type: banner.gacha_type().code(),
        times,
    };
    if let Verdict::Deny(_) = checks::ask(world, &Check::GachaPull(pull)) {
        return Err(Retcode::GACHA_INAVAILABLE);
    }

    // Step 2: Roll every pull.
    let tables = banner.tables(&rules);
    let mut pity = record.pity.clone();
    let pulls = roll_pulls(world, &banner, &tables, &mut pity, times)?;

    let items = pay_and_grant(world, player, token, &pulls)?;

    // Step 3: Count the pulls into the records.
    record.pity = pity;
    count_into_records(&mut record, &mut own, newbie, times);

    // Step 4: Answer, then store, log and report the pulls.
    let mut rsp = build_response(&banner, &record, own.as_ref(), &pulls, items, times);
    let since = |rarity| {
        record
            .pity
            .since_rarity
            .get(&rarity)
            .copied()
            .unwrap_or_default()
    };
    let (four_star_pity, five_star_pity) = (since(Rarity::S4), since(Rarity::S5));
    store_record(world, player, &banner, record);
    if let Some(own) = own {
        store_own_record(world, player, &banner, own);
    }

    let counted = if newbie { 0 } else { times };
    (rsp.daily_gacha_times, rsp.new_gacha_random) = count_daily(world, player, counted);

    log_pulls(world, ctx, &banner, &pulls);
    emit_listened(world, || GachaPulled {
        uid: ctx.uid,
        schedule_id: banner.schedule_id,
        gacha_type: banner.gacha_type().code(),
        items: pulls.iter().map(|pulled| pulled.item).collect(),
        four_star_pity,
        five_star_pity,
    });
    report_with(
        world,
        player,
        WatcherTriggerType::GachaNum,
        &times,
        gacha_num,
    );
    request(world, RequestSave { uid: ctx.uid });

    Ok(rsp)
}

/// A finished wish, raised only while a server plugin listens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GachaPulled {
    pub uid: Uid,
    pub schedule_id: u32,
    pub gacha_type: u32,
    /// One entry per pull, in roll order.
    pub items: Vec<ItemId>,
    /// Pulls since the last 4-star, counted after this wish.
    pub four_star_pity: u32,
    pub five_star_pity: u32,
}

impl Event for GachaPulled {}

fn checked_times(world: &mut World, player: Entity, req: &DoGachaReq) -> Result<u32, Retcode> {
    if req.gacha_random != next_random(world, player) {
        return Err(Retcode::GACHA_RANDOM_NOT_MATCH);
    }
    match req.gacha_times {
        SINGLE_PULL | TEN_PULL => Ok(req.gacha_times),
        _ => Err(Retcode::GACHA_INVALID_TIMES),
    }
}

fn check_pulls(
    world: &mut World,
    player: Entity,
    banner: &Banner<'_>,
    counted: &GachaRecord,
    times: u32,
) -> Result<CostToken, Retcode> {
    let cost = cost_of(banner, counted, times);
    if cost.item.0 == 0 || cost.count == 0 {
        return Err(Retcode::FAIL);
    }

    let cost = Cost(vec![cost]);
    let token =
        check_cost(world, player, &cost, GACHA).map_err(|_| Retcode::GACHA_COST_ITEM_NOT_ENOUGH)?;
    let (_, left) = times_limit(banner, counted);
    if times > left {
        return Err(Retcode::GACHA_TIMES_LIMIT);
    }

    check_restrict(world, banner, counted, times)?;
    check_weapon_room(world, player, banner, times)?;

    Ok(token)
}

fn pay_and_grant(
    world: &mut World,
    player: Entity,
    token: CostToken,
    pulls: &[Pulled],
) -> Result<Vec<GachaItem>, Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let grants = plan_grants(world, player, &data, pulls);
    let room = room_needed(&data, &grants);
    check_grant(world, player, &room, ActionReason::new(GACHA))
        .map_err(|_| Retcode::ITEM_EXCEED_LIMIT)?;
    pay(world, token);

    Ok(pulls
        .iter()
        .zip(&grants)
        .map(|(pulled, grant)| apply_grant(world, player, &data, pulled, grant))
        .collect())
}

fn count_into_records(
    record: &mut GachaRecord,
    own: &mut Option<GachaRecord>,
    newbie: bool,
    times: u32,
) {
    count_pulls(record, times);
    match own {
        Some(own) => {
            own.pity.total += times;
            count_pulls(own, times);
            own.schedule_daily += times;
        }
        None if !newbie => record.schedule_daily += times,
        None => {}
    }
}

fn build_response(
    banner: &Banner<'_>,
    record: &GachaRecord,
    own: Option<&GachaRecord>,
    pulls: &[Pulled],
    items: Vec<GachaItem>,
    times: u32,
) -> DoGachaRsp {
    let counted = own.unwrap_or(record);
    let mut rsp = DoGachaRsp {
        gacha_item_list: items,
        gacha_times: times,
        gacha_type: banner.gacha_type().code(),
        gacha_schedule_id: banner.schedule_id,
        cur_schedule_daily_gacha_times: counted.schedule_daily,
        make_win_50_50: pulls.iter().any(|pulled| pulled.up == UpResult::Radiance),
        ..DoGachaRsp::default()
    };
    fill_record_fields(&mut rsp, banner, record, counted);

    rsp
}

fn log_pulls(world: &mut World, ctx: &HandlerCtx, banner: &Banner<'_>, pulls: &[Pulled]) {
    let data = world.resource::<GameData>().0.clone();
    let append = AppendGachaRecords {
        uid: ctx.uid,
        gacha_type: banner.gacha_type(),
        schedule_id: banner.schedule_id,
        at: world.resource::<WallClock>().now(),
        items: pulls
            .iter()
            .map(|pulled| client_item(&data, pulled.item))
            .collect(),
    };

    request(world, append);
}

fn roll_pulls(
    world: &mut World,
    banner: &Banner<'_>,
    tables: &RollTables<'_>,
    pity: &mut PityState,
    times: u32,
) -> Result<Vec<Pulled>, Retcode> {
    let mut pulls = Vec::with_capacity(times as usize);
    for _ in 0..times {
        let mut below = |bound| world.resource_mut::<WorldRng>().below(bound);
        match roll_one(tables, pity, &mut below) {
            Ok(pulled) => pulls.push(pulled),
            Err(roll) => {
                let (row, schedule) = (banner.row.id, banner.schedule_id);
                error!("gacha banner {row} (schedule {schedule}) cannot roll: {roll}");

                return Err(Retcode::GACHA_INAVAILABLE);
            }
        }
    }

    Ok(pulls)
}

/// Every request moves it on, and must echo the old one.
fn next_random(world: &mut World, player: Entity) -> u32 {
    let mut entity = world.entity_mut(player);
    let mut state = entity.entry::<GachaState>().or_default().into_mut();
    let old = state.random;
    state.random = old.wrapping_add(1);

    old
}

fn count_pulls(record: &mut GachaRecord, times: u32) {
    record.schedule_total += times;
    record.total_ten += u32::from(times == TEN_PULL);
}

/// The costs and times left from `counted`, the path from `record`, as they stand after the pulls.
fn fill_record_fields(
    rsp: &mut DoGachaRsp,
    banner: &Banner,
    record: &GachaRecord,
    counted: &GachaRecord,
) {
    let single = cost_of(banner, counted, SINGLE_PULL);
    let ten = cost_of(banner, counted, TEN_PULL);
    let (limit, left) = times_limit(banner, counted);
    rsp.cost_item_id = single.item.0;
    rsp.cost_item_num = single.count;
    rsp.ten_cost_item_id = ten.item.0;
    rsp.ten_cost_item_num = ten.count;
    rsp.gacha_times_limit = limit;
    rsp.left_gacha_times = left;

    let Some(config) = banner.wish else {
        return;
    };

    let wish = record.pity.wish;
    rsp.wish_item_id = wish.map_or(0, |wish| wish.item.0);
    rsp.wish_progress = wish.map_or(0, |wish| wish.progress);
    rsp.wish_max_progress = config.wish_max_progress;
}

/// Every pull counts, whatever its params.
fn gacha_num(_: &WatcherConfig, &times: &u32) -> Option<Step> {
    Some(Step::Add(times))
}

/// Room for `times` weapons.
///
/// A pool without one needs none.
fn check_weapon_room(
    world: &mut World,
    player: Entity,
    banner: &Banner,
    times: u32,
) -> Result<(), Retcode> {
    let Some(weapon) = banner.pool.iter().find(|row| row.item_type.is_weapon()) else {
        return Ok(());
    };
    let line = ItemCount { item: weapon.item_id, count: times };

    check_grant(world, player, &[line], ActionReason::new(GACHA))
        .map_err(|_| Retcode::ITEM_EXCEED_LIMIT)
}

/// The beginner's wish is left out of today's count.
///
/// Returns the count and the random.
fn count_daily(world: &mut World, player: Entity, times: u32) -> (u32, u32) {
    let mut entity = world.entity_mut(player);
    let mut state = entity.entry::<GachaState>().or_default().into_mut();
    state.daily.times += times;

    (state.daily.times, state.random)
}

/// What one pull hands out, worked out before anything is paid.
struct PullGrant {
    /// Not owned yet: obtained, never granted as an item.
    new_avatar: Option<AvatarId>,
    /// The pulled weapon or material.
    item: Option<ItemCount>,
    transfer: Vec<ItemCount>,
    tokens: Vec<ItemCount>,
    outcome: TokenOutcome,
}

impl PullGrant {
    fn new(outcome: TokenOutcome) -> Self {
        Self {
            new_avatar: None,
            item: None,
            transfer: Vec::new(),
            tokens: Vec::new(),
            outcome,
        }
    }

    fn lines(&self) -> impl Iterator<Item = ItemCount> + '_ {
        let tokens = self.tokens.iter().copied();
        let transfer = self.transfer.iter().copied();

        self.item.into_iter().chain(transfer).chain(tokens)
    }
}

/// In pull order, so a later copy sees the avatar and constellation items an earlier one gave.
fn plan_grants(
    world: &World,
    player: Entity,
    data: &ResourcePack,
    pulls: &[Pulled],
) -> Vec<PullGrant> {
    let tables = world.resource::<BannerSet>().tables();
    let mut constellations = BTreeMap::new();
    let mut grants = Vec::with_capacity(pulls.len());
    for pulled in pulls {
        let mut grant = if pulled.item_type.is_avatar() {
            plan_avatar(world, player, data, pulled.item, &mut constellations)
        } else {
            let line = ItemCount { item: pulled.item, count: 1 };
            PullGrant {
                item: Some(line),
                ..PullGrant::new(TokenOutcome::New)
            }
        };
        grant.tokens = token_items(tables, pulled.item_type, grant.outcome);
        grants.push(grant);
    }

    grants
}

/// A new avatar is obtained, a known one converts.
///
/// `constellations` counts this batch's copies.
fn plan_avatar(
    world: &World,
    player: Entity,
    data: &ResourcePack,
    item: ItemId,
    constellations: &mut BTreeMap<AvatarId, u32>,
) -> PullGrant {
    let Some(AvatarCard { avatar: avatar_id, .. }) = avatar_card(data, item) else {
        error!("gacha avatar item {item} paid for but gains no avatar");
        return PullGrant::new(TokenOutcome::New);
    };

    let first_copy = !constellations.contains_key(&avatar_id);
    let count = constellations
        .entry(avatar_id)
        .or_insert_with(|| avatar::constellation_count(world, player, avatar_id));
    if first_copy && avatar::by_id(world, player, avatar_id).is_none() {
        return PullGrant {
            new_avatar: Some(avatar_id),
            ..PullGrant::new(TokenOutcome::New)
        };
    }

    let transfer = avatar::duplicate_items(data, avatar_id, *count);
    let constellation = avatar::constellation_item(data.avatar(), avatar_id);
    let below_six = transfer.iter().any(|line| Some(line.item) == constellation);
    *count += u32::from(below_six);
    let outcome = if below_six {
        TokenOutcome::Duplicate
    } else {
        TokenOutcome::Maxed
    };

    PullGrant { transfer, ..PullGrant::new(outcome) }
}

/// Every grant line, plus each new avatar's initial weapon, which `avatar::obtain` grants.
fn room_needed(data: &ResourcePack, grants: &[PullGrant]) -> Vec<ItemCount> {
    let mut lines: Vec<ItemCount> = grants.iter().flat_map(PullGrant::lines).collect();
    for avatar_id in grants.iter().filter_map(|grant| grant.new_avatar) {
        if let Some(row) = data.avatar().avatars.get(avatar_id) {
            lines.push(ItemCount { item: row.initial_weapon, count: 1 });
        }
    }

    lines
}

/// Room was checked before paying, so a lost line here is a bug worth an `error!`.
fn apply_grant(
    world: &mut World,
    player: Entity,
    data: &ResourcePack,
    pulled: &Pulled,
    grant: &PullGrant,
) -> GachaItem {
    if let Some(avatar_id) = grant.new_avatar {
        obtain_avatar(world, player, avatar_id);
    }

    let tokens = item::limit_drop(
        world,
        player,
        &grant.tokens,
        ItemLimitType::GACHA_TOKEN_DROP,
    );
    let lines: Vec<ItemCount> = grant
        .item
        .into_iter()
        .chain(grant.transfer.iter().copied())
        .chain(tokens.iter().copied())
        .collect();
    let granted = grant_lines(world, player, &lines);
    let is_new = |item: ItemId| {
        let mut obtained = granted.obtained.iter();
        obtained.any(|obtained| obtained.item_id == item && obtained.new)
    };

    let transfer_items = grant.transfer.iter().map(|&line| GachaTransferItem {
        item: Some(param(line)),
        is_transfer_item_new: is_new(line.item),
        ..GachaTransferItem::default()
    });

    let gacha_item = ItemCount { item: client_item(data, pulled.item), count: 1 };

    GachaItem {
        gacha_item: Some(param(gacha_item)),
        transfer_items: transfer_items.collect(),
        token_item_list: tokens.into_iter().map(param).collect(),
        is_gacha_item_new: grant.outcome == TokenOutcome::New
            && (pulled.item_type.is_avatar() || is_new(pulled.item)),
        is_flash_card: pulled.flash,
        ..GachaItem::default()
    }
}

/// Gives a pulled avatar, logging when it was not created.
fn obtain_avatar(world: &mut World, player: Entity, avatar_id: AvatarId) {
    let obtained = avatar::obtain(world, player, avatar_id, GACHA, AddNotify::Send);
    if !matches!(obtained, ObtainOutcome::Created { .. }) {
        error!(
            "gacha avatar {} paid for but not obtained: {obtained:?}",
            avatar_id.0
        );
    }
}

/// Grants the pulled items, logging what was lost or unknown.
fn grant_lines(world: &mut World, player: Entity, lines: &[ItemCount]) -> item::GrantReport {
    let granted = if lines.is_empty() {
        item::GrantReport::default()
    } else {
        item::grant(world, player, lines, ActionReason::new(GACHA))
    };

    if !granted.lost.is_empty() || !granted.unknown.is_empty() {
        let (lost, unknown) = (&granted.lost, &granted.unknown);
        error!("gacha grant paid for but lost {lost:?}, unknown {unknown:?}");
    }

    granted
}

/// The first token drop row of this item type whose outcome matches or is unset.
fn token_items(
    tables: &GachaTables,
    item_type: GachaItemType,
    outcome: TokenOutcome,
) -> Vec<ItemCount> {
    tables
        .token_drops
        .iter()
        .find(|row| row.item_type == item_type && row.outcome.is_none_or(|want| want == outcome))
        .map(|row| row.items.clone())
        .unwrap_or_default()
}

fn param(line: ItemCount) -> ItemParam {
    ItemParam {
        item_id: line.item.0,
        count: line.count,
        ..ItemParam::default()
    }
}

#[cfg(test)]
mod tests {
    use open_shen_player_watcher::{WatcherId, WatcherKind};
    use open_shen_proto::game::AvatarAddNotify;
    use open_shen_resources::TypeName;

    use super::*;
    use crate::GachaRules;
    use crate::banner::apply_banner_windows;
    use crate::testing::*;
    use crate::types::PityKey;

    fn wish(harness: &mut Harness, times: u32) -> DoGachaRsp {
        pull(harness, SCHEDULE, 301, times)
    }

    fn pull(harness: &mut Harness, schedule: u32, gacha_type: u32, times: u32) -> DoGachaRsp {
        let req = DoGachaReq {
            gacha_times: times,
            gacha_type,
            gacha_random: harness.random(),
            gacha_schedule_id: schedule,
            ..DoGachaReq::default()
        };
        send(harness, req)
    }

    fn send(harness: &mut Harness, req: DoGachaReq) -> DoGachaRsp {
        let ctx = harness.ctx();
        let rsp = on_do_gacha(&mut harness.world, &ctx, req);
        harness.settle();

        rsp
    }

    fn transfer(item: &GachaItem) -> Vec<(u32, u32)> {
        let lines = item
            .transfer_items
            .iter()
            .filter_map(|line| line.item.as_ref());
        lines.map(|line| (line.item_id, line.count)).collect()
    }

    fn tokens(item: &GachaItem) -> Vec<(u32, u32)> {
        let lines = item.token_item_list.iter();
        lines.map(|line| (line.item_id, line.count)).collect()
    }

    #[test]
    fn a_wish_with_a_stale_random_charges_nothing() {
        let mut harness = Harness::new(CHARACTER);
        harness.give(FATE, 10);
        let ctx = harness.ctx();
        let req = DoGachaReq {
            gacha_times: 1,
            gacha_type: 301,
            gacha_random: harness.random().wrapping_add(1),
            gacha_schedule_id: SCHEDULE,
            ..DoGachaReq::default()
        };

        let rsp = on_do_gacha(&mut harness.world, &ctx, req);

        assert_eq!(rsp.retcode, Retcode::GACHA_RANDOM_NOT_MATCH.0);
        assert_eq!(harness.count(FATE), 10);
        assert!(harness.appends().is_empty());
        assert_eq!(rsp.new_gacha_random, harness.random());
    }

    #[test]
    fn a_wish_while_the_wish_state_is_locked_pays_nothing_and_answers_a_bare_141() {
        let mut harness = Harness::new(CHARACTER);
        harness.give(FATE, 10);
        harness.lock_wishes();
        let before = harness.random();

        let rsp = wish(&mut harness, 10);

        let bare = DoGachaRsp {
            retcode: Retcode::OPEN_STATE_NOT_OPEN.0,
            ..DoGachaRsp::default()
        };

        assert_eq!(rsp, bare);
        assert_eq!(harness.count(FATE), 10);
        assert_eq!(harness.random(), before);
        assert!(harness.appends().is_empty());
    }

    #[test]
    fn a_refused_wish_answers_the_stored_random_and_the_next_wish_may_echo_it() {
        let mut harness = Harness::new(CHARACTER);
        harness.give(FATE, 1);

        let refused = wish(&mut harness, 10);
        let req = DoGachaReq {
            gacha_times: 1,
            gacha_type: 301,
            gacha_random: refused.new_gacha_random,
            gacha_schedule_id: SCHEDULE,
            ..DoGachaReq::default()
        };

        let next = send(&mut harness, req);

        assert_eq!(refused.retcode, Retcode::GACHA_COST_ITEM_NOT_ENOUGH.0);
        assert_ne!(refused.new_gacha_random, 0);
        assert_eq!(next.retcode, 0);
    }

    #[test]
    fn a_single_pull_on_the_beginner_banner_is_refused() {
        let mut harness = Harness::new(NEWBIE);
        harness.give(FATE, 1);

        let rsp = pull(&mut harness, SCHEDULE, 100, 1);

        assert_eq!(rsp.retcode, Retcode::GACHA_INVALID_TIMES.0);
        assert_eq!(harness.count(FATE), 1);
    }

    #[test]
    fn a_beginner_ten_pull_hands_out_its_specified_avatar_and_leaves_the_daily_count() {
        let mut harness = Harness::new(NEWBIE);
        harness.give(FATE, 8);

        let rsp = pull(&mut harness, SCHEDULE, 100, 10);

        assert_eq!(rsp.retcode, 0);
        assert_eq!(harness.count(FATE), 0);
        let owned = avatar::by_id(&harness.world, harness.player, AvatarId(FOUR_UP.0));
        assert!(owned.is_some());
        let record = &harness.state().records[&PityKey(GachaType::Newbie)];
        assert!(record.pity.triggered.contains(&BEGINNER_RULE));
        assert_eq!(
            (rsp.daily_gacha_times, rsp.cur_schedule_daily_gacha_times),
            (0, 0)
        );
    }

    #[test]
    fn alternating_character_event_and_wish_2_pulls_keep_the_shared_schedule() {
        let mut harness = Harness::new(CHARACTER);
        let entries = [entry(SCHEDULE, CHARACTER), entry(11, SPECIAL)];
        apply_banner_windows(&mut harness.world, 2, entries);
        harness.give(FATE, 3);

        for (schedule, gacha_type) in [(SCHEDULE, 301), (11, 400), (SCHEDULE, 301)] {
            assert_eq!(pull(&mut harness, schedule, gacha_type, 1).retcode, 0);
        }

        let record = &harness.state().records[&PityKey(GachaType::ActivityAvatar)];
        assert_eq!(record.schedule_id, SCHEDULE);
        let rules: Vec<(u32, u32)> = record.pity.guarantees.clone().into_iter().collect();
        assert_eq!(rules, [(FIVE_STAR_RULE, 3)]);
        assert_eq!(record.schedule_total, 3);
    }

    #[test]
    fn a_chronicled_pull_counts_on_its_own_pity_record() {
        let mut harness = Harness::new(CHRONICLED);
        harness.give(FATE, 1);

        let rsp = pull(&mut harness, SCHEDULE, 500, 1);

        assert_eq!(rsp.retcode, 0);
        assert_eq!(rsp.gacha_type, 500);
        let records = &harness.state().records;
        let keys: Vec<PityKey> = records.keys().copied().collect();
        assert_eq!(keys, [PityKey(GachaType::ActivityCity)]);
        assert_eq!(records[&keys[0]].pity.total, 1);
        assert_eq!(harness.appends()[0].gacha_type, GachaType::ActivityCity);
    }

    #[test]
    fn a_wish_2_pull_counts_on_its_own_record_and_on_the_shared_pity() {
        let mut harness = Harness::new(CHARACTER);
        let entries = [entry(SCHEDULE, CHARACTER), entry(11, SPECIAL)];
        apply_banner_windows(&mut harness.world, 2, entries);
        harness.give(FATE, 11);

        pull(&mut harness, 11, 400, 10);
        let rsp = pull(&mut harness, 11, 400, 1);

        assert_eq!(rsp.cur_schedule_daily_gacha_times, 11);
        let records = &harness.state().records;
        let own = &records[&PityKey(GachaType::SpecialActivityAvatar)];
        let shared = &records[&PityKey(GachaType::ActivityAvatar)];
        let counts = |record: &GachaRecord| {
            let totals = (record.pity.total, record.schedule_total, record.total_ten);
            (totals, record.schedule_daily, record.schedule_id)
        };

        assert_eq!(counts(own), ((11, 11, 1), 11, 11));
        assert_eq!(counts(shared), ((11, 11, 1), 0, SCHEDULE));
    }

    #[test]
    fn the_general_restriction_refuses_a_wish_past_its_types_daily_limit() {
        let mut harness = Harness::new(CHARACTER);
        harness
            .world
            .insert_resource(GachaRules { general_restrict: true });
        harness.give(FATE, 20);

        assert_eq!(wish(&mut harness, 10).retcode, 0);
        let refused = wish(&mut harness, 10);
        assert_eq!(wish(&mut harness, 1).retcode, 0);
        assert_eq!(wish(&mut harness, 1).retcode, 0);
        let past = wish(&mut harness, 1);

        let limit = Retcode::GACHA_GENERAL_TIMES_LIMIT.0;
        assert_eq!((refused.retcode, past.retcode), (limit, limit));
        assert!(refused.is_under_general_restrict && past.is_under_general_restrict);
        assert_eq!(harness.count(FATE), 20 - RESTRICT_LIMIT);
    }

    #[test]
    fn with_the_restriction_off_a_wish_passes_its_types_limit() {
        let mut harness = Harness::new(CHARACTER);
        harness.give(FATE, 20);

        wish(&mut harness, 10);
        let rsp = wish(&mut harness, 10);

        assert_eq!((rsp.retcode, rsp.is_under_general_restrict), (0, false));
    }

    #[test]
    fn a_wish_2_pull_is_recorded_under_its_own_type() {
        let mut harness = Harness::new(SPECIAL);
        harness.give(FATE, 1);

        pull(&mut harness, SCHEDULE, 400, 1);

        let appends = harness.appends();
        assert_eq!(appends[0].gacha_type, GachaType::SpecialActivityAvatar);
        assert_eq!(appends[0].schedule_id, SCHEDULE);
    }

    #[test]
    fn a_wish_without_enough_fates_charges_nothing() {
        let mut harness = Harness::new(CHARACTER);
        harness.give(FATE, 9);

        let rsp = wish(&mut harness, 10);

        assert_eq!(rsp.retcode, Retcode::GACHA_COST_ITEM_NOT_ENOUGH.0);
        assert_eq!(harness.count(FATE), 9);
        assert!(harness.state().records.is_empty());
    }

    fn close_wishes(_: &mut World, check: &Check) -> Verdict {
        match check {
            Check::GachaPull(pull) if pull.times == 10 => Verdict::Deny("closed".to_owned()),
            _ => Verdict::Allow,
        }
    }

    #[test]
    fn a_denied_gacha_pull_check_refuses_the_wish_before_it_is_paid() {
        let mut harness = Harness::new(CHARACTER);
        harness.give(FATE, 10);
        harness
            .world
            .insert_resource(checks::Checks { ask: close_wishes });

        let rsp = wish(&mut harness, 10);

        assert_eq!(rsp.retcode, Retcode::GACHA_INAVAILABLE.0);
        assert_eq!(harness.count(FATE), 10);
        assert!(harness.state().records.is_empty());
        assert!(harness.appends().is_empty());
    }

    #[test]
    fn a_wish_raises_gacha_pulled_only_while_a_plugin_listens() {
        let mut harness = Harness::new(CHARACTER);
        harness.give(FATE, 2);

        wish(&mut harness, 1);
        assert!(harness.pulled().is_empty());
        let listened = [std::any::TypeId::of::<GachaPulled>()];
        harness
            .world
            .insert_resource(PluginListeners::new([], listened));
        let rsp = wish(&mut harness, 1);

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        let [pulled] = harness.pulled().try_into().unwrap();
        assert_eq!(
            (
                pulled.uid,
                pulled.schedule_id,
                pulled.gacha_type,
                pulled.items.len()
            ),
            (UID, SCHEDULE, 301, 1)
        );
        let record = &harness.state().records[&PityKey(GachaType::ActivityAvatar)];
        let pity = &record.pity.since_rarity;
        let since = |rarity| pity.get(&rarity).copied().unwrap_or_default();
        assert_eq!(
            (pulled.four_star_pity, pulled.five_star_pity),
            (since(Rarity::S4), since(Rarity::S5))
        );
    }

    #[test]
    fn a_wish_on_a_schedule_that_is_not_open_is_refused() {
        let mut harness = Harness::new(CHARACTER);
        harness.give(FATE, 1);
        let ctx = harness.ctx();
        let req = DoGachaReq {
            gacha_times: 1,
            gacha_type: 301,
            gacha_random: harness.random(),
            gacha_schedule_id: SCHEDULE + 1,
            ..DoGachaReq::default()
        };

        let rsp = on_do_gacha(&mut harness.world, &ctx, req);

        assert_eq!(rsp.retcode, Retcode::GACHA_SCHEDULE_NOT_MATCH.0);
        assert_eq!(harness.count(FATE), 1);
    }

    #[test]
    fn a_ten_pull_charges_ten_fates_and_hands_out_a_new_random() {
        let mut harness = Harness::new(CHARACTER);
        harness.give(FATE, 10);
        let before = harness.random();

        let rsp = wish(&mut harness, 10);

        assert_eq!(rsp.retcode, 0);
        assert_eq!(rsp.gacha_item_list.len(), 10);
        assert_eq!(harness.count(FATE), 0);
        assert_eq!(rsp.new_gacha_random, harness.random());
        assert_eq!(harness.random(), before.wrapping_add(1));
        assert_eq!(rsp.daily_gacha_times, 10);
        assert_eq!(rsp.cur_schedule_daily_gacha_times, 10);
        let record = harness.state().records.values().next().unwrap();
        assert_eq!(
            (record.pity.total, record.total_ten, record.schedule_id),
            (10, 1, SCHEDULE)
        );
    }

    #[test]
    fn copies_of_one_avatar_in_a_ten_pull_stop_at_six_constellation_items() {
        let mut harness = Harness::new(SURE_PROMO);
        harness.give(FATE, 10);

        let rsp = wish(&mut harness, 10);

        let first = &rsp.gacha_item_list[0];
        assert!(first.is_gacha_item_new && first.transfer_items.is_empty());
        let transfers: Vec<Vec<(u32, u32)>> =
            rsp.gacha_item_list[1..].iter().map(transfer).collect();
        let six = vec![(constellation(PROMO).0, 1)];
        let stella = vec![(STELLA.0, 1)];
        assert_eq!(
            transfers[..6],
            [
                six.clone(),
                six.clone(),
                six.clone(),
                six.clone(),
                six.clone(),
                six
            ]
        );
        assert_eq!(transfers[6..], [stella.clone(), stella.clone(), stella]);
        assert_eq!(harness.count(constellation(PROMO)), 6);
        assert_eq!(harness.count(STELLA), 3);
        assert_eq!(harness.count(STARGLITTER), 7 * 10 + 3 * 25);
    }

    #[test]
    fn constellation_items_in_the_bag_count_toward_six() {
        let mut harness = Harness::new(SURE_PROMO);
        harness.own(PROMO, 5);
        harness.give(constellation(PROMO), 1);
        harness.give(FATE, 1);

        let rsp = wish(&mut harness, 1);

        assert_eq!(transfer(&rsp.gacha_item_list[0]), [(STELLA.0, 1)]);
        assert_eq!(harness.count(constellation(PROMO)), 1);
    }

    #[test]
    fn a_wish_whose_token_items_do_not_fit_charges_nothing() {
        let mut harness = Harness::new(SURE_PROMO);
        harness.give(STARGLITTER, 9999);
        harness.give(FATE, 1);

        let rsp = wish(&mut harness, 1);

        assert_eq!(rsp.retcode, Retcode::ITEM_EXCEED_LIMIT.0);
        assert_eq!(harness.count(FATE), 1);
        assert!(avatar::by_id(&harness.world, harness.player, AvatarId(PROMO.0)).is_none());
    }

    #[test]
    fn a_new_avatar_reaches_the_client_before_the_response() {
        let mut harness = Harness::new(SURE_PROMO);
        harness.give(FATE, 1);

        wish(&mut harness, 1);

        assert_eq!(harness.sent_of::<AvatarAddNotify>().len(), 1);
    }

    #[test]
    fn a_five_star_duplicate_at_six_constellations_gives_a_masterless_stella_fortuna() {
        let mut harness = Harness::new(SURE_PROMO);
        harness.own(PROMO, 6);
        harness.give(FATE, 1);

        let rsp = wish(&mut harness, 1);

        let pulled = &rsp.gacha_item_list[0];
        assert_eq!(transfer(pulled), [(STELLA.0, 1)]);
        assert_eq!(tokens(pulled), [(STARGLITTER.0, 25)]);
        assert_eq!(harness.count(STELLA), 1);
        assert_eq!(harness.count(constellation(PROMO)), 0);
    }

    #[test]
    fn a_token_line_past_twice_its_gacha_token_drop_cap_is_not_given_nor_listed() {
        let mut harness = Harness::over(capped_token_pack(), &[entry(SCHEDULE, SURE_PROMO)]);
        harness.own(PROMO, 6);
        harness.give(FATE, 1);

        let rsp = wish(&mut harness, 1);

        let pulled = &rsp.gacha_item_list[0];
        assert_eq!(transfer(pulled), [(STELLA.0, 1)]);
        assert!(tokens(pulled).is_empty());
        assert_eq!(harness.count(STARGLITTER), 0);
        assert_eq!(harness.count(STELLA), 1);
    }

    #[test]
    fn a_four_star_duplicate_at_six_constellations_gives_only_token_items() {
        let mut harness = Harness::new(SURE_FOUR);
        harness.own(FOUR, 6);
        harness.give(FATE, 1);

        let rsp = wish(&mut harness, 1);

        let pulled = &rsp.gacha_item_list[0];
        assert!(pulled.transfer_items.is_empty());
        assert_eq!(tokens(pulled), [(STARGLITTER.0, 5)]);
        assert_eq!(harness.count(STARGLITTER), 5);
    }

    #[test]
    fn a_duplicate_on_a_card_change_pack_lists_its_row_s_items_as_transfer_items() {
        let mut harness = Harness::over(card_change_pack(), &[entry(SCHEDULE, SURE_PROMO)]);
        harness.own(PROMO, 2);
        harness.give(FATE, 1);

        let rsp = wish(&mut harness, 1);

        let pulled = &rsp.gacha_item_list[0];
        let below_six = [(constellation(PROMO).0, 1), (STARGLITTER.0, 10)];
        assert_eq!(transfer(pulled), below_six);
        assert!(tokens(pulled).is_empty());
        assert_eq!(harness.count(constellation(PROMO)), 1);
        assert_eq!(harness.count(STARGLITTER), 10);
    }

    #[test]
    fn a_maxed_five_star_on_a_card_change_pack_lists_the_stella_fortuna_then_its_starglitter() {
        let mut harness = Harness::over(card_change_pack(), &[entry(SCHEDULE, SURE_PROMO)]);
        harness.own(PROMO, 6);
        harness.give(FATE, 1);

        let rsp = wish(&mut harness, 1);

        let pulled = &rsp.gacha_item_list[0];
        assert_eq!(transfer(pulled), [(STELLA.0, 1), (STARGLITTER.0, 25)]);
        assert!(tokens(pulled).is_empty());
        assert_eq!(harness.count(STARGLITTER), 25);
    }

    #[test]
    fn a_maxed_four_star_on_a_card_change_pack_lists_only_its_starglitter() {
        let mut harness = Harness::over(card_change_pack(), &[entry(SCHEDULE, SURE_FOUR)]);
        harness.own(FOUR, 6);
        harness.give(FATE, 1);

        let rsp = wish(&mut harness, 1);

        let pulled = &rsp.gacha_item_list[0];
        assert_eq!(transfer(pulled), [(STARGLITTER.0, 5)]);
        assert!(tokens(pulled).is_empty());
    }

    #[test]
    fn a_radiance_pull_sets_make_win_50_50() {
        let mut harness = Harness::new(SURE_RADIANCE);
        harness.give(FATE, 1);

        let rsp = wish(&mut harness, 1);

        assert!(rsp.make_win_50_50);
        assert_eq!(
            rsp.gacha_item_list[0].gacha_item.as_ref().unwrap().item_id,
            card(PROMO).0
        );
    }

    #[test]
    fn a_wish_pushes_one_append_intent_with_items_in_pull_order() {
        let mut harness = Harness::new(CHARACTER);
        harness.give(FATE, 10);

        let rsp = wish(&mut harness, 10);

        let appends = harness.appends();
        assert_eq!(appends.len(), 1);
        let pulled: Vec<u32> = rsp
            .gacha_item_list
            .iter()
            .map(|item| item.gacha_item.as_ref().unwrap().item_id)
            .collect();
        let appended: Vec<u32> = appends[0].items.iter().map(|item| item.0).collect();
        assert_eq!(appended, pulled);
        assert_eq!((appends[0].schedule_id, appends[0].at), (SCHEDULE, NOW));
    }

    #[test]
    fn a_wish_moves_every_gacha_num_watcher_by_its_pulls_whatever_its_param() {
        let mut harness = Harness::new(CHARACTER);
        harness.give(FATE, 10);
        let config = WatcherConfig {
            trigger: TypeName::Known(WatcherTriggerType::GachaNum),
            params: ["200", "", "", "", ""].map(Box::from),
            progress: 50,
        };

        let id = WatcherId::new(WatcherKind::Activity, 40111);
        open_shen_player_watcher::add(&mut harness.world, harness.player, id, &config);

        wish(&mut harness, 10);

        let progress = open_shen_player_watcher::progress(&harness.world, harness.player, id);
        assert_eq!(progress.unwrap().cur, 10);
    }
}
