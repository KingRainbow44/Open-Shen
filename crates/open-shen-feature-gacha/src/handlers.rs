//! `GetGachaInfoReq` and `GachaWishReq`, and which banners a player may wish on.

use open_shen_ecs::prelude::*;
use open_shen_player_quest::api::is_quest_finished;
use open_shen_proto::game::{
    GachaInfo, GachaUpInfo, GachaWishReq, GachaWishRsp, GetGachaInfoReq, GetGachaInfoRsp,
};
use open_shen_resources::ResourcePack;
use open_shen_types::{ItemId, Retcode, UnixMillis};

use crate::banner::{Banner, BannerCond, BannerSet, BannerWindows};
use crate::card::client_item;
use crate::roll::{GuaranteeRule, Wish};
use crate::state::{GachaRecord, GachaState};
use crate::types::{GachaType, PityKey, Rarity};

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
    set.open_at(windows, now, &holds)
}

/// The open banner a request names; `GACHA_INAVAILABLE` when nothing is open at all.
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
    let open = set.open_at(windows, now, &|_| true);
    let owner = match banner.gacha_type() {
        GachaType::SpecialActivityAvatar => open
            .iter()
            .find(|open| open.gacha_type() == GachaType::ActivityAvatar),
        _ => Some(banner),
    };
    let rules = match owner {
        Some(owner) => {
            let guarantees = &owner.row.guarantees;
            record.switch_schedule(owner.schedule_id, guarantees, owner.gacha_type());
            guarantees.clone()
        }
        // No 301 open: official walks the ids the record already counts.
        None => {
            let counted = &record.pity.guarantees;
            let rules = banner.row.guarantees.iter();
            rules
                .filter(|rule| counted.contains_key(&rule.id))
                .copied()
                .collect()
        }
    };

    let up5 = banner.up_items(Rarity::S5);
    let stale = record
        .pity
        .wish
        .is_some_and(|wish| !up5.contains(&wish.item));
    if stale {
        record.pity.wish = None;
    }
    (record, rules)
}

pub(crate) fn store_record(
    world: &mut World,
    player: Entity,
    banner: &Banner,
    record: GachaRecord,
) {
    let key = PityKey::of(banner.gacha_type());
    let mut entity = world.entity_mut(player);
    let mut state = entity.entry::<GachaState>().or_default().into_mut();
    state.records.insert(key, record);
}

/// Official `getGachaTimesLimit` and `getLeftGachaTimes`: an unlimited banner sends `u32::MAX`.
pub(crate) fn times_limit(banner: &Banner, record: &GachaRecord) -> (u32, u32) {
    let limit = banner.row.gacha_times_limit;
    if limit == 0 {
        return (u32::MAX, u32::MAX);
    }
    (limit, limit.saturating_sub(record.pity.total))
}

