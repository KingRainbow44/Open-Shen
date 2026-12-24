//! The saver: one task sealing and sending every aggregate's saves to dbgate, never dropping one.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::AtomicU32;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use metrics::{counter, gauge, histogram};
use open_shen_data::{DataVersion, OfflineOpSeq, SealedBlob};
use open_shen_ecs::prelude::SaveEnvelope;
use open_shen_transport::catalogue::dbgate;
use open_shen_transport::proto::{
    BlockData, SaveBlocksReq, SaveHomeReq, SavePlayerReq, SaveResult,
};
use open_shen_transport::{Broker, BrokerError, Context, FailStatus};
use open_shen_types::{BlockId, Retcode, Uid};
use tokio::sync::{Notify, mpsc};
use tokio::task::{self, JoinError, JoinHandle, JoinSet};
use tokio::time::{Instant, sleep_until};
use tokio_util::sync::CancellationToken;
use tracing::{debug, error, warn};

pub use open_shen_player_core::basic::ProfileSummary;

use super::envelope::{BlockGroups, EnvelopeError, seal_block, seal_home, seal_player};
use super::state::{AggregateState, Backoff, Reply, Settled};
use crate::runtime::throttle;

/// Waiting aggregates above this are logged every minute, and nothing is dropped.
const PENDING_WARN: usize = 1000;
const PENDING_WARN_EVERY: Duration = Duration::from_secs(60);
const EVENT_CAPACITY: usize = 1024;

/// A block row is its own aggregate, so one stale block never holds back the rest.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum AggregateKey {
    Player(Uid),
    Block(Uid, BlockId),
    /// The home of this owner, saved by the home world task.
    Home(Uid),
}

impl AggregateKey {
    pub fn uid(self) -> Uid {
        match self {
            Self::Player(uid) | Self::Block(uid, _) | Self::Home(uid) => uid,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Player(_) => "player",
            Self::Block(..) => "blocks",
            Self::Home(_) => "home",
        }
    }
}

#[derive(Clone, Debug)]
pub struct SaveJob {
    pub key: AggregateKey,
    pub version: DataVersion,
    pub body: SaveBody,
    pub after_ack: AfterAck,
}

/// Sealed by the saver, off the world task.
#[derive(Clone, Debug)]
pub enum SaveBody {
    Player {
        envelope: Arc<SaveEnvelope>,
        summary: ProfileSummary,
    },
    Block(Arc<BlockGroups>),
    Home(Arc<SaveEnvelope>),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AfterAck {
    #[default]
    Nothing,
    /// Every op at or below `upto` was applied or parked before the cursor passed it.
    TrimOfflineOps { upto: OfflineOpSeq },
    /// The stopped home world's claim, released in node once the save landed.
    ReleaseHome,
}

/// What dbgate did with an acked save.
///
/// Only `Written` is a write it reported for this send.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AckOutcome {
    Written,
    /// dbgate skipped it for a newer save of the row queued behind it.
    Superseded,
    /// Stale below the highest version sent.
    ///
    /// Unreachable while one send is in flight.
    Stale,
}

