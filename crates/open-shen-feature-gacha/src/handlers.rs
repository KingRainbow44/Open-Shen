//! `GetGachaInfoReq` and `GachaWishReq`, and which banners a player may wish on.

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::{self, open_state::OpenStateId};
use open_shen_player_core::intent::RequestSave;
use open_shen_player_quest::api::is_quest_finished;
use open_shen_proto::game::{
    BeyondDoGachaReq, BeyondDoGachaRsp, GachaInfo, GachaOpenWishNotify, GachaSimpleInfoNotify,
    GachaUpInfo, GachaWishReq, GachaWishRsp, GetGachaInfoReq, GetGachaInfoRsp,
};
use open_shen_resources::ResourcePack;
use open_shen_types::{ItemCount, ItemId, Retcode, UnixMillis};
use tracing::debug;

use crate::GachaRules;
use crate::banner::{Banner, BannerCond, BannerSet, BannerWindows};
use crate::state::{GachaRecord, GachaState};
use crate::types::{GachaType, PityKey, Rarity};
use crate::wish::card::client_item;
use crate::wish::roll::{GuaranteeRule, Wish};

/// The only two `gacha_times` the client sends.
pub(crate) const SINGLE_PULL: u32 = 1;
pub(crate) const TEN_PULL: u32 = 10;

/// The 7.2 pack opens it with quest 2010001.
pub(crate) const OPEN_STATE_GACHA: OpenStateId = OpenStateId(31);

/// Asked before anything else in every gacha request.
pub(crate) fn is_locked(world: &World, player: Entity) -> bool {
    !basic::is_open(world, player, OPEN_STATE_GACHA)
}

/// Banners open at `now` whose conditions hold for `player`, by sort id.
pub(crate) fn open_for<'a>(
    world: &World,
    player: Entity,
    set: &'a BannerSet,
    windows: &'a BannerWindows,
    now: UnixMillis,
) -> Vec<Banner<'a>> {
    let level = world.get::<PlayerLevel>(player).map_or(0, |level| level.0);
    let holds = |cond: &BannerCond| match *cond {
        BannerCond::PlayerLevelAtLeast(at_least) => level >= at_least,
        BannerCond::QuestFinished(quest) => is_quest_finished(world, player, quest),
    };

    let client = world.get::<ProtocolVersion>(player);

    set.open_at(windows, now, client, &holds)
}

/// The open banner a request names.
///
/// `GACHA_INAVAILABLE` when nothing is open at all.
pub(crate) fn find_open<'a>(
    world: &World,
    player: Entity,
    set: &'a BannerSet,
    windows: &'a BannerWindows,
    schedule_id: u32,
    gacha_type: u32,
) -> Result<Banner<'a>, Retcode> {
    let now = world.resource::<WallClock>().now();
    let open = open_for(world, player, set, windows, now);
    if open.is_empty() {
        return Err(Retcode::GACHA_INAVAILABLE);
    }

    open.into_iter()
        .find(|banner| {
            banner.schedule_id == schedule_id && banner.gacha_type().code() == gacha_type
        })
        .ok_or(Retcode::GACHA_SCHEDULE_NOT_MATCH)
}

/// The record `banner` pulls on, refreshed against its schedule, and the rules its pulls walk.
pub(crate) fn record_for(
    world: &World,
    player: Entity,
    banner: &Banner,
) -> (GachaRecord, Vec<GuaranteeRule>) {
    let key = PityKey::of(banner.gacha_type());
    let state = world.get::<GachaState>(player);
    let mut record = state
        .and_then(|state| state.records.get(&key))
        .cloned()
        .unwrap_or_default();

    let set = world.resource::<BannerSet>();
    let windows = world.resource::<BannerWindows>();
    let now = world.resource::<WallClock>().now();
    let client = world.get::<ProtocolVersion>(player);
    let open = set.open_at(windows, now, client, &|_| true);
    let owner = match banner.gacha_type() {
        GachaType::SpecialActivityAvatar => open
            .iter()
            .find(|open| open.gacha_type() == GachaType::ActivityAvatar),
        _ => Some(banner),
    };

    // No 301 open: rolls on the record as it stands.
    if let Some(owner) = owner {
        record.switch_schedule(owner.schedule_id, &owner.rules, owner.wish);
    }

    let rules = set.rules_of(record.pity.guarantees.keys().copied());

    (record, rules)
}

