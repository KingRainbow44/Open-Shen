use std::collections::BTreeSet;
use std::sync::PoisonError;

use open_shen_common::proto::CalendarEntryBin;
use open_shen_resources::{GachaTables, LoadError, PackDir, ResourcesConfig};
use open_shen_transport::catalogue::game;
use open_shen_transport::proto::{
    ActivityChangedNotify, GetGlobalActivityRsp, RemoveCalendarEntriesReq,
    RemoveCalendarEntriesRsp, SetCalendarEntriesReq, SetCalendarEntriesRsp,
};
use open_shen_transport::{Broker, Context};
use tokio::sync::{Mutex, MutexGuard};
use tokio::time::{Duration, Instant};
use tracing::{debug, error, warn};

use super::calendar;
use crate::lease::Owned;
use crate::metrics;
use crate::proto::CalendarBin;
use crate::service::Fail;
use crate::store::blobs::{BlobKind, BlobStore, StoreError, Versioned};

type Held = Option<Cached>;

struct Cached {
    calendar: Versioned<CalendarBin>,
    reload_at: Instant,
}

impl Cached {
    fn new(calendar: Versioned<CalendarBin>) -> Self {
        Self { calendar, reload_at: Instant::now() + RELOAD_AFTER }
    }
}

/// Read again after this, in case a peer's `activity.changed` never reached us.
const RELOAD_AFTER: Duration = Duration::from_secs(60);

/// After a failed reload, the cached copy is served this long before the next try.
const RELOAD_RETRY: Duration = Duration::from_secs(5);

/// Saves tried before a change gives up on peers writing at the same time.
const MAX_SAVES: usize = 3;

/// This multi's copy of the region calendar: the stored operator entries, loaded on first use.
pub(crate) struct ActivityService {
    broker: Broker,
    store: BlobStore,
    calendar: Mutex<Held>,
    /// The pack's banner row ids, read again when an entry names one we don't know.
    banners: std::sync::Mutex<BTreeSet<u32>>,
    resources: ResourcesConfig,
    /// Rebuilt from the pack at start, never stored. An operator entry with its kind and id wins.
    pack: Vec<CalendarEntryBin>,
}

impl ActivityService {
    pub(crate) fn new(
        broker: Broker,
        banners: BTreeSet<u32>,
        pack: Vec<CalendarEntryBin>,
        owned: Owned,
        resources: ResourcesConfig,
    ) -> Self {
        Self {
            store: BlobStore::new(broker.clone(), owned),
            broker,
            calendar: Mutex::new(None),
            banners: std::sync::Mutex::new(banners),
            resources,
            pack,
        }
    }

    pub(crate) async fn get(&self) -> Result<GetGlobalActivityRsp, Fail> {
        let held = self.lock().await?;
        let calendar = &loaded(&held).value;

        Ok(GetGlobalActivityRsp {
            revision: calendar.revision,
            entries: calendar::merged(&self.pack, &calendar.entries),
            ..GetGlobalActivityRsp::default()
        })
    }

    pub(crate) async fn set(
        &self,
        request: SetCalendarEntriesReq,
    ) -> Result<SetCalendarEntriesRsp, Fail> {
        let banners = self.banners_for(&request.entries).await;
        let edit = |calendar: &mut CalendarBin| {
            calendar::set(calendar, request.entries.clone(), &banners)
                .map_err(|error| Fail::bad_request(error.to_string()))
        };
        let revision = self.change(edit).await?;

        Ok(SetCalendarEntriesRsp { revision, ..SetCalendarEntriesRsp::default() })
    }

    pub(crate) async fn remove(
        &self,
        request: RemoveCalendarEntriesReq,
    ) -> Result<RemoveCalendarEntriesRsp, Fail> {
        let edit = |calendar: &mut CalendarBin| {
            calendar::remove(calendar, &request.keys);
            Ok(())
        };
        let revision = self.change(edit).await?;

        Ok(RemoveCalendarEntriesRsp { revision, ..RemoveCalendarEntriesRsp::default() })
    }

