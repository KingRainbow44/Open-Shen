//! Official `BounceConjuringActivity`'s chapters: each one's watchers and best total score.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::{DailyRules, begin_secs_by_open_day};
use open_shen_player_watcher::table::Cx;
use open_shen_player_watcher::{self as watcher, Step, WatcherConfig, WatcherId, WatcherKind};
use open_shen_proto::game::activity_info::Detail;
use open_shen_proto::game::{
    BounceConjuringActivityDetailInfo, BounceConjuringChapterInfo,
    BounceConjuringGallerySettleInfo, BounceConjuringSettleNotify,
};
use open_shen_resources::{BounceConjuringChapterRow, NewActivityType, WatcherTriggerType};
use open_shen_types::Retcode;
use tracing::debug;

use crate::dungeon_context::opening_of_type;
use crate::ids::ActivityId;
use crate::info::send_info;
use crate::kind::ActivityKind;
use crate::proto::BounceConjuringDetailBin;
use crate::record::{Activities, read_detail, write_detail};
use crate::send_to;
use crate::vintage::day_index;

pub(crate) const KIND: ActivityKind = ActivityKind {
    on_start: add_open_chapter_watchers,
    on_login: add_open_chapter_watchers,
    on_daily_refresh: open_due_chapters,
    on_settle: remove_chapter_watchers,
    detail,
    listed_watchers: open_chapter_watchers,
    ..ActivityKind::base(NewActivityType::BounceConjuring)
};

/// Official `GalleryBounceConjuringSettleEvent`, as each settled player's activity reads it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChapterSettle {
    pub gallery_id: u32,
    pub total_score: u32,
    pub players: BTreeMap<u32, BounceConjuringGallerySettleInfo>,
}

/// Official `onGallerySettleEvent`: the settle notify, and a higher total kept as the best.
pub fn gallery_settled(world: &mut World, player: Entity, settle: &ChapterSettle) {
    let Some((activity, _)) = opening_of_type(world, player, NewActivityType::BounceConjuring)
    else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().bounce_conjuring;
    let Some(chapter) = tables.chapter_of_gallery(settle.gallery_id) else {
        return debug!(
            "bounce conjuring gallery {} has no chapter",
            settle.gallery_id
        );
    };

    let mut detail = read_detail::<BounceConjuringDetailBin>(world, player, activity);
    let detail = detail.get_or_insert_default();
    let best = detail.best_scores.entry(chapter.chapter_id).or_default();
    let is_new_record = *best < settle.total_score;
    let notify = BounceConjuringSettleNotify {
        settle_info_map: settle.players.clone().into_iter().collect(),
        chapter_id: chapter.chapter_id,
        total_score: settle.total_score,
        is_new_record,
        ..BounceConjuringSettleNotify::default()
    };
    send_to(world, player, notify);

    if is_new_record {
        *best = settle.total_score;
        write_detail(world, player, activity, &*detail);
        send_info(world, player, activity);
    }
}

/// Official `checkGeneralMatch`'s bounce conjuring case: the one param is an open chapter.
pub fn check_match(world: &World, player: Entity, params: &[u32]) -> Result<(), Retcode> {
    let opening = opening_of_type(world, player, NewActivityType::BounceConjuring);
    let (activity, _) = opening.ok_or(Retcode::ACTIVITY_CLOSE)?;
    let [chapter_id] = params else {
        return Err(Retcode::FAIL);
    };

    let data = world.resource::<GameData>().0.clone();
    let chapter = data.activity().bounce_conjuring.chapters.get(*chapter_id);
    // Official reads an unknown chapter's open time as 0, so it opens with the activity.
    let open_day = chapter.map_or(0, |chapter| chapter.open_day);
    if !is_chapter_open(world, player, activity, open_day) {
        return Err(Retcode::FAIL);
    }

    Ok(())
}

/// Official `BounceConjuringScoreWatcher`, raised on every settled player standing in the scene.
pub fn report_score(world: &mut World, player: Entity, gallery_id: u32, total_score: u32) {
    let kind = WatcherTriggerType::BounceConjuringScore;
    watcher::report_with(world, player, kind, &(gallery_id, total_score), score_step);
}