pub(crate) fn store_record(
    world: &mut World,
    player: Entity,
    banner: &Banner,
    record: GachaRecord,
) {
    store(world, player, PityKey::of(banner.gacha_type()), record);
}

/// The record of a wish-2 banner, which counts its own pulls, `None` for any other banner.
pub(crate) fn own_record(world: &World, player: Entity, banner: &Banner) -> Option<GachaRecord> {
    if banner.gacha_type() != GachaType::SpecialActivityAvatar {
        return None;
    }

    let key = PityKey(banner.gacha_type());
    let state = world.get::<GachaState>(player);
    let mut record = state
        .and_then(|state| state.records.get(&key))
        .cloned()
        .unwrap_or_default();
    record.switch_schedule(banner.schedule_id, &banner.rules, banner.wish);

    Some(record)
}

pub(crate) fn store_own_record(
    world: &mut World,
    player: Entity,
    banner: &Banner,
    record: GachaRecord,
) {
    store(world, player, PityKey(banner.gacha_type()), record);
}

fn store(world: &mut World, player: Entity, key: PityKey, record: GachaRecord) {
    let mut entity = world.entity_mut(player);
    let mut state = entity.entry::<GachaState>().or_default().into_mut();
    state.records.insert(key, record);
}

/// A type with no `GachaRestrictConfigData` row is not limited.
pub(crate) fn check_restrict(
    world: &World,
    banner: &Banner,
    counted: &GachaRecord,
    times: u32,
) -> Result<(), Retcode> {
    if !general_restrict(world) || banner.gacha_type() == GachaType::Newbie {
        return Ok(());
    }

    let tables = world.resource::<BannerSet>().tables();
    let Some(row) = tables.restricts.get(banner.gacha_type().code()) else {
        return Ok(());
    };

    if counted.schedule_daily.saturating_add(times) > row.general_limit_count {
        return Err(Retcode::GACHA_GENERAL_TIMES_LIMIT);
    }

    Ok(())
}

pub(crate) fn general_restrict(world: &World) -> bool {
    world
        .get_resource::<GachaRules>()
        .is_some_and(|rules| rules.general_restrict)
}

/// Only the beginner's wish has a limit.
pub(crate) fn times_limit(banner: &Banner, record: &GachaRecord) -> (u32, u32) {
    let Some(newbie) = banner.row.newbie else {
        return (u32::MAX, u32::MAX);
    };
    let limit = newbie.gacha_times_limit;

    (limit, limit.saturating_sub(record.pity.total))
}

/// A ten-pull costs ten singles, the beginner's wish has its own.
pub(crate) fn cost_of(banner: &Banner, record: &GachaRecord, times: u32) -> ItemCount {
    let row = banner.row;
    let Some(newbie) = row.newbie else {
        return ItemCount {
            item: row.cost_item_id,
            count: row.cost_item_num.saturating_mul(times),
        };
    };

    let (item, count) = match times {
        TEN_PULL if record.total_ten == 0 => (
            newbie.first_ten_cost_item_id,
            newbie.first_ten_cost_item_num,
        ),
        TEN_PULL => (newbie.ten_cost_item_id, newbie.ten_cost_item_num),
        _ => (newbie.single_cost_item_id, newbie.single_cost_item_num),
    };

    ItemCount { item, count }
}

/// `{schedule}`, `{type}`, `{banner}`, and `{up5}` and `{up4}` as `,`-joined ids after overrides.
fn url(template: &str, banner: &Banner) -> String {
    template
        .replace("{schedule}", &banner.schedule_id.to_string())
        .replace("{type}", &banner.gacha_type().code().to_string())
        .replace("{banner}", &banner.row.id.to_string())
        .replace("{up5}", &joined(banner.up_items(Rarity::S5)))
        .replace("{up4}", &joined(banner.up_items(Rarity::S4)))
}

/// The sdk's details page reads the up lists from here, so a template without them gets them.
fn prob_url(template: &str, banner: &Banner) -> String {
    let mut filled = url(template, banner);
    for (key, rarity) in [("up5", Rarity::S5), ("up4", Rarity::S4)] {
        if template.contains(&format!("{{{key}}}")) {
            continue;
        }

        let separator = if filled.contains('?') { '&' } else { '?' };
        let items = joined(banner.up_items(rarity));
        filled.push_str(&format!("{separator}{key}={items}"));
    }

    filled
}

