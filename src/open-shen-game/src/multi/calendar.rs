//! Multi's region calendar in the game: each kind's entries handed to the feature that owns it.

use std::future::Future;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use open_shen_common::proto::CalendarEntryBin;
#[cfg(feature = "feature-activity")]
use open_shen_ecs::prelude::{GameData, WallClock};
use open_shen_ecs::prelude::{Resource, World};
#[cfg(feature = "feature-activity")]
use open_shen_feature_activity::activities::ley_line::season_entries;
#[cfg(feature = "feature-activity")]
use open_shen_feature_activity::{ActivityCalendar, RawActivityEntry, apply_calendar};
#[cfg(feature = "feature-gacha")]
use open_shen_feature_gacha::{BannerWindows, RawBannerEntry, apply_banner_windows};
#[cfg(feature = "feature-shop")]
use open_shen_feature_shop::{BattlePassWindows, RawSeasonEntry, apply_battle_pass_windows};
#[cfg(feature = "feature-activity")]
use open_shen_player_core::basic::daily::DailyRules;
use open_shen_transport::catalogue::multi;
use open_shen_transport::multi::PartitionMap;
use open_shen_transport::proto::{GetGlobalActivityReq, GetGlobalActivityRsp};
use open_shen_transport::{Broker, Context};
use open_shen_types::{Retcode, UnixMillis};
use tokio_util::sync::CancellationToken;
use tracing::{debug, warn};

use super::ServerCalls;
use crate::runtime::defer;

/// Multi's `CalendarKind` codes, pinned to multi's enum by a test.
#[cfg(feature = "feature-activity")]
const ACTIVITY_KIND: u32 = 1;
#[cfg(feature = "feature-gacha")]
const GACHA_BANNER_KIND: u32 = 2;
#[cfg(feature = "feature-shop")]
const BATTLE_PASS_SEASON_KIND: u32 = 3;

const RETRY_PAUSE: Duration = Duration::from_secs(1);
const RETRY_PAUSE_CAP: Duration = Duration::from_secs(60);

/// The world's fetch in flight, which the next `refresh` cancels so retries never pile up.
#[derive(Resource)]
struct CalendarFetch(CancellationToken);

/// The revision this world last applied.
#[derive(Resource)]
struct AppliedRevision(u64);

/// The newest calendar this game fetched, which a new world applies before its first login burst.
#[derive(Resource, Clone, Default)]
pub struct LatestCalendar(Arc<Mutex<Option<Calendar>>>);

impl LatestCalendar {
    /// Keeps `calendar` unless the one held is newer.
    pub(crate) fn offer(&self, calendar: &Calendar) {
        let mut latest = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if latest
            .as_ref()
            .is_none_or(|held| held.revision < calendar.revision)
        {
            *latest = Some(calendar.clone());
        }
    }

    fn newer_than(&self, revision: Option<u64>) -> Option<Calendar> {
        let latest = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let latest = latest.as_ref()?;

        revision
            .is_none_or(|held| held < latest.revision)
            .then(|| latest.clone())
    }
}

/// The calendar at one revision, as read from multi.
#[derive(Clone, Debug)]
pub(crate) struct Calendar {
    pub(crate) revision: u64,
    #[cfg(feature = "feature-activity")]
    pub(crate) activities: Vec<RawActivityEntry>,
    #[cfg(feature = "feature-gacha")]
    pub(crate) banners: Vec<RawBannerEntry>,
    #[cfg(feature = "feature-shop")]
    pub(crate) seasons: Vec<RawSeasonEntry>,
}