    /// The known banner row ids, read from the pack again first if `entries` name another.
    async fn banners_for(&self, entries: &[CalendarEntryBin]) -> BTreeSet<u32> {
        let known = self.known_banners().clone();
        if !entries
            .iter()
            .any(|entry| calendar::names_unknown_banner(entry, &known))
        {
            return known;
        }

        let resources = self.resources.clone();
        let read = tokio::task::spawn_blocking(move || read_banner_ids(&resources)).await;
        match read.unwrap_or_else(|error| Err(error.to_string())) {
            Ok(read) => {
                *self.known_banners() = read.clone();
                read
            }
            Err(error) => {
                warn!("banner rows not read again: {error}");
                known
            }
        }
    }

    fn known_banners(&self) -> std::sync::MutexGuard<'_, BTreeSet<u32>> {
        self.banners.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Forgets the copy once a peer stored a newer revision; the next call reloads it.
    pub(crate) async fn changed(&self, revision: u64) {
        let mut held = self.calendar.lock().await;
        if held
            .as_ref()
            .is_some_and(|cached| cached.calendar.value.revision < revision)
        {
            debug!("calendar revision {revision} stored elsewhere, dropping ours");
            *held = None;
        }
    }

    /// Write-through: the cache takes the edit once stored.
    ///
    /// A peer's save first reloads and edits again. A maybe-stored save is announced too.
    async fn change(
        &self,
        edit: impl Fn(&mut CalendarBin) -> Result<(), Fail>,
    ) -> Result<u64, Fail> {
        let mut saves = 0;
        loop {
            let mut held = self.lock().await?;
            let mut changed = loaded(&held).clone();
            edit(&mut changed.value)?;
            if changed.value.revision == loaded(&held).value.revision {
                return Ok(changed.value.revision);
            }

            saves += 1;
            let saved = self
                .store
                .save(BlobKind::Calendar, 0, 0, &mut changed)
                .await;
            match saved {
                Ok(()) => {
                    let revision = changed.value.revision;
                    *held = Some(Cached::new(changed));
                    metrics::calendar_revision(revision);
                    self.announce(revision).await;

                    return Ok(revision);
                }
                Err(error @ StoreError::Stale { .. }) if saves < MAX_SAVES => {
                    debug!("calendar saved by a peer first, editing again: {error}");
                    *held = None;
                }
                Err(error) => {
                    let maybe_stored = matches!(error, StoreError::Broker(_));
                    let fail = save_failure(&mut held, error);
                    if maybe_stored {
                        self.announce(changed.value.revision).await;
                    }

                    return Err(fail);
                }
            }
        }
    }

    /// A failed first load fails the call; a failed reload keeps serving the copy held.
    async fn lock(&self) -> Result<MutexGuard<'_, Held>, Fail> {
        let mut held = self.calendar.lock().await;
        let now = Instant::now();
        if held.as_ref().is_some_and(|cached| now < cached.reload_at) {
            return Ok(held);
        }

        let loaded: Result<Versioned<CalendarBin>, _> =
            self.store.load(BlobKind::Calendar, 0, 0).await;
        match (loaded, held.as_mut()) {
            (Ok(calendar), _) => {
                metrics::calendar_revision(calendar.value.revision);
                *held = Some(Cached::new(calendar));
            }
            (Err(error), Some(cached)) => {
                warn!(
                    "calendar not reloaded, serving revision {}: {error}",
                    cached.calendar.value.revision
                );
                cached.reload_at = now + RELOAD_RETRY;
            }
            (Err(error), None) => return Err(error.into()),
        }

        Ok(held)
    }

    async fn announce(&self, revision: u64) {
        let notify = ActivityChangedNotify { revision, ..ActivityChangedNotify::default() };
        let route = self.broker.topic(&game::ACTIVITY_CHANGED);
        let context = Context::default();
        if let Err(error) = self.broker.publish(&route, &notify, &context).await {
            warn!("calendar revision {revision} stored but the games were not told: {error}");
        }
    }
}