fn joined(items: &[ItemId]) -> String {
    let ids: Vec<String> = items.iter().map(|item| item.0.to_string()).collect();
    ids.join(",")
}

fn secs(at: UnixMillis) -> u32 {
    u32::try_from(at.0 / 1000).unwrap_or(u32::MAX)
}

fn ids(data: &ResourcePack, items: &[ItemId]) -> Vec<u32> {
    items
        .iter()
        .map(|&item| client_item(data, item).0)
        .collect()
}

/// `counted` is the record whose counters the banner shows, wish-2's own or `record`.
fn gacha_info(
    data: &ResourcePack,
    banner: &Banner,
    record: &GachaRecord,
    counted: &GachaRecord,
) -> GachaInfo {
    let row = banner.row;
    let up_infos = banner.up.iter().map(|config| GachaUpInfo {
        item_id_list: ids(data, &config.items),
        item_parent_type: config.rarity.code(),
        ..GachaUpInfo::default()
    });

    let record_url = url(&row.record_url, banner);
    let prob_url = prob_url(&row.prob_url, banner);
    let (limit, left) = times_limit(banner, counted);
    let single = cost_of(banner, counted, SINGLE_PULL);
    let ten = cost_of(banner, counted, TEN_PULL);

    let mut info = GachaInfo {
        gacha_record_url_oversea: record_url.clone(),
        gacha_prob_url_oversea: prob_url.clone(),
        gacha_up_info_list: up_infos.collect(),
        display_up4_item_list: ids(data, banner.display_up4),
        gacha_prob_url: prob_url,
        display_up5_item_list: ids(data, &banner.display_up5),
        gacha_prefab_path: row.prefab_path.clone(),
        gacha_preview_prefab_path: row.preview_prefab_path.clone(),
        gacha_record_url: record_url,
        title_textmap: row.title_textmap.clone(),
        begin_time: secs(banner.entry.begin),
        end_time: secs(banner.entry.end),
        cost_item_id: single.item.0,
        schedule_id: banner.schedule_id,
        gacha_type: banner.gacha_type().code(),
        ten_cost_item_id: ten.item.0,
        gacha_times_limit: limit,
        left_gacha_times: left,
        cost_item_num: single.count,
        ten_cost_item_num: ten.count,
        gacha_sort_id: banner.sort_id,
        cur_schedule_daily_gacha_times: counted.schedule_daily,
        ..GachaInfo::default()
    };

    if let Some(config) = banner.wish {
        let wish = record.pity.wish;
        info.wish_item_id = wish.map_or(0, |wish| wish.item.0);
        info.wish_progress = wish.map_or(0, |wish| wish.progress);
        info.wish_max_progress = config.wish_max_progress;
        info.is_new_wish = record.new_wish;
    }

    info
}

/// A banner whose times limit the player has used up is left out, so the beginner's wish closes.
fn listed_info(world: &World, player: Entity, banner: &Banner) -> Option<GachaInfo> {
    let (record, _) = record_for(world, player, banner);
    let own = own_record(world, player, banner);
    let counted = own.as_ref().unwrap_or(&record);
    let (_, left) = times_limit(banner, counted);
    let data = &world.resource::<GameData>().0;

    (left > 0).then(|| gacha_info(data, banner, &record, counted))
}

/// Open banners and the general restriction switch.
///
/// A bare 141 while locked, a bare 1401 with none.
pub(crate) fn on_get_gacha_info(
    world: &mut World,
    ctx: &HandlerCtx,
    _: GetGachaInfoReq,
) -> GetGachaInfoRsp {
    if is_locked(world, ctx.player) {
        return GetGachaInfoRsp {
            retcode: Retcode::OPEN_STATE_NOT_OPEN.0,
            ..GetGachaInfoRsp::default()
        };
    }

    let now = world.resource::<WallClock>().now();
    let set = world.resource::<BannerSet>();
    let windows = world.resource::<BannerWindows>();
    let open = open_for(world, ctx.player, set, windows, now);

    let infos: Vec<GachaInfo> = open
        .iter()
        .filter_map(|banner| listed_info(world, ctx.player, banner))
        .collect();
    if infos.is_empty() {
        return GetGachaInfoRsp {
            retcode: Retcode::GACHA_INAVAILABLE.0,
            ..GetGachaInfoRsp::default()
        };
    }

    let restrict = general_restrict(world);
    let mut entity = world.entity_mut(ctx.player);
    let mut state = entity.entry::<GachaState>().or_default().into_mut();
    state.random = state.random.wrapping_add(1);

    GetGachaInfoRsp {
        gacha_info_list: infos,
        daily_gacha_times: state.daily.times,
        gacha_random: state.random,
        is_under_general_restrict: restrict,
        ..GetGachaInfoRsp::default()
    }
}