/// Picks out each built-in owner's kind as that feature reads it, dropping other kinds.
pub(crate) fn split(rsp: GetGlobalActivityRsp) -> Calendar {
    let mut calendar = Calendar {
        revision: rsp.revision,
        #[cfg(feature = "feature-activity")]
        activities: Vec::new(),
        #[cfg(feature = "feature-gacha")]
        banners: Vec::new(),
        #[cfg(feature = "feature-shop")]
        seasons: Vec::new(),
    };

    for entry in rsp.entries {
        match entry.kind {
            #[cfg(feature = "feature-activity")]
            ACTIVITY_KIND => calendar.activities.push(raw_activity(entry)),
            #[cfg(feature = "feature-gacha")]
            GACHA_BANNER_KIND => calendar.banners.push(raw_banner(entry)),
            #[cfg(feature = "feature-shop")]
            BATTLE_PASS_SEASON_KIND => calendar.seasons.push(raw_season(entry)),
            _ => {}
        }
    }

    calendar
}

#[cfg(feature = "feature-activity")]
fn raw_activity(entry: CalendarEntryBin) -> RawActivityEntry {
    let conditions = entry.conditions.into_iter();
    RawActivityEntry {
        id: entry.id,
        ref_id: entry.ref_id,
        begin: UnixMillis(entry.begin_ms),
        end: UnixMillis(entry.end_ms),
        conditions: conditions.map(|cond| (cond.kind, cond.params)).collect(),
        payload: entry.payload,
    }
}

#[cfg(feature = "feature-gacha")]
fn raw_banner(entry: CalendarEntryBin) -> RawBannerEntry {
    let conditions = entry.conditions.into_iter();
    RawBannerEntry {
        id: entry.id,
        ref_id: entry.ref_id,
        begin: UnixMillis(entry.begin_ms),
        end: UnixMillis(entry.end_ms),
        conditions: conditions.map(|cond| (cond.kind, cond.params)).collect(),
        payload: entry.payload,
    }
}

#[cfg(feature = "feature-shop")]
fn raw_season(entry: CalendarEntryBin) -> RawSeasonEntry {
    let conditions = entry.conditions.into_iter();
    RawSeasonEntry {
        id: entry.id,
        ref_id: entry.ref_id,
        begin: UnixMillis(entry.begin_ms),
        end: UnixMillis(entry.end_ms),
        conditions: conditions.map(|cond| (cond.kind, cond.params)).collect(),
        payload: entry.payload,
    }
}

/// The calendar from multi's region partition, with a refusal coming back as its retcode's text.
pub(crate) async fn fetch(broker: &Broker, context: &Context) -> Result<Calendar, String> {
    let route = broker.route_part(&multi::ACTIVITY_GLOBAL_GET, PartitionMap::REGION.0);
    let request = GetGlobalActivityReq::default();
    let rsp = broker.request(&route, &request, context).await;
    let rsp = rsp.map_err(|error| error.to_string())?;
    if rsp.retcode != Retcode::SUCC.0 {
        return Err(format!("multi answered retcode {}", rsp.retcode));
    }

    Ok(split(rsp))
}

/// A world without an owner's plugin holds none of its windows and skips that kind.
pub(crate) fn apply(world: &mut World, calendar: Calendar) {
    let held = world
        .get_resource::<AppliedRevision>()
        .map(|applied| applied.0);
    let revision = held.map_or(calendar.revision, |held| held.max(calendar.revision));
    world.insert_resource(AppliedRevision(revision));

    #[cfg(feature = "feature-activity")]
    if world.contains_resource::<ActivityCalendar>() {
        let activities = with_table_seasons(world, calendar.activities);
        apply_calendar(world, calendar.revision, activities);
    }
    #[cfg(feature = "feature-gacha")]
    if world.contains_resource::<BannerWindows>() {
        apply_banner_windows(world, calendar.revision, calendar.banners);
    }
    #[cfg(feature = "feature-shop")]
    if world.contains_resource::<BattlePassWindows>() {
        apply_battle_pass_windows(world, calendar.revision, calendar.seasons);
    }
}