fn read_banner_ids(resources: &ResourcesConfig) -> Result<BTreeSet<u32>, String> {
    let pack = PackDir::open(resources).map_err(|error| error.to_string())?;
    let tables = GachaTables::load(&pack).map_err(|errors| LoadError(errors).to_string())?;
    // A missing schedule file loads empty, which would forget every row we knew.
    if tables.banners.is_empty() {
        return Err("the banner schedule has no rows".to_owned());
    }

    Ok(tables.banners.iter().map(|row| row.id).collect())
}

fn loaded(held: &Held) -> &Versioned<CalendarBin> {
    let cached = held
        .as_ref()
        .expect("the calendar is loaded under its lock");

    &cached.calendar
}

/// A stale save means peers kept winning, and a lost reply may have stored it, so either evicts.
fn save_failure(held: &mut Held, error: StoreError) -> Fail {
    match error {
        StoreError::Stale { .. } | StoreError::Broker(_) => {
            error!("evicting the calendar: {error}");
            *held = None;
            error.into()
        }
        StoreError::TooLarge { .. } => Fail::bad_request(error.to_string()),
        error => error.into(),
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::time::Duration;
    use std::{fs, process};

    use open_shen_protobuf::Message;
    use open_shen_transport::multi::PartitionMap;
    use open_shen_transport::proto::CalendarKeyBin;
    use open_shen_transport::{Delivery, FailStatus, ServiceKind};

    use super::*;
    use crate::mail::fake::{Fixture, broker};
    use crate::store::blobs::SAVE_TRIES;

    const CALENDAR_ROW: (u32, u32, u32) = (6, 0, 0);

    fn service(fixture: &Fixture) -> ActivityService {
        with_pack(fixture, Vec::new())
    }

    fn with_pack(fixture: &Fixture, pack: Vec<CalendarEntryBin>) -> ActivityService {
        copy(fixture, 2, pack)
    }

    /// The service as multi `id` runs it.
    fn copy(fixture: &Fixture, id: u32, pack: Vec<CalendarEntryBin>) -> ActivityService {
        over_pack(fixture, id, pack, PathBuf::new())
    }

    fn over_pack(
        fixture: &Fixture,
        id: u32,
        pack: Vec<CalendarEntryBin>,
        path: PathBuf,
    ) -> ActivityService {
        let banners = BTreeSet::from([5072]);
        let multi = broker(&fixture.bus, ServiceKind::Multi, id);
        let owned = Owned::every(PartitionMap::ALL_IN_ONE);
        ActivityService::new(multi, banners, pack, owned, ResourcesConfig { path })
    }

    /// A pack folder holding only banner rows `ids`.
    fn banner_pack(name: &str, ids: &[u32]) -> PathBuf {
        let root = std::env::temp_dir().join(format!("open-shen-multi-{}-{name}", process::id()));
        fs::create_dir_all(root.join("Server")).unwrap();
        let manifest = "[pack]\nformat = 2\nformat_minor = 0\nclient_version = \"7.2.0\"\n\
            built_at = \"2026-11-16T00:00:00Z\"\nbuilder = \"test\"\n";
        fs::write(root.join("pack.toml"), manifest).unwrap();
        let rows: Vec<String> = ids
            .iter()
            .map(|id| {
                format!(
                    r#"{{"id": {id}, "gachaType": "GACHA_TYPE_STANDARD", "gachaSortId": 1,
                    "costItemId": 224, "costItemNum": 1, "gachaPoolId": 1, "gachaProbRuleId": 1,
                    "gachaUpConfig": [], "gachaRuleConfig": [], "displayUp4ItemList": [],
                    "gachaPrefabPath": "", "gachaPreviewPrefabPath": "", "titleTextmap": "",
                    "gachaRecordUrl": "", "gachaProbUrl": ""}}"#
                )
            })
            .collect();
        let schedule = format!("[{}]", rows.join(","));
        fs::write(root.join("Server/GachaScheduleConfig.json"), schedule).unwrap();

        root
    }

    fn calendar_entry(kind: u32, id: u32) -> CalendarEntryBin {
        CalendarEntryBin {
            kind,
            id,
            ref_id: 5072,
            begin_ms: 1000,
            end_ms: 2000,
            ..CalendarEntryBin::default()
        }
    }

    fn set_request(kind: u32, id: u32) -> SetCalendarEntriesReq {
        SetCalendarEntriesReq {
            entries: vec![calendar_entry(kind, id)],
            ..SetCalendarEntriesReq::default()
        }
    }

    fn stored_calendar(fixture: &Fixture) -> CalendarBin {
        CalendarBin::decode(&fixture.db().rows[&CALENDAR_ROW].1).unwrap()
    }

    #[tokio::test(start_paused = true)]
    async fn a_set_is_stored_announced_and_served_after_a_restart() {
        let fixture = Fixture::new().await;
        let game = broker(&fixture.bus, ServiceKind::Game, 4);
        let route = game.topic(&game::ACTIVITY_CHANGED);
        let mut changed = game.subscribe(&route, Delivery::Fanout).await.unwrap();
        let activity = service(&fixture);

        let set = activity.set(set_request(1, 10)).await.unwrap();
        assert_eq!(set.revision, 1);
        assert_eq!(stored_calendar(&fixture).entries[0].id, 10);
        assert_eq!(changed.next().await.unwrap().message.revision, 1);

        let remove = RemoveCalendarEntriesReq {
            keys: vec![CalendarKeyBin { kind: 1, id: 10, ..CalendarKeyBin::default() }],
            ..RemoveCalendarEntriesReq::default()
        };
        assert_eq!(activity.remove(remove.clone()).await.unwrap().revision, 2);
        assert_eq!(changed.next().await.unwrap().message.revision, 2);
        assert_eq!(activity.remove(remove).await.unwrap().revision, 2);
        let quiet = tokio::time::timeout(Duration::from_secs(1), changed.next());
        assert!(
            quiet.await.is_err(),
            "a remove that changes nothing is not announced"
        );

        activity.set(set_request(2, 20)).await.unwrap();
        let restarted = service(&fixture).get().await.unwrap();
        assert_eq!(restarted.revision, 3);
        assert_eq!(restarted.entries.len(), 1);
        assert_eq!(restarted.entries[0].origin, 2);
    }

    #[tokio::test(start_paused = true)]
    async fn a_banner_row_the_pack_gained_after_start_is_accepted() {
        let fixture = Fixture::new().await;
        let pack = banner_pack("gained-row", &[5072, 6000]);
        let activity = over_pack(&fixture, 2, Vec::new(), pack.clone());
        let naming = |ref_id| SetCalendarEntriesReq {
            entries: vec![CalendarEntryBin { ref_id, ..calendar_entry(2, ref_id) }],
            ..SetCalendarEntriesReq::default()
        };

        let gained = activity.set(naming(6000)).await;
        let missing = activity.set(naming(404)).await;

        fs::remove_dir_all(pack).unwrap();
        assert_eq!(gained.unwrap().revision, 1);
        assert!(missing.is_err());
    }

    #[tokio::test(start_paused = true)]
    async fn a_pack_with_no_banner_rows_keeps_the_ids_read_at_start() {
        let fixture = Fixture::new().await;
        let pack = banner_pack("no-rows", &[]);
        let activity = over_pack(&fixture, 2, Vec::new(), pack.clone());

        let unknown = SetCalendarEntriesReq {
            entries: vec![CalendarEntryBin { ref_id: 404, ..calendar_entry(2, 21) }],
            ..SetCalendarEntriesReq::default()
        };
        let refused = activity.set(unknown).await;
        let known = activity.set(set_request(2, 22)).await;

        fs::remove_dir_all(pack).unwrap();
        assert!(refused.is_err());
        assert_eq!(known.unwrap().revision, 1);
    }

    #[tokio::test(start_paused = true)]
    async fn a_failed_save_leaves_the_calendar_unchanged() {
        let fixture = Fixture::new().await;
        let activity = service(&fixture);
        activity.set(set_request(1, 10)).await.unwrap();

        fixture.db().fail_saves = 1;
        assert!(activity.set(set_request(1, 11)).await.is_err());
        let held = activity.get().await.unwrap();
        assert_eq!(held.revision, 1);
        assert_eq!(held.entries.len(), 1);
        assert_eq!(stored_calendar(&fixture).revision, 1);
    }

    #[tokio::test(start_paused = true)]
    async fn a_save_whose_reply_is_lost_is_reloaded_and_announced() {
        let fixture = Fixture::new().await;
        let game = broker(&fixture.bus, ServiceKind::Game, 4);
        let route = game.topic(&game::ACTIVITY_CHANGED);
        let mut changed = game.subscribe(&route, Delivery::Fanout).await.unwrap();
        let activity = service(&fixture);
        activity.set(set_request(1, 10)).await.unwrap();
        changed.next().await.unwrap();

        fixture.db().drop_saves = SAVE_TRIES;
        let lost = activity.set(set_request(1, 11)).await.unwrap_err();
        assert_eq!(lost.status, FailStatus::Unavailable);
        let announced = tokio::time::timeout(Duration::from_secs(1), changed.next()).await;
        assert_eq!(announced.unwrap().unwrap().message.revision, 2);
        assert_eq!(activity.get().await.unwrap().revision, 2);

        assert_eq!(activity.set(set_request(1, 12)).await.unwrap().revision, 3);
        let stored = stored_calendar(&fixture);
        assert_eq!((stored.revision, stored.entries.len()), (3, 3));
    }

    #[tokio::test(start_paused = true)]
    async fn a_bad_entry_is_a_bad_request_and_stores_nothing() {
        let fixture = Fixture::new().await;
        let activity = service(&fixture);

        let refused = activity.set(set_request(9, 10)).await.unwrap_err();
        assert_eq!(refused.status, FailStatus::BadRequest);
        assert!(!fixture.db().rows.contains_key(&CALENDAR_ROW));
        assert_eq!(activity.get().await.unwrap().revision, 0);
    }

    #[tokio::test(start_paused = true)]
    async fn an_oversized_calendar_is_a_bad_request_and_stays_cached() {
        let fixture = Fixture::new().await;
        let activity = service(&fixture);
        activity.set(set_request(1, 10)).await.unwrap();

        let mut oversized = set_request(1, 11);
        oversized.entries[0].payload = vec![0; 1 << 20];
        let refused = activity.set(oversized).await.unwrap_err();
        assert_eq!(refused.status, FailStatus::BadRequest);
        fixture.db().fail_loads = 1;
        let held = activity.get().await.unwrap();
        assert_eq!((held.revision, held.entries.len()), (1, 1));
    }

    #[tokio::test(start_paused = true)]
    async fn a_failed_load_is_retried_on_the_next_call() {
        let fixture = Fixture::new().await;
        let activity = service(&fixture);
        service(&fixture).set(set_request(1, 10)).await.unwrap();

        fixture.db().fail_loads = 1;
        assert!(activity.get().await.is_err());
        assert_eq!(activity.get().await.unwrap().revision, 1);
    }

    #[tokio::test(start_paused = true)]
    async fn a_failed_reload_keeps_serving_the_cached_calendar_until_one_lands() {
        let fixture = Fixture::new().await;
        let (activity, other) = (service(&fixture), copy(&fixture, 3, Vec::new()));
        activity.set(set_request(1, 10)).await.unwrap();
        other.set(set_request(1, 11)).await.unwrap();

        tokio::time::sleep(RELOAD_AFTER).await;
        fixture.db().fail_loads = 1;
        let cached = activity.get().await.unwrap();
        assert_eq!((cached.revision, cached.entries.len()), (1, 1));

        tokio::time::sleep(RELOAD_RETRY).await;
        let reloaded = activity.get().await.unwrap();
        assert_eq!((reloaded.revision, reloaded.entries.len()), (2, 2));
    }

    #[tokio::test(start_paused = true)]
    async fn a_peers_save_first_reloads_and_applies_the_edit_again() {
        let fixture = Fixture::new().await;
        let activity = service(&fixture);
        activity.set(set_request(1, 10)).await.unwrap();
        let other = copy(&fixture, 3, Vec::new());
        other.set(set_request(1, 11)).await.unwrap();
        other.set(set_request(1, 13)).await.unwrap();

        let set = activity.set(set_request(1, 12)).await.unwrap();
        assert_eq!(set.revision, 4);
        let stored = stored_calendar(&fixture);
        assert_eq!((stored.revision, stored.entries.len()), (4, 4));
    }

    #[tokio::test(start_paused = true)]
    async fn a_peers_set_reaches_this_copy_through_its_notice() {
        let fixture = Fixture::new().await;
        let (first, second) = (copy(&fixture, 2, Vec::new()), copy(&fixture, 3, Vec::new()));
        let second = std::sync::Arc::new(second);
        let mut tasks = tokio::task::JoinSet::new();
        let follower = broker(&fixture.bus, ServiceKind::Multi, 3);
        let followed = super::super::follow_changes(&follower, second.clone(), &mut tasks);
        followed.await.unwrap();
        assert_eq!(second.get().await.unwrap().revision, 0);

        first.set(set_request(1, 10)).await.unwrap();
        tokio::time::sleep(Duration::from_millis(10)).await;
        let seen = second.get().await.unwrap();
        assert_eq!((seen.revision, seen.entries.len()), (1, 1));

        second.set(set_request(1, 11)).await.unwrap();
        tokio::time::sleep(Duration::from_millis(10)).await;
        fixture.db().fail_loads = 1;
        assert_eq!(
            second.get().await.unwrap().revision,
            2,
            "its own notice keeps its copy"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_copy_that_missed_a_notice_reads_the_calendar_again_after_a_minute() {
        let fixture = Fixture::new().await;
        let (first, second) = (copy(&fixture, 2, Vec::new()), copy(&fixture, 3, Vec::new()));
        assert_eq!(second.get().await.unwrap().revision, 0);

        first.set(set_request(1, 10)).await.unwrap();
        assert_eq!(second.get().await.unwrap().revision, 0);
        tokio::time::sleep(RELOAD_AFTER).await;
        assert_eq!(second.get().await.unwrap().revision, 1);
    }

    #[tokio::test(start_paused = true)]
    async fn pack_entries_are_served_until_an_operator_entry_takes_their_id() {
        let fixture = Fixture::new().await;
        let pack = CalendarEntryBin { origin: 1, ..calendar_entry(1, 10) };
        let activity = with_pack(&fixture, vec![pack.clone()]);

        let fresh = activity.get().await.unwrap();
        assert_eq!((fresh.revision, fresh.entries), (0, vec![pack.clone()]));

        let mut ended = set_request(1, 10);
        ended.entries[0].end_ms = 1001;
        activity.set(ended).await.unwrap();
        let overridden = activity.get().await.unwrap().entries;
        assert_eq!(overridden.len(), 1);
        assert_eq!((overridden[0].end_ms, overridden[0].origin), (1001, 2));
        assert_eq!(stored_calendar(&fixture).entries.len(), 1);

        let remove = RemoveCalendarEntriesReq {
            keys: vec![CalendarKeyBin { kind: 1, id: 10, ..CalendarKeyBin::default() }],
            ..RemoveCalendarEntriesReq::default()
        };
        activity.remove(remove).await.unwrap();
        let restored = activity.get().await.unwrap();
        assert_eq!((restored.revision, restored.entries), (2, vec![pack]));
        assert!(stored_calendar(&fixture).entries.is_empty());
    }
}