/// The open banner's path is no longer new.
pub(crate) fn on_gacha_open_wish(world: &mut World, ctx: &HandlerCtx, notify: GachaOpenWishNotify) {
    if is_locked(world, ctx.player) {
        return debug!("wish path opened while the wish state is locked");
    }

    let set = world.resource::<BannerSet>().clone();
    let windows = world.resource::<BannerWindows>().clone();
    let (schedule_id, gacha_type) = (notify.gacha_schedule_id, notify.gacha_type);
    let found = find_open(world, ctx.player, &set, &windows, schedule_id, gacha_type);
    let Ok(banner) = found else {
        return debug!("wish path of schedule {schedule_id} opened but it is not open");
    };

    let (mut record, _) = record_for(world, ctx.player, &banner);
    record.new_wish = false;
    store_record(world, ctx.player, &banner, record);
}

/// Whether any open schedule's path is new, unsent while none is open.
pub(crate) fn notify_simple_info(world: &mut World, player: Entity) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };

    let now = world.resource::<WallClock>().now();
    let set = world.resource::<BannerSet>();
    let windows = world.resource::<BannerWindows>();
    let client = world.get::<ProtocolVersion>(player);
    let open = set.open_at(windows, now, client, &|_| true);
    if open.is_empty() {
        return;
    }

    let is_new = open
        .iter()
        .any(|banner| record_for(world, player, banner).0.new_wish);
    let notify = GachaSimpleInfoNotify { is_new, ..GachaSimpleInfoNotify::default() };
    send(world, Recipient::Player(uid), notify);
}

pub(crate) fn on_gacha_wish(
    world: &mut World,
    ctx: &HandlerCtx,
    req: GachaWishReq,
) -> GachaWishRsp {
    if is_locked(world, ctx.player) {
        return GachaWishRsp {
            retcode: Retcode::OPEN_STATE_NOT_OPEN.0,
            ..GachaWishRsp::default()
        };
    }

    set_wish(world, ctx, &req).unwrap_or_else(|retcode| GachaWishRsp {
        retcode: retcode.0,
        gacha_type: req.gacha_type,
        gacha_schedule_id: req.gacha_schedule_id,
        wish_item_id: req.item_id,
        ..GachaWishRsp::default()
    })
}

/// A pool item up at the path's rarity, or 0 to clear the path.
fn set_wish(
    world: &mut World,
    ctx: &HandlerCtx,
    req: &GachaWishReq,
) -> Result<GachaWishRsp, Retcode> {
    let player = ctx.player;
    let set = world.resource::<BannerSet>().clone();
    let windows = world.resource::<BannerWindows>().clone();
    let config = *set.wish_config(req.gacha_type).ok_or(Retcode::FAIL)?;
    let (schedule_id, gacha_type) = (req.gacha_schedule_id, req.gacha_type);
    let banner = find_open(world, player, &set, &windows, schedule_id, gacha_type)?;

    let item = ItemId(req.item_id);
    if item.0 != 0 {
        if !banner.pool.iter().any(|row| row.item_id == item) {
            return Err(Retcode::FAIL);
        }

        let up = banner
            .up
            .iter()
            .find(|up| up.rarity == config.wish_parent_type);
        if !up.is_some_and(|up| up.items.contains(&item)) {
            return Err(Retcode::GACHA_WISH_INVALID_ITEM);
        }
    }

    let (mut record, _) = record_for(world, player, &banner);
    let current = record.pity.wish.map_or(ItemId(0), |wish| wish.item);
    if current == item {
        return Err(Retcode::GACHA_WISH_SAME_ITEM);
    }

    record.pity.wish = (item.0 != 0).then_some(Wish { item, progress: 0 });
    store_record(world, player, &banner, record);
    request(world, RequestSave { uid: ctx.uid });

    Ok(GachaWishRsp {
        wish_item_id: item.0,
        wish_max_progress: config.wish_max_progress,
        wish_progress: 0,
        gacha_type: req.gacha_type,
        gacha_schedule_id: req.gacha_schedule_id,
        ..GachaWishRsp::default()
    })
}