/// Stygian Onslaught's seasons carry their windows in the client table, so none needs an entry.
#[cfg(feature = "feature-activity")]
fn with_table_seasons(world: &World, mut entries: Vec<RawActivityEntry>) -> Vec<RawActivityEntry> {
    let tables = &world.resource::<GameData>().0.activity().ley_line;
    let zone = world.resource::<DailyRules>().timezone;
    let now = world.resource::<WallClock>().now();
    let seasons = season_entries(tables, zone, now, &entries);
    entries.extend(seasons);

    entries
}

/// `fetch` again after pauses doubling from 1 s to 60 s, or `None` once `stop` resolves first.
///
/// A calendar older than `min_revision` came from a peer that missed the change, so it is retried.
pub(crate) async fn fetch_retrying(
    broker: &Broker,
    context: &Context,
    min_revision: u64,
    stop: impl Future<Output = ()>,
) -> Option<Calendar> {
    tokio::pin!(stop);
    let mut failures: u32 = 0;
    let mut pause = RETRY_PAUSE;
    loop {
        let error = match fetch(broker, context).await {
            Ok(calendar) if calendar.revision >= min_revision => return Some(calendar),
            Ok(stale) => format!(
                "revision {} answered, behind {min_revision}",
                stale.revision
            ),
            Err(error) => error,
        };

        failures += 1;
        if failures.is_power_of_two() {
            warn!("calendar not fetched ({failures} tries so far), again in {pause:?}: {error}");
        } else {
            debug!("calendar not fetched, try {failures}: {error}");
        }

        tokio::select! {
            () = tokio::time::sleep(pause) => {}
            () = &mut stop => return None,
        }

        pause = (pause * 2).min(RETRY_PAUSE_CAP);
    }
}