pub(crate) fn install_refresh(world: &mut World) {
    let kind = WatcherTriggerType::BounceConjuringScore;
    watcher::set_leaf_refresh(world, kind, best_score_now);
}

/// p0 the gallery, p1 the least total.
fn score_step(config: &WatcherConfig, &(gallery_id, total): &(u32, u32)) -> Option<Step> {
    let enough = total >= config.param(1).unwrap_or(0);
    (config.param(0) == Some(gallery_id) && enough).then_some(Step::Add(1))
}

/// Official `refreshProgressImpl`: an unmoved watcher counts the opening activity's best.
fn best_score_now(cx: &Cx, config: &WatcherConfig) -> Option<Step> {
    if cx.cur != 0 {
        return None;
    }
    let opening = opening_of_type(cx.world, cx.player, NewActivityType::BounceConjuring);
    let (activity, _) = opening?;
    let gallery_id = config.param(0)?;
    let best = best_score_of_gallery(cx.world, cx.player, activity, gallery_id);

    score_step(config, &(gallery_id, best))
}

/// Official `getBestScoreByGalleryId`, 0 for a gallery no chapter names.
fn best_score_of_gallery(world: &World, player: Entity, activity: ActivityId, gallery: u32) -> u32 {
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().bounce_conjuring;
    let Some(chapter) = tables.chapter_of_gallery(gallery) else {
        return 0;
    };
    let detail = read_detail::<BounceConjuringDetailBin>(world, player, activity);

    detail
        .and_then(|detail| detail.best_scores.get(&chapter.chapter_id).copied())
        .unwrap_or(0)
}

/// Official's open stage execs add each chapter's watchers on its day; its `openDay` stands in.
fn add_open_chapter_watchers(world: &mut World, player: Entity, activity: ActivityId) {
    let data = world.resource::<GameData>().0.clone();
    let tables = data.activity();
    let day = day_index(world, player, activity);
    let opened = tables.bounce_conjuring.chapters.iter();
    let opened = opened.filter(|chapter| chapter.open_day <= day);
    for &id in opened.flat_map(|chapter| &chapter.watcher_id_list) {
        let record = world
            .get::<Activities>(player)
            .and_then(|all| all.get(activity));
        if record.is_none_or(|record| record.is_watcher_finished(id)) {
            continue;
        }
        let Some(row) = tables.watchers.get(id) else {
            continue;
        };
        let config = WatcherConfig::new(&row.trigger_config, row.progress);
        watcher::add(
            world,
            player,
            WatcherId::new(WatcherKind::Activity, id),
            &config,
        );
    }
}

/// Official's exec resends the info with a chapter's watchers; the close shows on the day after.
fn open_due_chapters(world: &mut World, player: Entity, activity: ActivityId) {
    add_open_chapter_watchers(world, player, activity);
    send_info(world, player, activity);
}

/// Official `delAllChapterWatcher`.
fn remove_chapter_watchers(world: &mut World, player: Entity, _: ActivityId) {
    let data = world.resource::<GameData>().0.clone();
    let chapters = data.activity().bounce_conjuring.chapters.iter();
    for &id in chapters.flat_map(|chapter| &chapter.watcher_id_list) {
        watcher::remove(world, player, WatcherId::new(WatcherKind::Activity, id));
    }
}

/// Official `fillWatcherProtoList`: each open chapter's watchers.
fn open_chapter_watchers(world: &World, player: Entity, activity: ActivityId) -> Vec<u32> {
    let data = world.resource::<GameData>().0.clone();
    let chapters = data.activity().bounce_conjuring.chapters.iter();
    let open =
        chapters.filter(|chapter| is_chapter_open(world, player, activity, chapter.open_day));

    open.flat_map(|chapter| chapter.watcher_id_list.iter().copied())
        .collect()
}

/// Official `isChapterOpen`: opening, the content not closed, past the chapter's open day.
fn is_chapter_open(world: &World, player: Entity, activity: ActivityId, open_day: u32) -> bool {
    let now = world.resource::<WallClock>().now();
    let record = world
        .get::<Activities>(player)
        .and_then(|all| all.get(activity));
    let opening = record.is_some_and(|record| record.is_opening(now));

    opening
        && !is_content_closed(world, player, activity)
        && open_day <= day_index(world, player, activity)
}