/// `{schedule}`, `{type}` and `{banner}` filled in.
fn url(template: &str, banner: &Banner) -> String {
    template
        .replace("{schedule}", &banner.schedule_id.to_string())
        .replace("{type}", &banner.gacha_type().code().to_string())
        .replace("{banner}", &banner.row.id.to_string())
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

fn gacha_info(data: &ResourcePack, banner: &Banner, record: &GachaRecord) -> GachaInfo {
    let row = banner.row;
    let up_infos = banner.up.iter().map(|config| GachaUpInfo {
        item_id_list: ids(data, &config.items),
        item_parent_type: config.rarity.code(),
        ..GachaUpInfo::default()
    });
    let record_url = url(&row.record_url, banner);
    let prob_url = url(&row.prob_url, banner);
    let wish = record.pity.wish;
    let (limit, left) = times_limit(banner, record);

    GachaInfo {
        gacha_record_url_oversea: record_url.clone(),
        gacha_prob_url_oversea: prob_url.clone(),
        gacha_up_info_list: up_infos.collect(),
        display_up4_item_list: ids(data, banner.display_up4),
        gacha_prob_url: prob_url,
        display_up5_item_list: ids(data, banner.display_up5),
        gacha_prefab_path: row.prefab_path.clone(),
        gacha_preview_prefab_path: row.preview_prefab_path.clone(),
        gacha_record_url: record_url,
        title_textmap: row.title_textmap.clone(),
        is_new_wish: record.new_wish,
        begin_time: secs(banner.entry.begin),
        wish_item_id: wish.map_or(0, |wish| wish.item.0),
        end_time: secs(banner.entry.end),
        cost_item_id: row.cost_item_id.0,
        schedule_id: banner.schedule_id,
        wish_max_progress: row.wish_max_progress,
        gacha_type: banner.gacha_type().code(),
        wish_progress: wish.map_or(0, |wish| wish.progress),
        ten_cost_item_id: row.ten_cost_item_id.0,
        gacha_times_limit: limit,
        left_gacha_times: left,
        cost_item_num: row.cost_item_num,
        ten_cost_item_num: row.ten_cost_item_num,
        gacha_sort_id: banner.sort_id,
        ..GachaInfo::default()
    }
}

/// A banner whose times limit the player has used up is left out, so the beginner's wish closes.
fn listed_info(world: &World, player: Entity, banner: &Banner) -> Option<GachaInfo> {
    let (record, _) = record_for(world, player, banner);
    let (_, left) = times_limit(banner, &record);
    let data = &world.resource::<GameData>().0;
    (left > 0).then(|| gacha_info(data, banner, &record))
}

/// Open banners with restrictions always off, or bare `GACHA_INAVAILABLE` as official when none is.
pub(crate) fn on_get_gacha_info(
    world: &mut World,
    ctx: &HandlerCtx,
    _: GetGachaInfoReq,
) -> GetGachaInfoRsp {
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

    let state = world.get::<GachaState>(ctx.player);

    GetGachaInfoRsp {
        gacha_info_list: infos,
        daily_gacha_times: state.map_or(0, |state| state.daily.times),
        gacha_random: state.map_or(0, |state| state.random),
        ..GetGachaInfoRsp::default()
    }
}

pub(crate) fn on_gacha_wish(
    world: &mut World,
    ctx: &HandlerCtx,
    req: GachaWishReq,
) -> GachaWishRsp {
    set_wish(world, ctx.player, &req).unwrap_or_else(|retcode| GachaWishRsp {
        retcode: retcode.0,
        gacha_type: req.gacha_type,
        gacha_schedule_id: req.gacha_schedule_id,
        ..GachaWishRsp::default()
    })
}

/// Only a banner with a wish takes one, and only one of its five-star up items.
fn set_wish(
    world: &mut World,
    player: Entity,
    req: &GachaWishReq,
) -> Result<GachaWishRsp, Retcode> {
    let set = world.resource::<BannerSet>().clone();
    let windows = world.resource::<BannerWindows>().clone();
    let (schedule_id, gacha_type) = (req.gacha_schedule_id, req.gacha_type);
    let banner = find_open(world, player, &set, &windows, schedule_id, gacha_type)?;

    let item = ItemId(req.item_id);
    let wish_max = banner.row.wish_max_progress;
    if wish_max == 0 || !banner.up_items(Rarity::S5).contains(&item) {
        return Err(Retcode::GACHA_WISH_INVALID_ITEM);
    }
    let (mut record, _) = record_for(world, player, &banner);
    if record.pity.wish.is_some_and(|wish| wish.item == item) {
        return Err(Retcode::GACHA_WISH_SAME_ITEM);
    }

    record.pity.wish = Some(Wish { item, progress: 0 });
    store_record(world, player, &banner, record);

    Ok(GachaWishRsp {
        wish_item_id: item.0,
        wish_max_progress: wish_max,
        wish_progress: 0,
        gacha_type: req.gacha_type,
        gacha_schedule_id: req.gacha_schedule_id,
        ..GachaWishRsp::default()
    })
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{DoGachaReq, DoGachaRsp};
    use open_shen_protobuf::Message;

    use super::*;
    use crate::banner::{RawBannerEntry, apply_banner_windows};
    use crate::proto::BannerOverridesBin;
    use crate::testing::*;
    use crate::wish::on_do_gacha;

    fn info(harness: &mut Harness) -> GetGachaInfoRsp {
        let ctx = harness.ctx();
        on_get_gacha_info(&mut harness.world, &ctx, GetGachaInfoReq::default())
    }

    fn wish(harness: &mut Harness, item: ItemId) -> GachaWishRsp {
        let ctx = harness.ctx();
        let req = GachaWishReq {
            gacha_schedule_id: SCHEDULE,
            item_id: item.0,
            gacha_type: 302,
            ..GachaWishReq::default()
        };
        on_gacha_wish(&mut harness.world, &ctx, req)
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
            "http://localhost:8080/gacha/details?banner=1001"
        );
        assert_eq!(info.display_up5_item_list, [card(PROMO).0]);
        assert_eq!(info.gacha_up_info_list[0].item_parent_type, 1);
        assert_eq!(info.end_time, (END.0 / 1000) as u32);
        assert_eq!(info.gacha_times_limit, u32::MAX);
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
    fn the_beginner_banner_takes_8_fates_a_ten_pull_and_leaves_the_list_after_20_wishes() {
        let mut harness = Harness::over(permanent_pack(), &[]);
        harness.give(FATE, 30);

        let first = ten_pull(&mut harness, NEWBIE_SCHEDULE, 100);
        let after_ten = info(&mut harness);
        let second = ten_pull(&mut harness, NEWBIE_SCHEDULE, 100);
        let third = ten_pull(&mut harness, NEWBIE_SCHEDULE, 100);

        assert_eq!((first.retcode, second.retcode), (0, 0));
        assert_eq!(harness.count(FATE), 14);
        assert_eq!(after_ten.gacha_info_list[0].left_gacha_times, 10);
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
    fn a_wish_no_longer_up_after_an_override_is_cleared() {
        let mut harness = Harness::new(WEAPON);
        wish(&mut harness, WEAPON_UP[1]);
        let mut payload = Vec::new();
        let overrides = BannerOverridesBin {
            up5_items: vec![WEAPON_UP[0].0],
            ..BannerOverridesBin::default()
        };
        overrides.encode(&mut payload);
        let rerun = RawBannerEntry {
            payload,
            ..entry(SCHEDULE, WEAPON)
        };

        apply_banner_windows(&mut harness.world, 2, [rerun]);

        assert_eq!(info(&mut harness).gacha_info_list[0].wish_item_id, 0);
    }

    #[test]
    fn a_wish_outside_the_up_items_or_on_the_same_item_is_refused() {
        let mut harness = Harness::new(WEAPON);
        wish(&mut harness, WEAPON_UP[0]);

        let same = wish(&mut harness, WEAPON_UP[0]);
        let outside = wish(&mut harness, PROMO);

        assert_eq!(same.retcode, Retcode::GACHA_WISH_SAME_ITEM.0);
        assert_eq!(outside.retcode, Retcode::GACHA_WISH_INVALID_ITEM.0);
    }
}