/// This world's calendar, fetched off its task until it lands, a stop or the next `refresh`.
pub(crate) fn refresh(world: &mut World) {
    // Test worlds built without a world task have no `ServerCalls`.
    let Some(calls) = world.get_resource::<ServerCalls>().cloned() else {
        return;
    };

    let applied = world
        .get_resource::<AppliedRevision>()
        .map(|applied| applied.0);
    let latest = world.get_resource::<LatestCalendar>();
    if let Some(latest) = latest.and_then(|latest| latest.newer_than(applied)) {
        apply(world, latest);
    }

    let superseded = CancellationToken::new();
    if let Some(CalendarFetch(earlier)) = world.remove_resource::<CalendarFetch>() {
        earlier.cancel();
    }

    world.insert_resource(CalendarFetch(superseded.clone()));

    // Deferred for the env: shutdown waits on this task, so it must end on the game's stop.
    defer(world, move |cx| {
        let stopping = cx.env().login.stopping().clone();
        let (broker, handle) = (calls.broker.clone(), calls.world.clone());
        let fetched = async move {
            let context = Context::for_player(handle.key().owner);
            let stop = async {
                tokio::select! {
                    () = handle.finished() => {}
                    () = stopping.cancelled() => {}
                    () = superseded.cancelled() => {}
                }
            };

            fetch_retrying(&broker, &context, 0, stop).await
        };

        calls.spawn_then(fetched, |cx, fetched| {
            if let Some(calendar) = fetched {
                cx.env().calendar.offer(&calendar);
                apply(cx.world, calendar);
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use std::future::pending;

    #[cfg(any(feature = "feature-activity", feature = "feature-gacha"))]
    use open_shen_common::proto::EntryConditionBin;
    use open_shen_transport::{Delivery, QueueGroup, Request, Service, ServiceKind};
    use tokio::time::Instant;

    use super::*;
    use crate::config::LoginSaveConfig;
    use crate::runtime::RuntimeConfig;
    use crate::runtime::testing::{big, empty_registry, env_on, game_broker, until};

    type Fetch = Request<GetGlobalActivityReq, GetGlobalActivityRsp>;

    /// Longer than the longest pause, so a fetcher that died fails the test instead of hanging it.
    async fn next_fetch(
        fetches: &mut Service<GetGlobalActivityReq, GetGlobalActivityRsp>,
    ) -> Fetch {
        let next = tokio::time::timeout(Duration::from_secs(120), fetches.next());
        next.await.expect("no fetch").unwrap()
    }

    fn answered(retcode: Retcode, revision: u64) -> GetGlobalActivityRsp {
        GetGlobalActivityRsp {
            retcode: retcode.0,
            revision,
            ..GetGlobalActivityRsp::default()
        }
    }

    fn entry(kind: u32, id: u32) -> CalendarEntryBin {
        CalendarEntryBin {
            kind,
            id,
            ref_id: id + 1000,
            begin_ms: 100,
            end_ms: 200,
            ..CalendarEntryBin::default()
        }
    }

    #[cfg(feature = "feature-gacha")]
    #[test]
    fn the_game_glue_hands_each_calendar_kind_to_its_owner() {
        let mut banner = entry(GACHA_BANNER_KIND, 7);
        banner.conditions = vec![EntryConditionBin {
            kind: 3,
            params: vec![20],
            ..EntryConditionBin::default()
        }];

        banner.payload = vec![8, 1];
        let rsp = GetGlobalActivityRsp {
            revision: 4,
            entries: vec![entry(1, 5), banner, entry(3, 9)],
            ..GetGlobalActivityRsp::default()
        };

        let calendar = split(rsp);

        let expected = RawBannerEntry {
            id: 7,
            ref_id: 1007,
            begin: UnixMillis(100),
            end: UnixMillis(200),
            conditions: vec![(3, vec![20])],
            payload: vec![8, 1],
        };

        assert_eq!(calendar.revision, 4);
        assert_eq!(calendar.banners, [expected]);
    }

    #[cfg(feature = "feature-activity")]
    #[test]
    fn the_activity_kind_matches_multi_s_calendar_kind() {
        let multi = include_str!("../../../open-shen-multi/src/activity/calendar.rs");

        assert!(multi.contains(&format!("Activity = {ACTIVITY_KIND},")));
    }

    #[cfg(feature = "feature-activity")]
    #[test]
    fn activity_entries_go_to_the_activity_crate() {
        let mut activity = entry(ACTIVITY_KIND, 5072);
        activity.conditions = vec![EntryConditionBin {
            kind: 14,
            params: vec![40],
            ..EntryConditionBin::default()
        }];

        let rsp = GetGlobalActivityRsp {
            revision: 4,
            entries: vec![activity, entry(2, 7), entry(3, 9)],
            ..GetGlobalActivityRsp::default()
        };

        let calendar = split(rsp);

        let expected = RawActivityEntry {
            id: 5072,
            ref_id: 6072,
            begin: UnixMillis(100),
            end: UnixMillis(200),
            conditions: vec![(14, vec![40])],
            payload: Vec::new(),
        };

        assert_eq!(calendar.activities, [expected]);
    }

    #[cfg(feature = "feature-gacha")]
    #[test]
    fn the_banner_kind_matches_multi_s_calendar_kind() {
        let multi = include_str!("../../../open-shen-multi/src/activity/calendar.rs");

        assert!(multi.contains(&format!("GachaBanner = {GACHA_BANNER_KIND},")));
    }

    #[cfg(feature = "feature-shop")]
    #[test]
    fn the_season_kind_matches_multi_s_calendar_kind() {
        let multi = include_str!("../../../open-shen-multi/src/activity/calendar.rs");

        assert!(multi.contains(&format!("BattlePassSeason = {BATTLE_PASS_SEASON_KIND},")));
    }

    #[cfg(feature = "feature-shop")]
    #[test]
    fn battle_pass_season_entries_go_to_the_shop() {
        let rsp = GetGlobalActivityRsp {
            revision: 4,
            entries: vec![entry(1, 5), entry(BATTLE_PASS_SEASON_KIND, 9)],
            ..GetGlobalActivityRsp::default()
        };

        let calendar = split(rsp);

        let seasons: Vec<_> = calendar
            .seasons
            .iter()
            .map(|season| (season.id, season.ref_id))
            .collect();
        assert_eq!(seasons, [(9, 1009)]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_failed_calendar_fetch_is_retried_after_pauses_doubling_up_to_a_minute() {
        let (_bus, broker) = game_broker();
        let route = broker.route_part(&multi::ACTIVITY_GLOBAL_GET, PartitionMap::REGION.0);
        let group = Delivery::Queue(QueueGroup::service(ServiceKind::Multi));
        let mut fetches = broker.serve(&route, group).await.unwrap();
        let fetcher = broker.clone();
        let retrying = tokio::spawn(async move {
            fetch_retrying(&fetcher, &Context::default(), 0, pending()).await
        });

        let mut gaps = Vec::new();
        let mut last: Option<Instant> = None;
        for _ in 0..8 {
            let fetch = next_fetch(&mut fetches).await;
            if let Some(last) = last {
                gaps.push(last.elapsed().as_secs());
            }

            last = Some(Instant::now());
            fetch.reply(&answered(Retcode::FAIL, 0)).await.unwrap();
        }

        let fetch = next_fetch(&mut fetches).await;
        gaps.push(last.unwrap().elapsed().as_secs());
        fetch.reply(&answered(Retcode::SUCC, 6)).await.unwrap();

        assert_eq!(gaps, [1, 2, 4, 8, 16, 32, 60, 60]);
        assert_eq!(
            retrying.await.unwrap().map(|calendar| calendar.revision),
            Some(6)
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_calendar_behind_the_notice_s_revision_is_fetched_again() {
        let (_bus, broker) = game_broker();
        let route = broker.route_part(&multi::ACTIVITY_GLOBAL_GET, PartitionMap::REGION.0);
        let group = Delivery::Queue(QueueGroup::service(ServiceKind::Multi));
        let mut fetches = broker.serve(&route, group).await.unwrap();
        let fetcher = broker.clone();
        let retrying = tokio::spawn(async move {
            fetch_retrying(&fetcher, &Context::default(), 6, pending()).await
        });

        for revision in [4, 5, 7] {
            let fetch = next_fetch(&mut fetches).await;
            fetch
                .reply(&answered(Retcode::SUCC, revision))
                .await
                .unwrap();
        }

        assert_eq!(revision_of(retrying.await.unwrap()), Some(7));
    }

    #[tokio::test(start_paused = true)]
    async fn a_calendar_retry_ends_once_its_stop_resolves() {
        let (_bus, broker) = game_broker();
        let route = broker.route_part(&multi::ACTIVITY_GLOBAL_GET, PartitionMap::REGION.0);
        let group = Delivery::Queue(QueueGroup::service(ServiceKind::Multi));
        let mut fetches = broker.serve(&route, group).await.unwrap();
        let (fetcher, stop) = (broker.clone(), CancellationToken::new());
        let stopped = stop.clone();
        let retrying = tokio::spawn(async move {
            fetch_retrying(&fetcher, &Context::default(), 0, stopped.cancelled()).await
        });

        let fetch = next_fetch(&mut fetches).await;
        fetch.reply(&answered(Retcode::FAIL, 0)).await.unwrap();
        stop.cancel();

        assert!(retrying.await.unwrap().is_none());
        let again = tokio::time::timeout(Duration::from_secs(120), fetches.next()).await;
        assert!(again.is_err(), "fetched again after the stop");
    }

    #[tokio::test(start_paused = true)]
    async fn a_refresh_ends_the_world_s_earlier_calendar_retries() {
        let (_bus, broker) = game_broker();
        let route = broker.route_part(&multi::ACTIVITY_GLOBAL_GET, PartitionMap::REGION.0);
        let group = Delivery::Queue(QueueGroup::service(ServiceKind::Multi));
        let mut fetches = broker.serve(&route, group).await.unwrap();
        let config = (RuntimeConfig::default(), LoginSaveConfig::default());
        let (env, _saves) = env_on(empty_registry(), config.0, broker, config.1);
        let world = env.directory.get_or_start(big(7), &env);

        world.run(|cx| refresh(cx.world)).await.unwrap();
        let fetch = next_fetch(&mut fetches).await;
        fetch.reply(&answered(Retcode::FAIL, 0)).await.unwrap();
        world.run(|cx| refresh(cx.world)).await.unwrap();
        let fetch = next_fetch(&mut fetches).await;
        fetch.reply(&answered(Retcode::FAIL, 0)).await.unwrap();
        let refreshed = Instant::now();

        let mut after = Vec::new();
        for _ in 0..3 {
            let fetch = next_fetch(&mut fetches).await;
            after.push(refreshed.elapsed().as_secs());
            fetch.reply(&answered(Retcode::FAIL, 0)).await.unwrap();
        }

        assert_eq!(after, [1, 3, 7]);
    }

    fn revision_of(calendar: Option<Calendar>) -> Option<u64> {
        calendar.map(|calendar| calendar.revision)
    }

    #[test]
    fn the_game_s_calendar_keeps_the_newest_revision() {
        let latest = LatestCalendar::default();
        let none_yet = revision_of(latest.newer_than(None));

        latest.offer(&split(answered(Retcode::SUCC, 6)));
        latest.offer(&split(answered(Retcode::SUCC, 4)));

        assert_eq!(none_yet, None);
        assert_eq!(revision_of(latest.newer_than(None)), Some(6));
        assert_eq!(revision_of(latest.newer_than(Some(5))), Some(6));
        assert_eq!(revision_of(latest.newer_than(Some(6))), None);
    }

    #[tokio::test(start_paused = true)]
    async fn a_new_world_applies_the_game_s_calendar_before_its_own_fetch_lands() {
        let (_bus, broker) = game_broker();
        let route = broker.route_part(&multi::ACTIVITY_GLOBAL_GET, PartitionMap::REGION.0);
        let group = Delivery::Queue(QueueGroup::service(ServiceKind::Multi));
        let _fetches = broker.serve(&route, group).await.unwrap();
        let config = (RuntimeConfig::default(), LoginSaveConfig::default());
        let (env, _saves) = env_on(empty_registry(), config.0, broker, config.1);
        env.calendar.offer(&split(answered(Retcode::SUCC, 6)));
        let world = env.directory.get_or_start(big(7), &env);

        let applied = world
            .run(|cx| {
                refresh(cx.world);
                cx.world
                    .get_resource::<AppliedRevision>()
                    .map(|applied| applied.0)
            })
            .await
            .unwrap();

        assert_eq!(applied, Some(6));
    }

    #[tokio::test(start_paused = true)]
    async fn a_world_s_landed_fetch_becomes_the_game_s_calendar() {
        let (_bus, broker) = game_broker();
        let route = broker.route_part(&multi::ACTIVITY_GLOBAL_GET, PartitionMap::REGION.0);
        let group = Delivery::Queue(QueueGroup::service(ServiceKind::Multi));
        let mut fetches = broker.serve(&route, group).await.unwrap();
        let config = (RuntimeConfig::default(), LoginSaveConfig::default());
        let (env, _saves) = env_on(empty_registry(), config.0, broker, config.1);
        let world = env.directory.get_or_start(big(7), &env);

        world.run(|cx| refresh(cx.world)).await.unwrap();
        let fetch = next_fetch(&mut fetches).await;
        fetch.reply(&answered(Retcode::SUCC, 9)).await.unwrap();
        until(|| env.calendar.newer_than(Some(8)).is_some()).await;
        let applied = world.run(|cx| {
            cx.world
                .get_resource::<AppliedRevision>()
                .map(|applied| applied.0)
        });

        let applied = applied.await.unwrap();

        assert_eq!(applied, Some(9));
    }
}