/// Refuses each pull: no Beyond banner ever opens here.
pub(crate) fn on_beyond_do_gacha(
    _: &mut World,
    _: &HandlerCtx,
    req: BeyondDoGachaReq,
) -> BeyondDoGachaRsp {
    BeyondDoGachaRsp {
        retcode: Retcode::GACHA_INAVAILABLE.0,
        schedule_id: req.schedule_id,
        gacha_times: req.gacha_times,
        ..BeyondDoGachaRsp::default()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_proto::game::{DoGachaReq, DoGachaRsp};
    use open_shen_protobuf::Message;

    use super::*;
    use crate::banner::{RawBannerEntry, apply_banner_windows, reload_banners};
    use crate::proto::BannerOverridesBin;
    use crate::testing::*;
    use crate::wish::on_do_gacha;

    fn info(harness: &mut Harness) -> GetGachaInfoRsp {
        let ctx = harness.ctx();
        on_get_gacha_info(&mut harness.world, &ctx, GetGachaInfoReq::default())
    }

    fn wish(harness: &mut Harness, item: ItemId) -> GachaWishRsp {
        wish_on(harness, 302, item)
    }

    fn wish_on(harness: &mut Harness, gacha_type: u32, item: ItemId) -> GachaWishRsp {
        let ctx = harness.ctx();
        let req = GachaWishReq {
            gacha_schedule_id: SCHEDULE,
            item_id: item.0,
            gacha_type,
            ..GachaWishReq::default()
        };

        on_gacha_wish(&mut harness.world, &ctx, req)
    }

    fn open_path(harness: &mut Harness) {
        let ctx = harness.ctx();
        let opened = GachaOpenWishNotify {
            gacha_type: 302,
            gacha_schedule_id: SCHEDULE,
            ..GachaOpenWishNotify::default()
        };
        on_gacha_open_wish(&mut harness.world, &ctx, opened);
    }

    fn simple_info(harness: &mut Harness) -> Vec<GachaSimpleInfoNotify> {
        notify_simple_info(&mut harness.world, harness.player);
        harness.sent_of()
    }

    #[test]
    fn gacha_info_lists_the_open_banner_with_its_urls_filled_in() {
        let mut harness = Harness::new(CHARACTER);

        let rsp = info(&mut harness);

        assert_eq!(rsp.gacha_random, harness.random());
        let info = &rsp.gacha_info_list[0];
        assert_eq!((info.schedule_id, info.gacha_type), (SCHEDULE, 301));
        assert_eq!(
            info.gacha_record_url,
            "http://localhost:8080/gacha/record?s=10&t=301"
        );
        assert_eq!(
            info.gacha_prob_url,
            "http://localhost:8080/gacha/details?banner=1001&up5=10000089&up4=10000050"
        );
        assert_eq!(info.display_up5_item_list, [card(PROMO).0]);
        assert_eq!(info.gacha_up_info_list[0].item_parent_type, 1);
        assert_eq!(info.end_time, (END.0 / 1000) as u32);
        assert_eq!(info.gacha_times_limit, u32::MAX);
        assert_eq!((info.cost_item_num, info.ten_cost_item_num), (1, 10));
        assert_eq!(info.wish_max_progress, 0);
    }

    #[test]
    fn a_chronicled_banner_is_listed_under_type_500() {
        let mut harness = Harness::new(CHRONICLED);

        let rsp = info(&mut harness);

        assert_eq!(listed(&rsp), [(SCHEDULE, 500)]);
        assert_eq!(
            rsp.gacha_info_list[0].gacha_record_url,
            "http://localhost:8080/gacha/record?s=10&t=500"
        );
    }

    #[test]
    fn the_details_url_carries_the_up_lists_an_entry_overrides() {
        let mut harness = Harness::new(CHARACTER);
        let mut payload = Vec::new();
        let overrides = BannerOverridesBin {
            up5_items: vec![STANDARD_FIVE.0],
            ..BannerOverridesBin::default()
        };

        overrides.encode(&mut payload);
        let rerun = RawBannerEntry { payload, ..entry(SCHEDULE, CHARACTER) };
        apply_banner_windows(&mut harness.world, 2, [rerun]);

        let rsp = info(&mut harness);

        assert_eq!(
            rsp.gacha_info_list[0].gacha_prob_url,
            "http://localhost:8080/gacha/details?banner=1001&up5=10000003&up4=10000050"
        );
    }

    #[test]
    fn a_details_url_without_the_up_placeholders_gets_the_up_lists_appended() {
        let data = pack_with(|row| {
            row.prob_url = "http://localhost:8080/gacha/details?banner={banner}".to_owned();
        });
        let mut harness = Harness::over(data, &[entry(SCHEDULE, CHARACTER)]);

        let rsp = info(&mut harness);

        assert_eq!(
            rsp.gacha_info_list[0].gacha_prob_url,
            "http://localhost:8080/gacha/details?banner=1001&up5=10000089&up4=10000050"
        );
    }

    #[test]
    fn each_gacha_info_moves_the_random_on() {
        let mut harness = Harness::new(CHARACTER);
        let before = harness.random();

        let first = info(&mut harness);
        let second = info(&mut harness);

        assert_eq!(first.gacha_random, before.wrapping_add(1));
        assert_eq!(second.gacha_random, before.wrapping_add(2));
    }

    #[test]
    fn gacha_info_is_unavailable_without_an_open_entry() {
        let mut harness = Harness::new(CHARACTER);
        apply_banner_windows(&mut harness.world, 2, []);

        let rsp = info(&mut harness);

        assert_eq!(rsp.retcode, Retcode::GACHA_INAVAILABLE.0);
        assert!(rsp.gacha_info_list.is_empty());
        assert_ne!(harness.random(), 0);
        assert_eq!(rsp.gacha_random, 0);
    }

    #[test]
    fn gacha_info_answers_a_bare_141_while_the_wish_state_is_locked() {
        let mut harness = Harness::new(CHARACTER);
        harness.lock_wishes();
        let before = harness.random();

        let rsp = info(&mut harness);

        let bare = GetGachaInfoRsp {
            retcode: Retcode::OPEN_STATE_NOT_OPEN.0,
            ..GetGachaInfoRsp::default()
        };

        assert_eq!(rsp, bare);
        assert_eq!(harness.random(), before);
    }

    fn ten_pull(harness: &mut Harness, schedule: u32, gacha_type: u32) -> DoGachaRsp {
        let ctx = harness.ctx();
        let req = DoGachaReq {
            gacha_times: 10,
            gacha_type,
            gacha_random: harness.random(),
            gacha_schedule_id: schedule,
            ..DoGachaReq::default()
        };

        let rsp = on_do_gacha(&mut harness.world, &ctx, req);
        harness.settle();

        rsp
    }

    fn listed(rsp: &GetGachaInfoRsp) -> Vec<(u32, u32)> {
        let infos = rsp.gacha_info_list.iter();
        infos
            .map(|info| (info.schedule_id, info.gacha_type))
            .collect()
    }

    #[test]
    fn permanent_banners_are_listed_with_an_empty_calendar() {
        let mut harness = Harness::over(permanent_pack(), &[]);

        let rsp = info(&mut harness);

        assert_eq!(rsp.retcode, 0);
        assert_eq!(
            listed(&rsp),
            [(NEWBIE_SCHEDULE, 100), (STANDARD_SCHEDULE, 200)]
        );
        let newbie = &rsp.gacha_info_list[0];
        assert_eq!(
            (newbie.gacha_times_limit, newbie.left_gacha_times),
            (20, 20)
        );
        assert_eq!(newbie.ten_cost_item_num, 8);
    }

    #[test]
    fn the_beginner_banner_takes_its_first_ten_cost_once_and_leaves_the_list_after_20_wishes() {
        let mut harness = Harness::over(permanent_pack(), &[]);
        harness.give(FATE, 30);

        let first = ten_pull(&mut harness, NEWBIE_SCHEDULE, 100);
        let after_ten = info(&mut harness);
        let second = ten_pull(&mut harness, NEWBIE_SCHEDULE, 100);
        let third = ten_pull(&mut harness, NEWBIE_SCHEDULE, 100);

        assert_eq!((first.retcode, second.retcode), (0, 0));
        assert_eq!(first.ten_cost_item_num, 10);
        assert_eq!(harness.count(FATE), 12);
        let newbie = &after_ten.gacha_info_list[0];
        assert_eq!(
            (newbie.left_gacha_times, newbie.ten_cost_item_num),
            (10, 10)
        );
        assert_eq!(third.retcode, Retcode::GACHA_TIMES_LIMIT.0);
        assert_eq!(listed(&info(&mut harness)), [(STANDARD_SCHEDULE, 200)]);
    }

    #[test]
    fn a_wish_on_a_five_star_up_item_sets_it_with_no_progress() {
        let mut harness = Harness::new(WEAPON);

        let rsp = wish(&mut harness, WEAPON_UP[1]);

        assert_eq!(rsp.retcode, 0);
        assert_eq!(
            (rsp.wish_item_id, rsp.wish_max_progress),
            (WEAPON_UP[1].0, 1)
        );
        assert_eq!(
            info(&mut harness).gacha_info_list[0].wish_item_id,
            WEAPON_UP[1].0
        );
    }

    #[test]
    fn setting_a_wish_item_requests_a_save() {
        let mut harness = Harness::new(WEAPON);

        wish(&mut harness, WEAPON_UP[1]);
        harness.settle();

        assert_eq!(harness.saves(), [UID]);
    }

    #[test]
    fn a_new_path_shows_as_new_until_the_client_opens_it() {
        let mut harness = Harness::new(WEAPON);
        let ctx = harness.ctx();

        let before = info(&mut harness).gacha_info_list[0].is_new_wish;
        let opened = GachaOpenWishNotify {
            gacha_type: 302,
            gacha_schedule_id: SCHEDULE,
            ..GachaOpenWishNotify::default()
        };

        on_gacha_open_wish(&mut harness.world, &ctx, opened);
        let after = info(&mut harness).gacha_info_list[0].is_new_wish;

        assert!(before);
        assert!(!after);
    }

    #[test]
    fn a_wish_item_answers_a_bare_141_while_the_wish_state_is_locked() {
        let mut harness = Harness::new(WEAPON);
        harness.lock_wishes();

        let rsp = wish(&mut harness, WEAPON_UP[1]);

        let bare = GachaWishRsp {
            retcode: Retcode::OPEN_STATE_NOT_OPEN.0,
            ..GachaWishRsp::default()
        };

        assert_eq!(rsp, bare);
        assert!(harness.state().records.is_empty());
    }

    #[test]
    fn opening_a_path_while_the_wish_state_is_locked_leaves_it_new() {
        let mut harness = Harness::new(WEAPON);
        harness.lock_wishes();

        open_path(&mut harness);

        assert!(harness.state().records.is_empty());
    }

    #[test]
    fn the_simple_info_is_new_until_the_open_path_is_opened() {
        let mut harness = Harness::new(WEAPON);

        let before = simple_info(&mut harness);
        open_path(&mut harness);
        let after = simple_info(&mut harness);

        let notify = |is_new| GachaSimpleInfoNotify { is_new, ..GachaSimpleInfoNotify::default() };
        assert_eq!(before, [notify(true)]);
        assert_eq!(after, [notify(false)]);
    }

    #[test]
    fn the_simple_info_is_not_new_without_a_path() {
        let mut harness = Harness::new(CHARACTER);

        let sent = simple_info(&mut harness);

        assert_eq!(sent, [GachaSimpleInfoNotify::default()]);
    }

    #[test]
    fn a_banner_on_a_panel_only_7_3_has_is_listed_only_to_7_3_clients() {
        let entries = [entry(SCHEDULE, CHARACTER), entry(11, STANDARD)];
        let mut harness = Harness::over(new_panel_pack(CHARACTER), &entries);
        let mut listed = |codec| -> Vec<u32> {
            harness.play_as(codec);
            let infos = info(&mut harness).gacha_info_list;
            infos.iter().map(|info| info.schedule_id).collect()
        };

        assert_eq!(listed("v72"), [11]);
        assert_eq!(listed("v73"), [SCHEDULE, 11]);
    }

    #[test]
    fn a_7_2_client_can_not_pull_on_a_panel_only_7_3_has() {
        let entries = [entry(SCHEDULE, CHARACTER), entry(11, STANDARD)];
        let mut harness = Harness::over(new_panel_pack(CHARACTER), &entries);
        harness.give(FATE, 1);
        let mut pull = |codec| {
            harness.play_as(codec);
            let ctx = harness.ctx();
            let req = DoGachaReq {
                gacha_times: SINGLE_PULL,
                gacha_type: 301,
                gacha_random: harness.random(),
                gacha_schedule_id: SCHEDULE,
                ..DoGachaReq::default()
            };
            let retcode = on_do_gacha(&mut harness.world, &ctx, req).retcode;

            (retcode, harness.count(FATE))
        };

        assert_eq!(pull("v72"), (Retcode::GACHA_SCHEDULE_NOT_MATCH.0, 1));
        assert_eq!(pull("v73"), (Retcode::SUCC.0, 0));
    }

    #[test]
    fn a_path_on_a_panel_only_7_3_has_is_new_only_to_7_3_clients() {
        let entries = [entry(SCHEDULE, WEAPON)];
        let mut harness = Harness::over(new_panel_pack(WEAPON), &entries);

        harness.play_as("v72");
        let older = simple_info(&mut harness);
        harness.play_as("v73");
        let newer = simple_info(&mut harness);

        assert!(older.is_empty());
        let notify = GachaSimpleInfoNotify { is_new: true, ..GachaSimpleInfoNotify::default() };
        assert_eq!(newer, [notify]);
    }

    #[test]
    fn wish_2_counts_on_the_first_301_banner_the_players_client_has() {
        let entries = [
            entry(SCHEDULE, CHARACTER),
            entry(11, SURE_PROMO),
            entry(12, SPECIAL),
        ];
        let mut harness = Harness::over(new_panel_pack(CHARACTER), &entries);
        harness.play_as("v72");
        let set = harness.world.resource::<BannerSet>().clone();
        let windows = harness.world.resource::<BannerWindows>().clone();
        let special = find_open(&harness.world, harness.player, &set, &windows, 12, 400).unwrap();

        let (record, _) = record_for(&harness.world, harness.player, &special);

        assert_eq!(record.schedule_id, 11);
    }

    #[test]
    fn a_reload_resends_the_simple_info_to_every_player_here() {
        let mut harness = Harness::new(WEAPON);

        reload_banners(&mut harness.world, Arc::new(tables_with(|_| {})));

        let notify = GachaSimpleInfoNotify { is_new: true, ..GachaSimpleInfoNotify::default() };
        assert_eq!(harness.sent_of::<GachaSimpleInfoNotify>(), [notify]);
    }

    #[test]
    fn no_simple_info_is_sent_with_no_schedule_open() {
        let mut harness = Harness::new(WEAPON);
        apply_banner_windows(&mut harness.world, 2, []);

        let sent = simple_info(&mut harness);

        assert!(sent.is_empty());
    }

    #[test]
    fn a_wish_of_item_0_clears_the_path() {
        let mut harness = Harness::new(WEAPON);
        wish(&mut harness, WEAPON_UP[1]);

        let cleared = wish(&mut harness, ItemId(0));
        let again = wish(&mut harness, ItemId(0));

        assert_eq!(cleared.retcode, 0);
        assert_eq!(again.retcode, Retcode::GACHA_WISH_SAME_ITEM.0);
        assert_eq!(info(&mut harness).gacha_info_list[0].wish_item_id, 0);
    }

    #[test]
    fn a_wish_on_a_gacha_type_without_a_path_fails() {
        let mut harness = Harness::new(CHARACTER);

        let rsp = wish_on(&mut harness, 301, PROMO);

        assert_eq!(rsp.retcode, Retcode::FAIL.0);
        assert_eq!(rsp.wish_item_id, PROMO.0);
    }

    #[test]
    fn a_wish_outside_the_up_items_or_on_the_same_item_is_refused() {
        let mut harness = Harness::new(WEAPON);
        wish(&mut harness, WEAPON_UP[0]);

        let same = wish(&mut harness, WEAPON_UP[0]);
        let not_up = wish(&mut harness, OTHER_FIVE_WEAPON);
        let outside = wish(&mut harness, PROMO);

        assert_eq!(same.retcode, Retcode::GACHA_WISH_SAME_ITEM.0);
        assert_eq!(not_up.retcode, Retcode::GACHA_WISH_INVALID_ITEM.0);
        assert_eq!(outside.retcode, Retcode::FAIL.0);
    }
}