/// Official closes by a server exec the day after the stay; that day stands in for it.
fn is_content_closed(world: &World, player: Entity, activity: ActivityId) -> bool {
    let record = world
        .get::<Activities>(player)
        .and_then(|all| all.get(activity));
    let data = world.resource::<GameData>().0.clone();
    let stay = data.activity().bounce_conjuring.stay_days(activity.0);
    let past_stay = stay != 0 && day_index(world, player, activity) > stay;

    record.is_none_or(|record| record.content_closed || !record.is_open()) || past_stay
}

/// Official `toClient`: every chapter row with its open time and best, the content close.
fn detail(world: &World, player: Entity, activity: ActivityId) -> Option<Detail> {
    let record = world.get::<Activities>(player)?.get(activity)?;
    let best_scores = read_detail::<BounceConjuringDetailBin>(world, player, activity)?.best_scores;
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().bounce_conjuring;
    let rules = *world.resource::<DailyRules>();
    let open_time = |open_day| begin_secs_by_open_day(open_day, record.begin, rules);
    let chapter_info = |chapter: &BounceConjuringChapterRow| BounceConjuringChapterInfo {
        open_time: open_time(chapter.open_day),
        chapter_id: chapter.chapter_id,
        best_score: best_scores.get(&chapter.chapter_id).copied().unwrap_or(0),
        ..BounceConjuringChapterInfo::default()
    };
    let stay = tables.stay_days(activity.0);

    Some(Detail::BounceConjuringInfo(
        BounceConjuringActivityDetailInfo {
            chapter_info_list: tables.chapters.iter().map(chapter_info).collect(),
            is_content_closed: is_content_closed(world, player, activity),
            content_close_time: open_time(stay + 1),
            ..BounceConjuringActivityDetailInfo::default()
        },
    ))
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ActivityInfoNotify;
    use open_shen_types::UnixMillis;

    use super::*;
    use crate::info::activity_info;
    use crate::testing::*;

    fn settle(harness: &mut Harness, gallery_id: u32, total_score: u32) {
        let player = harness.player;
        let settled = ChapterSettle {
            gallery_id,
            total_score,
            players: BTreeMap::from([(UID.0, BounceConjuringGallerySettleInfo::default())]),
        };
        report_score(&mut harness.world, player, gallery_id, total_score);
        gallery_settled(&mut harness.world, player, &settled);
        harness.settle();
    }

    fn shown(harness: &Harness) -> BounceConjuringActivityDetailInfo {
        let info = activity_info(&harness.world, harness.player, ActivityId(BOUNCE)).unwrap();
        match info.detail {
            Some(Detail::BounceConjuringInfo(detail)) => detail,
            other => panic!("a bounce conjuring detail, not {other:?}"),
        }
    }

    fn listed(harness: &Harness) -> Vec<u32> {
        let info = activity_info(&harness.world, harness.player, ActivityId(BOUNCE)).unwrap();
        let watchers = info.watcher_info_list.iter();
        watchers.map(|watcher| watcher.watcher_id).collect()
    }

    #[test]
    fn a_chapter_lists_its_watchers_from_its_open_day() {
        let mut harness = Harness::open(BOUNCE);
        assert_eq!(listed(&harness), [BOUNCE_SCORE_WATCHER]);

        harness.advance_to(UnixMillis(NOW.0 + 2 * DAY_MS));

        assert_eq!(
            listed(&harness),
            [BOUNCE_SCORE_WATCHER, LATE_BOUNCE_WATCHER]
        );
    }

    #[test]
    fn a_total_at_the_watchers_score_finishes_it_and_a_lower_one_does_not() {
        let mut harness = Harness::open(BOUNCE);

        settle(&mut harness, BOUNCE_GALLERY, 1599);
        assert_eq!(harness.watcher_cur(BOUNCE_SCORE_WATCHER), 0);
        settle(&mut harness, LATE_BOUNCE_GALLERY, 1700);
        assert_eq!(harness.watcher_cur(BOUNCE_SCORE_WATCHER), 0);
        settle(&mut harness, BOUNCE_GALLERY, 1600);

        assert_eq!(harness.watcher_cur(BOUNCE_SCORE_WATCHER), 1);
    }

    #[test]
    fn a_higher_total_becomes_the_chapters_best_and_says_it_is_new() {
        let mut harness = Harness::open(BOUNCE);

        settle(&mut harness, BOUNCE_GALLERY, 900);
        settle(&mut harness, BOUNCE_GALLERY, 700);

        let notifies = harness.sent_of::<BounceConjuringSettleNotify>();
        let records: Vec<(u32, u32, bool)> = notifies
            .iter()
            .map(|notify| (notify.chapter_id, notify.total_score, notify.is_new_record))
            .collect();
        assert_eq!(records, [(1, 900, true), (1, 700, false)]);
        assert!(notifies[0].settle_info_map.contains_key(&UID.0));
        let best: Vec<(u32, u32)> = shown(&harness)
            .chapter_info_list
            .iter()
            .map(|chapter| (chapter.chapter_id, chapter.best_score))
            .collect();
        assert_eq!(best, [(1, 900), (2, 0)]);
    }

    #[test]
    fn a_watcher_added_after_the_best_takes_it_at_once() {
        let mut harness = Harness::open(BOUNCE);
        settle(&mut harness, LATE_BOUNCE_GALLERY, 2500);
        assert_eq!(harness.watcher_cur(LATE_BOUNCE_WATCHER), 0);

        harness.advance_to(UnixMillis(NOW.0 + 2 * DAY_MS));

        assert_eq!(harness.watcher_cur(LATE_BOUNCE_WATCHER), 1);
    }

    #[test]
    fn the_detail_opens_each_chapter_by_its_day_and_closes_after_the_stay() {
        let mut harness = Harness::open(BOUNCE);

        let detail = shown(&harness);
        let opens: Vec<u32> = detail
            .chapter_info_list
            .iter()
            .map(|chapter| chapter.open_time)
            .collect();
        let day = |n: u64| ((BEGIN.0 + n * DAY_MS) / 1000) as u32;
        assert_eq!(opens, [day(0), day(2)]);
        assert_eq!(detail.content_close_time, day(10));
        assert!(!detail.is_content_closed);

        harness.advance_to(UnixMillis(BEGIN.0 + 10 * DAY_MS));

        assert!(shown(&harness).is_content_closed);
        assert!(listed(&harness).is_empty());
        assert!(!harness.sent_of::<ActivityInfoNotify>().is_empty());
    }

    #[test]
    fn a_match_needs_the_opening_activity() {
        let harness = Harness::open(BANNER);

        let checked = check_match(&harness.world, harness.player, &[1]);

        assert_eq!(checked, Err(Retcode::ACTIVITY_CLOSE));
    }

    #[test]
    fn a_match_takes_exactly_one_param() {
        let harness = Harness::open(BOUNCE);
        let check = |params: &[u32]| check_match(&harness.world, harness.player, params);

        assert_eq!(check(&[]), Err(Retcode::FAIL));
        assert_eq!(check(&[1, 1]), Err(Retcode::FAIL));
    }

    #[test]
    fn a_match_waits_for_its_chapter_to_open() {
        let mut harness = Harness::open(BOUNCE);
        let check =
            |harness: &Harness, chapter| check_match(&harness.world, harness.player, &[chapter]);
        assert_eq!(check(&harness, 1), Ok(()));
        assert_eq!(check(&harness, 2), Err(Retcode::FAIL));

        harness.advance_to(UnixMillis(NOW.0 + 2 * DAY_MS));

        assert_eq!(check(&harness, 2), Ok(()));
    }

    #[test]
    fn a_match_on_an_unknown_chapter_counts_it_open_until_the_content_closes() {
        let mut harness = Harness::open(BOUNCE);
        assert_eq!(check_match(&harness.world, harness.player, &[99]), Ok(()));

        harness.advance_to(UnixMillis(BEGIN.0 + 10 * DAY_MS));

        let checked = check_match(&harness.world, harness.player, &[99]);
        assert_eq!(checked, Err(Retcode::FAIL));
    }

    #[test]
    fn a_settle_without_an_opening_activity_keeps_no_best() {
        let mut harness = Harness::open(BANNER);

        settle(&mut harness, BOUNCE_GALLERY, 2000);

        assert!(harness.sent_of::<BounceConjuringSettleNotify>().is_empty());
    }
}