impl AckOutcome {
    /// The `result` label of `open_shen_game_saves_total`.
    const fn label(self) -> &'static str {
        match self {
            Self::Written => "written",
            Self::Superseded => "superseded",
            Self::Stale => "stale",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveEvent {
    Acked {
        key: AggregateKey,
        version: DataVersion,
        outcome: AckOutcome,
        after_ack: AfterAck,
    },
    /// dbgate holds another writer's save, at our version or a newer one.
    Foreign {
        key: AggregateKey,
        sent: DataVersion,
        stored: DataVersion,
    },
    /// Rejected or too large.
    ///
    /// Not retried.
    Failed {
        key: AggregateKey,
        version: DataVersion,
    },
}

impl SaveEvent {
    pub fn key(&self) -> AggregateKey {
        match *self {
            Self::Acked { key, .. } | Self::Foreign { key, .. } | Self::Failed { key, .. } => key,
        }
    }
}

/// The per-aggregate state map itself: at most one job in flight and one queued per aggregate.
#[derive(Clone)]
pub struct SaveQueue {
    shared: Arc<Shared>,
}

struct Shared {
    /// Std lock, never held across an await.
    states: Mutex<HashMap<AggregateKey, AggregateState>>,
    wake: Notify,
    drained: Notify,
    /// Aggregates whose last save was refused, until an ack of a later one clears it.
    failed: Mutex<HashSet<AggregateKey>>,
    /// Aggregates whose state was dropped unsaved, with the version saved before it.
    lost: Mutex<HashMap<AggregateKey, DataVersion>>,
}

impl SaveQueue {
    /// The saver runs until `stop`, and a job still unsent then is the caller's to report.
    pub fn start(
        broker: Broker,
        backoff: Backoff,
        stop: CancellationToken,
    ) -> (Self, mpsc::Receiver<SaveEvent>, JoinHandle<()>) {
        let (events, receiver) = mpsc::channel(EVENT_CAPACITY);
        let shared = Arc::new(Shared {
            states: Mutex::default(),
            wake: Notify::new(),
            drained: Notify::new(),
            failed: Mutex::default(),
            lost: Mutex::default(),
        });

        let saver = Saver {
            shared: shared.clone(),
            broker,
            backoff,
            events,
            sending: JoinSet::new(),
            sends: HashMap::new(),
            last_warn: Instant::now(),
        };

        let task = tokio::spawn(saver.run(stop));

        (Self { shared }, receiver, task)
    }

    /// Never blocks, and a newer job for the same aggregate replaces the queued one.
    pub fn submit(&self, job: SaveJob) {
        self.shared.states().entry(job.key).or_default().submit(job);
        self.shared.wake.notify_one();
    }

    /// Ends every running backoff, so the saver sends those jobs again at once.
    pub fn retry_now(&self) {
        let now = Instant::now();
        for state in self.shared.states().values_mut() {
            state.retry_now(now);
        }
        self.shared.wake.notify_one();
    }

    /// `then` sees the newest unacknowledged job of each of `uid`'s aggregates, acks held off.
    pub fn with_latest<T>(&self, uid: Uid, then: impl FnOnce(Vec<&SaveJob>) -> T) -> T {
        let states = self.shared.states();
        let jobs = states
            .iter()
            .filter(|(key, _)| key.uid() == uid)
            .filter_map(|(_, state)| state.latest())
            .collect();

        then(jobs)
    }

    /// Lists `key` in every later `drained` until a save of it above `saved` is acknowledged.
    pub fn report_lost(&self, key: AggregateKey, saved: DataVersion) {
        lock(&self.shared.lost).insert(key, saved);
    }

    /// Aggregates queued, in flight or backing off.
    pub fn pending(&self) -> usize {
        self.shared.states().len()
    }

    /// Waits until nothing is queued or `deadline`, then lists what is left, refused or lost.
    pub async fn drained(&self, deadline: Instant) -> Result<(), Vec<AggregateKey>> {
        loop {
            let drained = self.shared.drained.notified();
            if self.shared.states().is_empty() {
                break;
            }

            if tokio::time::timeout_at(deadline, drained).await.is_err() {
                break;
            }
        }

        let mut left: Vec<AggregateKey> = self.shared.states().keys().copied().collect();
        let failed = lock(&self.shared.failed).clone();
        let lost: Vec<AggregateKey> = lock(&self.shared.lost).keys().copied().collect();
        for key in failed.into_iter().chain(lost) {
            if !left.contains(&key) {
                left.push(key);
            }
        }

        if left.is_empty() { Ok(()) } else { Err(left) }
    }
}

impl Shared {
    fn states(&self) -> MutexGuard<'_, HashMap<AggregateKey, AggregateState>> {
        lock(&self.states)
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

struct Saver {
    shared: Arc<Shared>,
    broker: Broker,
    backoff: Backoff,
    events: mpsc::Sender<SaveEvent>,
    sending: JoinSet<Reply>,
    /// Which aggregate each send is for, so a send that panicked is still settled.
    sends: HashMap<task::Id, (AggregateKey, AfterAck)>,
    last_warn: Instant,
}

impl Saver {
    async fn run(mut self, stop: CancellationToken) {
        loop {
            let next_retry = self.start_ready();
            tokio::select! {
                biased;
                () = stop.cancelled() => break,
                Some(sent) = self.sending.join_next_with_id() => self.on_sent(sent).await,
                () = self.shared.wake.notified() => {}
                () = sleep_until(next_retry.unwrap_or_else(Instant::now)), if next_retry.is_some() => {}
            }
        }

        self.sending.shutdown().await;
    }

    /// Spawns every send that may go now and returns the earliest backoff still running.
    fn start_ready(&mut self) -> Option<Instant> {
        let now = Instant::now();
        let mut states = self.shared.states();
        let mut next_retry: Option<Instant> = None;
        for state in states.values_mut() {
            if let Some(job) = state.start(now) {
                let sent = (job.key, job.after_ack);
                let handle = self.sending.spawn(send(self.broker.clone(), job));
                self.sends.insert(handle.id(), sent);
                continue;
            }

            if let Some(at) = state.retry_at().filter(|&at| at > now) {
                next_retry = Some(next_retry.map_or(at, |next| next.min(at)));
            }
        }

        let pending = states.len();
        drop(states);
        gauge!("open_shen_game_saves_pending").set(pending as f64);
        if pending > PENDING_WARN && self.last_warn.elapsed() >= PENDING_WARN_EVERY {
            self.last_warn = Instant::now();
            warn!("{pending} aggregates are waiting to be saved");
        }

        next_retry
    }

    async fn on_sent(&mut self, sent: Result<(task::Id, Reply), JoinError>) {
        let (id, reply) = match sent {
            Ok(sent) => sent,
            Err(error) => {
                error!("save task failed, retrying: {error}");
                (error.id(), Reply::Transient)
            }
        };

        if let Some((key, after_ack)) = self.sends.remove(&id) {
            self.settle(key, after_ack, reply).await;
        }
    }

    async fn settle(&mut self, key: AggregateKey, after_ack: AfterAck, reply: Reply) {
        let settled = self.record_settled(key, reply);
        let (event, result) = save_event(key, after_ack, settled);

        counter!("open_shen_game_saves_total", "aggregate" => key.label(), "result" => result)
            .increment(1);
        if let Some(event) = event
            && self.events.send(event).await.is_err()
        {
            debug!("save event for {key:?} dropped, nobody listens");
        }
    }

    /// Records the ack in the failed and lost sets and drops a state with nothing left to send.
    fn record_settled(&self, key: AggregateKey, reply: Reply) -> Settled {
        let mut failed = lock(&self.shared.failed);
        let mut states = self.shared.states();
        let state = states
            .get_mut(&key)
            .expect("a sent aggregate stays until settled");
        let settled = state.settle(reply, Instant::now(), self.backoff);
        match settled {
            Settled::Failed(_) => {
                failed.insert(key);
            }
            Settled::Acked(version, _) => {
                failed.remove(&key);
                let mut lost = lock(&self.shared.lost);
                if lost.get(&key).is_some_and(|&saved| version > saved) {
                    lost.remove(&key);
                }
            }
            Settled::Foreign { .. } => {
                failed.remove(&key);
            }
            Settled::Retry { .. } => {}
        }

        if state.is_idle() {
            states.remove(&key);
        }

        if states.is_empty() {
            self.shared.drained.notify_waiters();
        }

        settled
    }
}

/// The event a settle reports, if any, with the result label counted for it.
fn save_event(
    key: AggregateKey,
    after_ack: AfterAck,
    settled: Settled,
) -> (Option<SaveEvent>, &'static str) {
    match settled {
        Settled::Acked(version, outcome) => {
            let acked = SaveEvent::Acked { key, version, outcome, after_ack };
            (Some(acked), outcome.label())
        }
        Settled::Foreign { sent, stored } => {
            (Some(SaveEvent::Foreign { key, sent, stored }), "foreign")
        }
        Settled::Failed(version) => (Some(SaveEvent::Failed { key, version }), "failed"),
        Settled::Retry { .. } => (None, "retry"),
    }
}

/// Seals off the async threads, then sends, and anything but a dbgate answer is `Transient`.
async fn send(broker: Broker, job: SaveJob) -> Reply {
    match (job.key, job.body) {
        (AggregateKey::Player(uid), SaveBody::Player { envelope, summary }) => {
            send_player(broker, uid, job.version, envelope, summary).await
        }
        (AggregateKey::Block(uid, block), SaveBody::Block(groups)) => {
            send_block(broker, uid, block, job.version, groups).await
        }
        (AggregateKey::Home(owner), SaveBody::Home(envelope)) => {
            send_home(broker, owner, job.version, envelope).await
        }
        (key, _) => {
            error!("save of {key:?} carries the wrong body");
            Reply::Rejected
        }
    }
}

async fn send_block(
    broker: Broker,
    uid: Uid,
    block: BlockId,
    version: DataVersion,
    groups: Arc<BlockGroups>,
) -> Reply {
    let row = format!("block {} of {}", block.0, uid.0);
    let Some(sealed) = seal_off_thread(&row, version, move || seal_block(&groups)).await else {
        return Reply::Rejected;
    };

    histogram!("open_shen_game_save_sealed_bytes", "kind" => "block")
        .record(sealed.as_bytes().len() as f64);

    let data = BlockData {
        block_id: block.0,
        data_version: version.0,
        blob: sealed.as_bytes().to_vec(),
        ..BlockData::default()
    };

    let request = SaveBlocksReq {
        uid: uid.0,
        blocks: vec![data],
        ..SaveBlocksReq::default()
    };

    let route = broker.route(&dbgate::BLOCK_SAVE);
    let answer = broker
        .request(&route, &request, &Context::for_player(uid))
        .await
        .map(|response| {
            let result = response
                .results
                .iter()
                .find(|result| result.block_id == block.0)
                .map(|result| (result.result, result.stored_data_version));
            (response.retcode, result)
        });

    answered(answer, &row, version)
}

async fn send_player(
    broker: Broker,
    uid: Uid,
    version: DataVersion,
    envelope: Arc<SaveEnvelope>,
    summary: ProfileSummary,
) -> Reply {
    let row = uid.0.to_string();
    let Some(sealed) = seal_off_thread(&row, version, move || seal_player(&envelope)).await else {
        return Reply::Rejected;
    };

    histogram!("open_shen_game_save_sealed_bytes", "kind" => "player")
        .record(sealed.as_bytes().len() as f64);

    let request = SavePlayerReq {
        uid: uid.0,
        data_version: version.0,
        nickname: summary.nickname,
        level: summary.level,
        blob: sealed.as_bytes().to_vec(),
        finish_collection_id_list: summary.finished_res_collections,
        ..SavePlayerReq::default()
    };

    let route = broker.route(&dbgate::PLAYER_SAVE);
    let answer = broker
        .request(&route, &request, &Context::for_player(uid))
        .await
        .map(|response| {
            let result = (response.result, response.stored_data_version);
            (response.retcode, Some(result))
        });

    answered(answer, &row, version)
}

async fn send_home(
    broker: Broker,
    owner: Uid,
    version: DataVersion,
    envelope: Arc<SaveEnvelope>,
) -> Reply {
    let row = format!("home of {}", owner.0);
    let Some(sealed) = seal_off_thread(&row, version, move || seal_home(&envelope)).await else {
        return Reply::Rejected;
    };

    histogram!("open_shen_game_save_sealed_bytes", "kind" => "home")
        .record(sealed.as_bytes().len() as f64);

    let request = SaveHomeReq {
        owner_uid: owner.0,
        data_version: version.0,
        blob: sealed.as_bytes().to_vec(),
        ..SaveHomeReq::default()
    };

    let route = broker.route(&dbgate::HOME_SAVE);
    let answer = broker
        .request(&route, &request, &Context::for_player(owner))
        .await
        .map(|response| {
            let result = (response.result, response.stored_data_version);
            (response.retcode, Some(result))
        });

    answered(answer, &row, version)
}

/// `None` is logged here, as a blob that cannot be sealed never will be.
async fn seal_off_thread(
    row: &str,
    version: DataVersion,
    seal: impl FnOnce() -> Result<SealedBlob, EnvelopeError> + Send + 'static,
) -> Option<SealedBlob> {
    match tokio::task::spawn_blocking(seal).await {
        Ok(Ok(blob)) => Some(blob),
        Ok(Err(error)) => {
            error!(
                "save of {row} version {} cannot be sealed: {error}",
                version.0
            );
            None
        }
        Err(error) => {
            error!("sealing the save of {row} failed: {error}");
            None
        }
    }
}

/// The retcode and, when dbgate answered for the row, its result and stored version.
fn answered(
    answer: Result<(i32, Option<(SaveResult, u32)>), BrokerError>,
    row: &str,
    version: DataVersion,
) -> Reply {
    static TRANSIENT: AtomicU32 = AtomicU32::new(0);
    match answer {
        Ok((retcode, Some((result, stored)))) if retcode == Retcode::SUCC.0 => {
            reply_of(result, stored)
        }
        Ok((retcode, _)) => {
            warn!("save of {row} answered retcode {retcode}");
            Reply::Transient
        }
        Err(error) if is_permanent(&error) => {
            error!("save of {row} version {} refused: {error}", version.0);
            Reply::Rejected
        }
        Err(error) => {
            if let Some(count) = throttle(&TRANSIENT) {
                warn!("save of {row} failed, retrying ({count} so far): {error}");
            }
            Reply::Transient
        }
    }
}

fn reply_of(result: SaveResult, stored: u32) -> Reply {
    match result {
        SaveResult::WRITTEN => Reply::Written,
        SaveResult::SUPERSEDED => Reply::Superseded,
        SaveResult::STALE => Reply::Stale { stored: DataVersion(stored) },
        SaveResult::REJECTED => Reply::Rejected,
        _ => Reply::Transient,
    }
}

/// Resending the same bytes cannot change these answers.
fn is_permanent(error: &BrokerError) -> bool {
    matches!(
        error,
        BrokerError::PayloadTooLarge { .. }
            | BrokerError::Decode { .. }
            | BrokerError::Remote { status: FailStatus::BadRequest, .. }
    )
}

#[cfg(test)]
mod tests {
    use open_shen_transport::Request;
    use open_shen_transport::proto::{BlockSaveResult, SaveBlocksRsp, SavePlayerRsp};

    use super::*;
    use crate::runtime::testing::{Dbgate, Homes, game_broker};
    use crate::save::envelope::{open_block, open_home, open_player};

    const UID: Uid = Uid(10001);
    const BACKOFF: Backoff = Backoff {
        base: Duration::from_secs(1),
        cap: Duration::from_secs(60),
    };
    /// The broker's default.
    const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);

    #[test]
    fn each_ack_outcome_has_its_own_saves_total_label() {
        let outcomes = [
            AckOutcome::Written,
            AckOutcome::Superseded,
            AckOutcome::Stale,
        ];
        let labels = outcomes.map(AckOutcome::label);
        assert_eq!(labels, ["written", "superseded", "stale"]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_home_save_is_sealed_and_acknowledged_with_its_release() {
        let (bus, broker) = game_broker();
        let mut homes = Homes::serve(&bus).await;
        homes.hold_saves();
        let (queue, mut events, _task) =
            SaveQueue::start(broker, BACKOFF, CancellationToken::new());
        let mut home = SaveEnvelope::default();
        home.components.insert(
            "world-home/scene".to_owned(),
            open_shen_ecs::prelude::StoredBlob {
                schema: open_shen_ecs::prelude::SchemaVersion(1),
                data: Arc::from(&b"realm"[..]),
            },
        );
        let release = AfterAck::ReleaseHome;
        queue.submit(SaveJob {
            key: AggregateKey::Home(UID),
            version: DataVersion(4),
            body: SaveBody::Home(Arc::new(home.clone())),
            after_ack: release,
        });

        let request = homes.next_save().await;
        let saved = &request.message;
        assert_eq!((saved.owner_uid, saved.data_version), (UID.0, 4));
        let blob = open_shen_data::SealedBlob::from_stored(saved.blob.clone());
        assert_eq!(open_home(UID, &blob).unwrap(), home);
        homes.write(request).await;

        let acked = SaveEvent::Acked {
            key: AggregateKey::Home(UID),
            version: DataVersion(4),
            outcome: AckOutcome::Written,
            after_ack: release,
        };

        assert_eq!(events.recv().await, Some(acked));
        queue.drained(Instant::now()).await.unwrap();
    }

    fn job(version: u32) -> SaveJob {
        SaveJob {
            key: AggregateKey::Player(UID),
            version: DataVersion(version),
            body: SaveBody::Player {
                envelope: Arc::default(),
                summary: ProfileSummary {
                    nickname: "Traveler".to_owned(),
                    level: 7,
                    ..ProfileSummary::default()
                },
            },
            after_ack: AfterAck::Nothing,
        }
    }

    fn block_job(block: u32, version: u32, groups: BlockGroups) -> SaveJob {
        SaveJob {
            key: AggregateKey::Block(UID, BlockId(block)),
            version: DataVersion(version),
            body: SaveBody::Block(Arc::new(groups)),
            after_ack: AfterAck::Nothing,
        }
    }

    async fn answer(
        request: Request<SavePlayerReq, SavePlayerRsp>,
        result: SaveResult,
        stored: u32,
    ) {
        let reply = SavePlayerRsp {
            retcode: Retcode::SUCC.0,
            result,
            stored_data_version: stored,
            ..SavePlayerRsp::default()
        };
        request.reply(&reply).await.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn a_save_is_sealed_and_acknowledged() {
        let (bus, broker) = game_broker();
        let mut dbgate = Dbgate::serve(&bus).await;
        let (queue, mut events, _task) =
            SaveQueue::start(broker, BACKOFF, CancellationToken::new());
        queue.submit(job(3));
        let request = dbgate.next_save().await;
        assert_eq!(
            (request.message.uid, request.message.data_version),
            (UID.0, 3)
        );
        assert_eq!(
            (request.message.nickname.as_str(), request.message.level),
            ("Traveler", 7)
        );
        let blob = open_shen_data::SealedBlob::from_stored(request.message.blob.clone());
        assert!(open_player(UID, &blob).unwrap().components.is_empty());
        answer(request, SaveResult::WRITTEN, 3).await;
        let acked = SaveEvent::Acked {
            key: AggregateKey::Player(UID),
            version: DataVersion(3),
            outcome: AckOutcome::Written,
            after_ack: AfterAck::Nothing,
        };

        assert_eq!(events.recv().await, Some(acked));
        queue.drained(Instant::now()).await.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn a_block_save_is_sealed_and_acknowledged_under_its_own_key() {
        let (bus, broker) = game_broker();
        let mut dbgate = Dbgate::serve(&bus).await;
        dbgate.hold_block_saves();
        let (queue, mut events, _task) =
            SaveQueue::start(broker, BACKOFF, CancellationToken::new());
        let mut group = SaveEnvelope::default();
        group.components.insert(
            "world-group/group".to_owned(),
            open_shen_ecs::prelude::StoredBlob {
                schema: open_shen_ecs::prelude::SchemaVersion(1),
                data: Arc::from(&b"picked"[..]),
            },
        );
        let groups = BlockGroups::from([(open_shen_types::GroupId(7), group)]);
        queue.submit(block_job(4, 2, groups.clone()));
        let request = dbgate.next_block_save().await;
        assert_eq!(request.message.uid, UID.0);
        let [saved] = request.message.blocks.as_slice() else {
            panic!("one block per save");
        };

        assert_eq!((saved.block_id, saved.data_version), (4, 2));
        let blob = open_shen_data::SealedBlob::from_stored(saved.blob.clone());
        assert_eq!(open_block(UID, &blob).unwrap(), groups);
        let reply = SaveBlocksRsp {
            retcode: Retcode::SUCC.0,
            results: vec![BlockSaveResult {
                block_id: 4,
                result: SaveResult::WRITTEN,
                stored_data_version: 2,
                ..BlockSaveResult::default()
            }],
            ..SaveBlocksRsp::default()
        };

        request.reply(&reply).await.unwrap();
        let acked = SaveEvent::Acked {
            key: AggregateKey::Block(UID, BlockId(4)),
            version: DataVersion(2),
            outcome: AckOutcome::Written,
            after_ack: AfterAck::Nothing,
        };

        assert_eq!(events.recv().await, Some(acked));
        queue.drained(Instant::now()).await.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn an_unanswered_save_is_retried_with_the_same_version() {
        let (bus, broker) = game_broker();
        let mut dbgate = Dbgate::serve(&bus).await;
        let (queue, mut events, _task) =
            SaveQueue::start(broker, BACKOFF, CancellationToken::new());
        queue.submit(job(3));
        let first = dbgate.next_save().await;
        first
            .fail(FailStatus::Unavailable, "database down")
            .await
            .unwrap();
        let second = dbgate.next_save().await;
        assert_eq!(second.message.data_version, 3);
        answer(second, SaveResult::WRITTEN, 3).await;
        assert!(matches!(events.recv().await, Some(SaveEvent::Acked { .. })));
    }

    /// dbgate wrote the first one, only its answer came too late.
    #[tokio::test(start_paused = true)]
    async fn a_newer_save_follows_one_whose_answer_was_lost() {
        let (bus, broker) = game_broker();
        let mut dbgate = Dbgate::serve(&bus).await;
        let (queue, mut events, _task) =
            SaveQueue::start(broker, BACKOFF, CancellationToken::new());
        queue.submit(job(3));
        let _unanswered = dbgate.next_save().await;
        queue.submit(job(4));
        tokio::time::sleep(REQUEST_TIMEOUT).await;

        let newer = dbgate.next_save().await;
        assert_eq!(newer.message.data_version, 4);
        answer(newer, SaveResult::WRITTEN, 4).await;
        let acked = SaveEvent::Acked {
            key: AggregateKey::Player(UID),
            version: DataVersion(4),
            outcome: AckOutcome::Written,
            after_ack: AfterAck::Nothing,
        };
        assert_eq!(events.recv().await, Some(acked));
    }

    #[tokio::test(start_paused = true)]
    async fn a_stale_reply_above_the_sent_version_is_foreign() {
        let (bus, broker) = game_broker();
        let mut dbgate = Dbgate::serve(&bus).await;
        let (_queue, mut events, _task) = {
            let (queue, events, task) = SaveQueue::start(broker, BACKOFF, CancellationToken::new());
            queue.submit(job(3));
            (queue, events, task)
        };

        answer(dbgate.next_save().await, SaveResult::STALE, 8).await;
        let foreign = SaveEvent::Foreign {
            key: AggregateKey::Player(UID),
            sent: DataVersion(3),
            stored: DataVersion(8),
        };

        assert_eq!(events.recv().await, Some(foreign));
    }

    #[tokio::test(start_paused = true)]
    async fn drained_lists_an_aggregate_whose_last_save_was_refused() {
        let (bus, broker) = game_broker();
        let mut dbgate = Dbgate::serve(&bus).await;
        let (queue, mut events, _task) =
            SaveQueue::start(broker, BACKOFF, CancellationToken::new());
        queue.submit(job(3));
        answer(dbgate.next_save().await, SaveResult::REJECTED, 0).await;
        assert!(matches!(
            events.recv().await,
            Some(SaveEvent::Failed { .. })
        ));
        let deadline = Instant::now() + Duration::from_secs(2);
        assert_eq!(
            queue.drained(deadline).await.unwrap_err(),
            [AggregateKey::Player(UID)]
        );
        queue.submit(job(4));
        answer(dbgate.next_save().await, SaveResult::WRITTEN, 4).await;
        assert!(matches!(events.recv().await, Some(SaveEvent::Acked { .. })));
        queue.drained(deadline).await.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn a_lost_aggregate_stays_listed_until_a_later_save_is_acknowledged() {
        let (bus, broker) = game_broker();
        let mut dbgate = Dbgate::serve(&bus).await;
        let (queue, mut events, _task) =
            SaveQueue::start(broker, BACKOFF, CancellationToken::new());
        queue.report_lost(AggregateKey::Player(UID), DataVersion(3));
        queue.submit(job(3));
        answer(dbgate.next_save().await, SaveResult::WRITTEN, 3).await;
        assert!(matches!(events.recv().await, Some(SaveEvent::Acked { .. })));
        let left = queue.drained(Instant::now()).await.unwrap_err();
        assert_eq!(left, [AggregateKey::Player(UID)]);
        queue.submit(job(4));
        answer(dbgate.next_save().await, SaveResult::WRITTEN, 4).await;
        assert!(matches!(events.recv().await, Some(SaveEvent::Acked { .. })));
        queue.drained(Instant::now()).await.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn drained_lists_what_is_left_at_the_deadline() {
        let (bus, broker) = game_broker();
        let _dbgate = Dbgate::serve(&bus).await;
        let (queue, _events, _task) = SaveQueue::start(broker, BACKOFF, CancellationToken::new());
        queue.submit(job(3));
        let deadline = Instant::now() + Duration::from_secs(2);
        let left = queue.drained(deadline).await.unwrap_err();
        assert_eq!(left, [AggregateKey::Player(UID)]);
    }
}
