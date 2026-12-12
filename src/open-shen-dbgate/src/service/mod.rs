mod convert;
mod lanes;

use std::fmt::Display;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use metrics::{counter, histogram};
use open_shen_data::{
    DataError, DataVersion, MultiBlobKey, OfflineOpSeq, PLUGIN_KV_MAX_LIST_BYTES,
    PLUGIN_KV_MAX_ROWS, PluginKvWrite, PluginKvWritten, Store,
};
use open_shen_protobuf::Message;
use open_shen_transport::catalogue::{dbgate, node};
use open_shen_transport::proto::{
    AppendGachaRecordsReq, AppendGachaRecordsRsp, AppendOfflineOpReq, AppendOfflineOpRsp,
    AppendResult, BanUidReq, BlockSaveResult, DeleteDeadOfflineOpReq, DeleteDeadOfflineOpRsp,
    DeleteMultiBlobReq, DeleteMultiBlobRsp, FindPlayerReq, FindPlayerRsp, GetPlayerUidReq,
    GetPlayerUidRsp, HoldLoginsReq, ImportBlocksReq, ImportPlayerReq, ImportPlayerRsp,
    ListDeadOfflineOpsReq, ListDeadOfflineOpsRsp, ListGachaRecordsReq, ListGachaRecordsRsp,
    ListOfflineOpsReq, ListOfflineOpsRsp, LoadBlocksReq, LoadBlocksRsp, LoadHomeReq, LoadHomeRsp,
    LoadMultiBlobsReq, LoadMultiBlobsRsp, LoadPlayerReq, LoadPlayerRsp, ParkOfflineOpReq,
    ParkOfflineOpRsp, PlayerExistsRsp, PluginKvChanged, PluginKvReq, PluginKvResult, PluginKvRsp,
    SaveBlocksReq, SaveBlocksRsp, SaveHomeReq, SaveHomeRsp, SaveMultiBlobReq, SaveMultiBlobRsp,
    SavePlayerReq, SavePlayerRsp, TrimOfflineOpsReq, TrimOfflineOpsRsp, UidReq, UidStandingRsp,
};
use open_shen_transport::{
    Broker, BrokerError, Context, Delivery, FailStatus, QueueGroup, Request, Responder, Rpc,
    Service, ServiceKind,
};
use open_shen_types::{BlockId, Retcode, Uid, UnixMillis};
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;
use tracing::{Instrument, debug, error, info, warn};

use crate::config::DbgateConfig;
use crate::ops::paging::LoginPages;
use crate::ops::{self, AppendOutcome, ImportError, SaveResult};
use crate::service::convert::{InvalidRequest, PluginKvCall, PluginKvKind};
use crate::service::lanes::{Job, LaneKey, Lanes, SupersedeTable};

const SUCC: i32 = Retcode::SUCC.0;
/// Under node's 60 s hold cap. Each import step renews it.
const OFFLINE_HOLD_MS: u32 = 30_000;

type Work<R> = Pin<Box<dyn Future<Output = Result<R, DataError>> + Send>>;
type JobWork<R> = Pin<Box<dyn Future<Output = Result<R, JobError>> + Send>>;
type Plan<Q, R> = fn(&Shared, Q) -> Result<Planned<R>, InvalidRequest>;
/// An operation's name and the only server kinds allowed to call it.
type Subject = (&'static str, &'static [ServiceKind]);

const GATE: &[ServiceKind] = &[ServiceKind::Gate];
const GAME: &[ServiceKind] = &[ServiceKind::Game];
const ADMIN: &[ServiceKind] = &[ServiceKind::Admin];
const SDK: &[ServiceKind] = &[ServiceKind::Sdk];
const MULTI: &[ServiceKind] = &[ServiceKind::Multi];
const GAME_OR_ADMIN: &[ServiceKind] = &[ServiceKind::Game, ServiceKind::Admin];
const MULTI_OR_GAME: &[ServiceKind] = &[ServiceKind::Multi, ServiceKind::Game];
/// The regional roles that load server plugins.
const PLUGIN_HOSTS: &[ServiceKind] = &[
    ServiceKind::Gate,
    ServiceKind::Game,
    ServiceKind::Node,
    ServiceKind::Multi,
];

/// Why a job failed.
///
/// Each answers its caller with its own `FailStatus`.
enum JobError {
    Data(DataError),
    NodeUnavailable(BrokerError),
    BlockMoved(BlockId),
}

impl From<DataError> for JobError {
    fn from(error: DataError) -> Self {
        Self::Data(error)
    }
}

impl From<ImportError> for JobError {
    fn from(error: ImportError) -> Self {
        match error {
            ImportError::Data(error) => Self::Data(error),
            ImportError::BlockMoved(block_id) => Self::BlockMoved(block_id),
        }
    }
}

/// What every subject's listener and job share on one instance.
pub(crate) struct Shared {
    store: Arc<Store>,
    broker: Broker,
    login_pages: Arc<LoginPages>,
    lanes: Lanes,
    /// Plugin key-value calls run here, so no plugin can hold up a player's save.
    plugin_lanes: Lanes,
    supersede: Arc<SupersedeTable>,
    unkeyed: AtomicU64,
    first_uid: Uid,
    block_page: u32,
    max_blocks_per_save: usize,
    delete_grace: Duration,
    drain_timeout: Duration,
    node_hold_timeout: Duration,
}

impl Shared {
    pub(crate) fn new(store: Arc<Store>, broker: Broker, config: &DbgateConfig) -> Self {
        Self {
            store,
            broker,
            login_pages: Arc::default(),
            lanes: Lanes::start(config.lanes, config.lane_queue),
            plugin_lanes: Lanes::start(config.lanes, config.lane_queue),
            supersede: Arc::default(),
            unkeyed: AtomicU64::new(0),
            first_uid: Uid(config.first_uid),
            block_page: config.block_page,
            max_blocks_per_save: config.max_blocks_per_save,
            delete_grace: Duration::from_secs(config.delete_grace_secs),
            drain_timeout: Duration::from_millis(config.drain_timeout_ms),
            node_hold_timeout: config.node_hold_timeout,
        }
    }

    fn unkeyed(&self) -> LaneKey {
        LaneKey::Unkeyed(self.unkeyed.fetch_add(1, Ordering::Relaxed))
    }

    fn lanes(&self, key: LaneKey) -> &Lanes {
        match key {
            LaneKey::PluginKv(_) => &self.plugin_lanes,
            _ => &self.lanes,
        }
    }
}

/// A validated request: its lane, the save version to record as queued, and its work.
struct Planned<R> {
    key: LaneKey,
    queued_version: Option<u32>,
    work: JobWork<R>,
}

impl<R: 'static> Planned<R> {
    fn new(
        key: LaneKey,
        work: impl Future<Output = Result<R, DataError>> + Send + 'static,
    ) -> Self {
        Self::with_job_error(key, async move { Ok(work.await?) })
    }

    fn with_job_error(
        key: LaneKey,
        work: impl Future<Output = Result<R, JobError>> + Send + 'static,
    ) -> Self {
        Self { key, queued_version: None, work: Box::pin(work) }
    }

    fn superseding(mut self, version: u32) -> Self {
        self.queued_version = Some(version);
        self
    }
}

/// Every subject's listener, each serving until the token given to `subscribe`.
pub(crate) struct Serving {
    shared: Arc<Shared>,
    tasks: JoinSet<()>,
}

impl Serving {
    /// Waits for every listener to unsubscribe, then drains the lanes.
    pub(crate) async fn drain(mut self) {
        while let Some(finished) = self.tasks.join_next().await {
            if let Err(error) = finished {
                error!("a dbgate listener failed: {error}");
            }
        }

        let shared =
            Arc::into_inner(self.shared).expect("every listener holding `Shared` has finished");
        let (lanes, plugin_lanes) = tokio::join!(
            shared.lanes.drain(shared.drain_timeout),
            shared.plugin_lanes.drain(shared.drain_timeout)
        );
        let abandoned = lanes + plugin_lanes;
        if abandoned > 0 {
            error!("{abandoned} queued dbgate jobs abandoned at shutdown");
        }
    }
}

/// Subscribes every subject.
///
/// Each stays served until `unsubscribe` is cancelled.
pub(crate) async fn subscribe(
    broker: &Broker,
    shared: Shared,
    unsubscribe: CancellationToken,
) -> Result<Serving, BrokerError> {
    let shared = Arc::new(shared);
    let mut listeners = Listeners {
        broker,
        shared: &shared,
        shutdown: &unsubscribe,
        tasks: JoinSet::new(),
    };

    listeners
        .add("player.uid", GATE, &dbgate::PLAYER_UID, player_uid)
        .await?;
    listeners
        .add(
            "player.load",
            GAME_OR_ADMIN,
            &dbgate::PLAYER_LOAD,
            load_player,
        )
        .await?;
    listeners
        .add("player.save", GAME, &dbgate::PLAYER_SAVE, save_player)
        .await?;
    listeners
        .add("player.find", ADMIN, &dbgate::PLAYER_FIND, find_player)
        .await?;
    listeners
        .add(
            "player.exists",
            MULTI,
            &dbgate::PLAYER_EXISTS,
            player_exists,
        )
        .await?;
    listeners
        .add(
            "player.import.begin",
            ADMIN,
            &dbgate::PLAYER_IMPORT_BEGIN,
            import_begin,
        )
        .await?;
    listeners
        .add(
            "player.import.blocks",
            ADMIN,
            &dbgate::PLAYER_IMPORT_BLOCKS,
            import_blocks,
        )
        .await?;
    listeners
        .add(
            "player.import.commit",
            ADMIN,
            &dbgate::PLAYER_IMPORT_COMMIT,
            import_commit,
        )
        .await?;
    listeners
        .add("player.ban", ADMIN, &dbgate::PLAYER_BAN, ban)
        .await?;
    listeners
        .add("player.unban", ADMIN, &dbgate::PLAYER_UNBAN, unban)
        .await?;
    listeners
        .add(
            "player.delete",
            ADMIN,
            &dbgate::PLAYER_DELETE,
            delete_player,
        )
        .await?;
    listeners
        .add(
            "player.reactivate",
            ADMIN,
            &dbgate::PLAYER_REACTIVATE,
            reactivate,
        )
        .await?;
    listeners
        .add(
            "block.load",
            GAME_OR_ADMIN,
            &dbgate::BLOCK_LOAD,
            load_blocks,
        )
        .await?;
    listeners
        .add("block.save", GAME, &dbgate::BLOCK_SAVE, save_blocks)
        .await?;
    listeners
        .add("home.load", GAME, &dbgate::HOME_LOAD, load_home)
        .await?;
    listeners
        .add("home.save", GAME, &dbgate::HOME_SAVE, save_home)
        .await?;
    listeners
        .add(
            "offline_op.append",
            MULTI_OR_GAME,
            &dbgate::OFFLINE_OP_APPEND,
            append,
        )
        .await?;
    listeners
        .add("offline_op.list", GAME, &dbgate::OFFLINE_OP_LIST, list_ops)
        .await?;
    listeners
        .add("offline_op.trim", GAME, &dbgate::OFFLINE_OP_TRIM, trim)
        .await?;
    listeners
        .add("offline_op.park", GAME, &dbgate::OFFLINE_OP_PARK, park)
        .await?;
    listeners
        .add(
            "offline_op.dead.list",
            ADMIN,
            &dbgate::OFFLINE_OP_DEAD_LIST,
            dead_list,
        )
        .await?;
    listeners
        .add(
            "offline_op.dead.delete",
            ADMIN,
            &dbgate::OFFLINE_OP_DEAD_DELETE,
            dead_delete,
        )
        .await?;
    listeners
        .add("gacha.append", GAME, &dbgate::GACHA_APPEND, gacha_append)
        .await?;
    listeners
        .add("gacha.list", SDK, &dbgate::GACHA_LIST, gacha_list)
        .await?;
    listeners
        .add("multi.load", MULTI, &dbgate::MULTI_LOAD, multi_load)
        .await?;
    listeners
        .add("multi.create", MULTI, &dbgate::MULTI_CREATE, multi_create)
        .await?;
    listeners
        .add("multi.save", MULTI, &dbgate::MULTI_SAVE, multi_save)
        .await?;
    listeners
        .add("multi.delete", MULTI, &dbgate::MULTI_DELETE, multi_delete)
        .await?;
    listeners
        .add("plugin.kv", PLUGIN_HOSTS, &dbgate::PLUGIN_KV, plugin_kv)
        .await?;

    let tasks = listeners.tasks;

    Ok(Serving { shared, tasks })
}

struct Listeners<'a> {
    broker: &'a Broker,
    shared: &'a Arc<Shared>,
    shutdown: &'a CancellationToken,
    tasks: JoinSet<()>,
}

impl Listeners<'_> {
    /// Serves one subject on its own task.
    ///
    /// Dropping its `Service` on shutdown unsubscribes it.
    async fn add<Q, R>(
        &mut self,
        operation: &'static str,
        callers: &'static [ServiceKind],
        rpc: &Rpc<Q, R>,
        plan: Plan<Q, R>,
    ) -> Result<(), BrokerError>
    where
        Q: Message + Send + Sync + 'static,
        R: Message + Send + Sync + 'static,
    {
        let delivery = Delivery::Queue(QueueGroup::service(ServiceKind::Dbgate));
        let service = self.broker.serve(&self.broker.route(rpc), delivery).await?;
        let (shared, shutdown) = (Arc::clone(self.shared), self.shutdown.clone());

        self.tasks.spawn(listen(
            service,
            shared,
            shutdown,
            (operation, callers),
            plan,
        ));

        Ok(())
    }
}

async fn listen<Q, R>(
    mut service: Service<Q, R>,
    shared: Arc<Shared>,
    shutdown: CancellationToken,
    subject: Subject,
    plan: Plan<Q, R>,
) where
    Q: Message + Send + Sync + 'static,
    R: Message + Send + Sync + 'static,
{
    loop {
        let request = tokio::select! {
            () = shutdown.cancelled() => return,
            request = service.next() => request,
        };
        let Some(request) = request else { return };
        accept(&shared, subject, request, plan).await;
    }
}

async fn accept<Q, R>(
    shared: &Shared,
    (operation, callers): Subject,
    request: Request<Q, R>,
    plan: Plan<Q, R>,
) where
    R: Message + Send + Sync + 'static,
{
    let (message, sender, context, responder) = request.into_parts();
    let span = context.span();

    if !callers.contains(&sender.kind) {
        let refusal = format!("{} may not call {operation}", sender.kind.label());
        warn!(parent: &span, "{operation} refused: {refusal}");
        count_job(operation, "wrong_caller");
        refuse(responder, FailStatus::BadRequest, &refusal).await;
        return;
    }

    let planned = match plan(shared, message) {
        Ok(planned) => planned,
        Err(invalid) => {
            warn!(parent: &span, "{operation} refused: {invalid}");
            count_job(operation, "bad_request");
            refuse(responder, FailStatus::BadRequest, &invalid.to_string()).await;
            return;
        }
    };

    let Ok(permit) = shared.lanes(planned.key).reserve(planned.key) else {
        static FULL: AtomicU32 = AtomicU32::new(0);
        let count = FULL.fetch_add(1, Ordering::Relaxed) + 1;
        if count == 1 || count.is_power_of_two() {
            warn!(parent: &span, "{operation} refused: its lane is full ({count} so far)");
        }

        counter!("open_shen_dbgate_lane_full_total").increment(1);
        count_job(operation, "lane_full");
        refuse(responder, FailStatus::Unavailable, "dbgate lane full").await;
        return;
    };

    if let Some(version) = planned.queued_version {
        shared.supersede.queued(planned.key, version);
    }

    let work = run_job(operation, planned.work, responder).instrument(span);
    permit.send(Job::new(operation, planned.key.uid(), work));
}

async fn run_job<R: Message + Sync>(
    operation: &'static str,
    work: JobWork<R>,
    responder: Responder<R>,
) {
    let started = Instant::now();
    let result = work.await;
    histogram!("open_shen_dbgate_job_seconds", "operation" => operation)
        .record(started.elapsed().as_secs_f64());

    let (sent, outcome) = match result {
        Ok(reply) => (responder.reply(&reply).await, "ok"),
        Err(JobError::Data(error)) => {
            log_data_error(operation, &error);
            let failed = responder
                .fail(FailStatus::Internal, &error.to_string())
                .await;

            (failed, "internal")
        }
        Err(JobError::NodeUnavailable(error)) => {
            warn!("{operation} refused: node unreachable: {error}");
            let failed = responder
                .fail(FailStatus::Unavailable, "node unreachable")
                .await;

            (failed, "node_unavailable")
        }
        Err(JobError::BlockMoved(block_id)) => {
            let moved = ImportError::BlockMoved(block_id).to_string();
            warn!("{operation} stopped: {moved}");
            let failed = responder.fail(FailStatus::Internal, &moved).await;

            (failed, "block_moved")
        }
    };

    match sent {
        Ok(()) => count_job(operation, outcome),
        Err(error) => {
            log_reply_failure(operation, &error);
            count_job(operation, "reply_failed");
        }
    }
}

async fn refuse<R: Message + Sync>(responder: Responder<R>, status: FailStatus, error: &str) {
    if let Err(error) = responder.fail(status, error).await {
        debug!("refusal reply failed: {error}");
    }
}

fn log_data_error(operation: &str, error: &DataError) {
    static FAILURES: AtomicU32 = AtomicU32::new(0);
    let count = FAILURES.fetch_add(1, Ordering::Relaxed) + 1;
    if count == 1 || count.is_power_of_two() {
        error!("{operation} failed ({count} so far): {error}");
    }
}

/// A reply over the broker cap is never sent, so its caller times out and retries forever.
fn log_reply_failure(operation: &str, error: &BrokerError) {
    static FAILURES: AtomicU32 = AtomicU32::new(0);
    let count = FAILURES.fetch_add(1, Ordering::Relaxed) + 1;
    if count == 1 || count.is_power_of_two() {
        error!("{operation} reply failed ({count} so far): {error}");
    }
}

fn count_job(operation: &'static str, outcome: &'static str) {
    counter!("open_shen_dbgate_jobs_total", "operation" => operation, "outcome" => outcome)
        .increment(1);
}

/// Logs and counts one save outcome.
///
/// `REJECTED` is logged by `ops` with its `BlobError`.
/// `STALE` means another writer.
fn record_save(aggregate: &'static str, row: &dyn Display, version: u32, result: SaveResult) {
    let label = match result {
        SaveResult::Written => "written",
        SaveResult::Stale { .. } => "stale",
        SaveResult::Superseded => "superseded",
        SaveResult::Rejected => "rejected",
    };
    match result {
        SaveResult::Stale { stored } => {
            warn!(
                "{aggregate} save v{version} of {row} is stale, stored v{}",
                stored.0
            );
        }
        _ => debug!("{aggregate} save v{version} of {row}: {label}"),
    }
    counter!("open_shen_dbgate_saves_total", "aggregate" => aggregate, "result" => label)
        .increment(1);
}

fn record_login_pages(uid: Uid, pages: Option<u32>) {
    let Some(pages) = pages else { return };
    debug!("the login of uid {uid} took {pages} block pages");
    histogram!("open_shen_dbgate_login_block_pages").record(f64::from(pages));
}

fn count_parked(via: &'static str, parked: u64) {
    counter!("open_shen_dbgate_offline_ops_parked_total", "via" => via).increment(parked);
}

/// Skips the write when a newer save of the same row was queued behind this one.
async fn save_unless_superseded(
    supersede: &SupersedeTable,
    key: LaneKey,
    version: u32,
    save: impl Future<Output = Result<SaveResult, DataError>>,
) -> Result<SaveResult, DataError> {
    let result = if supersede.is_superseded(key, version) {
        Ok(SaveResult::Superseded)
    } else {
        save.await
    };
    supersede.finished(key, version);

    result
}

fn standing_reply(
    shared: &Shared,
    uid: u32,
    change: impl FnOnce(Arc<Store>, Uid) -> Work<Option<open_shen_data::UidRow>>,
) -> Result<Planned<UidStandingRsp>, InvalidRequest> {
    let uid = convert::uid(uid)?;
    let row = change(Arc::clone(&shared.store), uid);

    Ok(Planned::new(LaneKey::Player(uid), async move {
        Ok(convert::standing(row.await?))
    }))
}

fn player_uid(
    shared: &Shared,
    req: GetPlayerUidReq,
) -> Result<Planned<GetPlayerUidRsp>, InvalidRequest> {
    let account = convert::account(req.account_id)?;
    let (store, first) = (Arc::clone(&shared.store), shared.first_uid);

    Ok(Planned::new(LaneKey::Account(account), async move {
        let outcome = ops::player_uid(&store, account, first, UnixMillis::now()).await?;
        let reply = convert::uid_rsp(outcome);
        if reply.created {
            info!("created uid {} for account {account}", reply.uid);
        }

        Ok(reply)
    }))
}

fn load_player(
    shared: &Shared,
    req: LoadPlayerReq,
) -> Result<Planned<LoadPlayerRsp>, InvalidRequest> {
    let uid = convert::uid(req.uid)?;
    let (store, page) = (Arc::clone(&shared.store), shared.block_page);
    let login_pages = Arc::clone(&shared.login_pages);

    Ok(Planned::new(LaneKey::Player(uid), async move {
        let loaded = ops::load_player(&store, uid, page).await?;
        let pages = login_pages.first(uid, &loaded.blocks, Instant::now());
        record_login_pages(uid, pages);

        Ok(convert::loaded_player(loaded))
    }))
}

fn load_blocks(
    shared: &Shared,
    req: LoadBlocksReq,
) -> Result<Planned<LoadBlocksRsp>, InvalidRequest> {
    let uid = convert::uid(req.uid)?;
    let (store, page, after) = (
        Arc::clone(&shared.store),
        shared.block_page,
        BlockId(req.after_block_id),
    );
    let login_pages = Arc::clone(&shared.login_pages);

    Ok(Planned::new(LaneKey::Player(uid), async move {
        let page = ops::load_blocks(&store, uid, after, page).await?;
        record_login_pages(uid, login_pages.next(uid, after, &page, Instant::now()));

        Ok(LoadBlocksRsp {
            retcode: SUCC,
            blocks: page.blocks.into_iter().map(convert::block_data).collect(),
            next_block_id: page.next.map_or(0, |next| next.0),
            ..LoadBlocksRsp::default()
        })
    }))
}

fn save_player(
    shared: &Shared,
    req: SavePlayerReq,
) -> Result<Planned<SavePlayerRsp>, InvalidRequest> {
    let write = convert::player_write(req)?;
    let (uid, version) = (write.uid, write.data_version.0);
    let key = LaneKey::Player(uid);
    let (store, supersede) = (Arc::clone(&shared.store), Arc::clone(&shared.supersede));
    let planned = Planned::new(key, async move {
        let save = ops::save_player(&store, write, UnixMillis::now());
        let result = save_unless_superseded(&supersede, key, version, save).await?;
        record_save("player", &format_args!("uid {uid}"), version, result);
        let (result, stored_data_version) = convert::save_result(result);

        Ok(SavePlayerRsp {
            retcode: SUCC,
            result,
            stored_data_version,
            ..SavePlayerRsp::default()
        })
    });

    Ok(planned.superseding(version))
}

fn save_blocks(
    shared: &Shared,
    req: SaveBlocksReq,
) -> Result<Planned<SaveBlocksRsp>, InvalidRequest> {
    let (uid, writes) = convert::block_writes(req, shared.max_blocks_per_save)?;
    let store = Arc::clone(&shared.store);

    Ok(Planned::new(LaneKey::Player(uid), async move {
        let versions: Vec<u32> = writes.iter().map(|write| write.data_version.0).collect();
        let saved = ops::save_blocks(&store, uid, writes, UnixMillis::now()).await?;
        let mut results = Vec::with_capacity(saved.len());
        for ((block_id, result), version) in saved.into_iter().zip(versions) {
            let row = format_args!("block {} of uid {uid}", block_id.0);
            record_save("block", &row, version, result);
            let (result, stored_data_version) = convert::save_result(result);
            results.push(BlockSaveResult {
                block_id: block_id.0,
                result,
                stored_data_version,
                ..BlockSaveResult::default()
            });
        }

        Ok(SaveBlocksRsp { retcode: SUCC, results, ..SaveBlocksRsp::default() })
    }))
}

/// Node's retcode: `SUCC` leaves the uid held offline, `ANOTHER_LOGIN` while it is online.
async fn hold_offline(broker: &Broker, uid: Uid, timeout: Duration) -> Result<i32, JobError> {
    let hold = HoldLoginsReq {
        uid: uid.0,
        hold_ms: OFFLINE_HOLD_MS,
        ..HoldLoginsReq::default()
    };
    let route = broker.route(&node::PLAYER_HOLD);
    let held = broker
        .request_with_timeout(&route, &hold, &Context::default(), timeout)
        .await;

    Ok(held.map_err(JobError::NodeUnavailable)?.retcode)
}

fn load_home(shared: &Shared, req: LoadHomeReq) -> Result<Planned<LoadHomeRsp>, InvalidRequest> {
    let uid = convert::uid(req.owner_uid)?;
    let store = Arc::clone(&shared.store);

    Ok(Planned::new(LaneKey::Home(uid), async move {
        let mut reply = LoadHomeRsp { retcode: SUCC, ..LoadHomeRsp::default() };
        if let Some(home) = store.load_home(uid).await? {
            reply.exists = true;
            reply.data_version = home.data_version.0;
            reply.blob = home.blob.as_bytes().to_vec();
        }

        Ok(reply)
    }))
}

fn save_home(shared: &Shared, req: SaveHomeReq) -> Result<Planned<SaveHomeRsp>, InvalidRequest> {
    let write = convert::home_write(req)?;
    let (uid, version) = (write.uid, write.data_version.0);
    let key = LaneKey::Home(uid);
    let (store, supersede) = (Arc::clone(&shared.store), Arc::clone(&shared.supersede));
    let planned = Planned::new(key, async move {
        let save = ops::save_home(&store, write, UnixMillis::now());
        let result = save_unless_superseded(&supersede, key, version, save).await?;
        record_save("home", &format_args!("uid {uid}"), version, result);
        let (result, stored_data_version) = convert::save_result(result);

        Ok(SaveHomeRsp {
            retcode: SUCC,
            result,
            stored_data_version,
            ..SaveHomeRsp::default()
        })
    });

    Ok(planned.superseding(version))
}

fn append(
    shared: &Shared,
    req: AppendOfflineOpReq,
) -> Result<Planned<AppendOfflineOpRsp>, InvalidRequest> {
    let op = convert::new_offline_op(req)?;
    let store = Arc::clone(&shared.store);

    Ok(Planned::new(LaneKey::Player(op.uid), async move {
        let (seq, result) = match ops::append(&store, op, UnixMillis::now()).await? {
            AppendOutcome::Appended(seq) => (seq.0, AppendResult::APPENDED),
            AppendOutcome::Duplicate(seq) => (seq.0, AppendResult::DUPLICATE),
            AppendOutcome::QueueFull => (0, AppendResult::QUEUE_FULL),
            AppendOutcome::NoSuchPlayer => (0, AppendResult::NO_SUCH_PLAYER),
        };
        Ok(AppendOfflineOpRsp {
            retcode: SUCC,
            seq,
            result,
            ..AppendOfflineOpRsp::default()
        })
    }))
}

fn list_ops(
    shared: &Shared,
    req: ListOfflineOpsReq,
) -> Result<Planned<ListOfflineOpsRsp>, InvalidRequest> {
    let uid = convert::uid(req.uid)?;
    let store = Arc::clone(&shared.store);

    Ok(Planned::new(LaneKey::Player(uid), async move {
        let after = OfflineOpSeq(req.after_seq);
        let (ops, more) = ops::list_offline_ops(&store, uid, after, req.limit).await?;

        Ok(ListOfflineOpsRsp {
            retcode: SUCC,
            ops: ops.into_iter().map(convert::offline_op_data).collect(),
            more,
            ..ListOfflineOpsRsp::default()
        })
    }))
}

fn trim(
    shared: &Shared,
    req: TrimOfflineOpsReq,
) -> Result<Planned<TrimOfflineOpsRsp>, InvalidRequest> {
    let trim = convert::trim(req)?;
    let store = Arc::clone(&shared.store);

    Ok(Planned::new(LaneKey::Player(trim.uid), async move {
        let (removed, parked) = match ops::trim(&store, &trim, UnixMillis::now()).await {
            Err(refused @ DataError::TrimPastIssued { .. }) => {
                warn!("{refused}");
                return Ok(TrimOfflineOpsRsp {
                    retcode: Retcode::FAIL.0,
                    ..TrimOfflineOpsRsp::default()
                });
            }
            counts => counts?,
        };
        count_parked("trim", parked);

        Ok(TrimOfflineOpsRsp {
            retcode: SUCC,
            removed: u32::try_from(removed).unwrap_or(u32::MAX),
            parked: u32::try_from(parked).unwrap_or(u32::MAX),
            ..TrimOfflineOpsRsp::default()
        })
    }))
}

fn park(
    shared: &Shared,
    req: ParkOfflineOpReq,
) -> Result<Planned<ParkOfflineOpRsp>, InvalidRequest> {
    let dead = convert::dead_op(req, UnixMillis::now())?;
    let store = Arc::clone(&shared.store);

    Ok(Planned::new(LaneKey::Player(dead.uid), async move {
        store.park_offline_op(&dead).await?;
        count_parked("park", 1);

        Ok(ParkOfflineOpRsp { retcode: SUCC, ..ParkOfflineOpRsp::default() })
    }))
}

fn dead_list(
    shared: &Shared,
    req: ListDeadOfflineOpsReq,
) -> Result<Planned<ListDeadOfflineOpsRsp>, InvalidRequest> {
    let (uid, key) = match req.uid {
        0 => (None, shared.unkeyed()),
        raw => (Some(Uid(raw)), LaneKey::Player(Uid(raw))),
    };
    let after = (Uid(req.after_uid), OfflineOpSeq(req.after_seq));
    let store = Arc::clone(&shared.store);

    Ok(Planned::new(key, async move {
        let dead = ops::dead_offline_ops(&store, uid, after, req.limit).await?;
        Ok(ListDeadOfflineOpsRsp {
            retcode: SUCC,
            ops: dead.into_iter().map(convert::dead_offline_op).collect(),
            ..ListDeadOfflineOpsRsp::default()
        })
    }))
}

fn dead_delete(
    shared: &Shared,
    req: DeleteDeadOfflineOpReq,
) -> Result<Planned<DeleteDeadOfflineOpRsp>, InvalidRequest> {
    let uid = convert::uid(req.uid)?;
    let store = Arc::clone(&shared.store);

    Ok(Planned::new(LaneKey::Player(uid), async move {
        let deleted = store
            .delete_dead_offline_op(uid, OfflineOpSeq(req.seq))
            .await?;
        Ok(DeleteDeadOfflineOpRsp {
            retcode: SUCC,
            deleted,
            ..DeleteDeadOfflineOpRsp::default()
        })
    }))
}

fn find_player(
    shared: &Shared,
    req: FindPlayerReq,
) -> Result<Planned<FindPlayerRsp>, InvalidRequest> {
    let (by, limit) = convert::find_by(req)?;
    let store = Arc::clone(&shared.store);

    Ok(Planned::new(shared.unkeyed(), async move {
        let found = ops::find(&store, by, limit).await?;
        Ok(FindPlayerRsp {
            retcode: SUCC,
            players: found.into_iter().map(convert::found_player).collect(),
            ..FindPlayerRsp::default()
        })
    }))
}

fn player_exists(shared: &Shared, req: UidReq) -> Result<Planned<PlayerExistsRsp>, InvalidRequest> {
    let uid = convert::uid(req.uid)?;
    let store = Arc::clone(&shared.store);

    Ok(Planned::new(shared.unkeyed(), async move {
        Ok(PlayerExistsRsp {
            retcode: SUCC,
            exists: store.player_uid_exists(uid).await?,
            ..PlayerExistsRsp::default()
        })
    }))
}

fn import_begin(
    shared: &Shared,
    req: ImportPlayerReq,
) -> Result<Planned<ImportPlayerRsp>, InvalidRequest> {
    let import = convert::import(req)?;
    let (uid, version) = (import.uid, import.expected.0);
    let store = Arc::clone(&shared.store);

    Ok(held_import(shared, uid, version, async move {
        Ok(ops::begin_import(&store, &import).await?)
    }))
}

fn import_blocks(
    shared: &Shared,
    req: ImportBlocksReq,
) -> Result<Planned<ImportPlayerRsp>, InvalidRequest> {
    let page = convert::import_blocks(req)?;
    let (uid, version) = (page.uid, page.expected.0);
    let store = Arc::clone(&shared.store);

    Ok(held_import(shared, uid, version, async move {
        Ok(ops::import_blocks(&store, page, UnixMillis::now()).await?)
    }))
}

fn import_commit(
    shared: &Shared,
    req: ImportPlayerReq,
) -> Result<Planned<ImportPlayerRsp>, InvalidRequest> {
    let import = convert::import(req)?;
    let (uid, version) = (import.uid, import.expected.0 + 1);
    let store = Arc::clone(&shared.store);

    Ok(held_import(shared, uid, version, async move {
        let result = ops::commit_import(&store, import, UnixMillis::now()).await?;
        record_save("player", &format_args!("uid {uid}"), version, result);

        Ok(result)
    }))
}

/// Runs `step` once node holds the uid offline.
///
/// A `WRITTEN` reply reports the row at `written`.
fn held_import(
    shared: &Shared,
    uid: Uid,
    written: u32,
    step: impl Future<Output = Result<SaveResult, JobError>> + Send + 'static,
) -> Planned<ImportPlayerRsp> {
    let broker = shared.broker.clone();
    let hold_timeout = shared.node_hold_timeout;

    Planned::with_job_error(LaneKey::Player(uid), async move {
        let held = hold_offline(&broker, uid, hold_timeout).await?;
        if held != SUCC {
            debug!("import step for uid {uid} refused by node: retcode {held}");
            return Ok(ImportPlayerRsp { retcode: held, ..ImportPlayerRsp::default() });
        }

        let outcome = step.await?;
        let (result, stored) = convert::save_result(outcome);
        let stored_data_version = if outcome == SaveResult::Written {
            written
        } else {
            stored
        };

        Ok(ImportPlayerRsp {
            retcode: SUCC,
            result,
            stored_data_version,
            ..ImportPlayerRsp::default()
        })
    })
}

fn ban(shared: &Shared, req: BanUidReq) -> Result<Planned<UidStandingRsp>, InvalidRequest> {
    let until = convert::ban_until(req.until_ms);
    standing_reply(shared, req.uid, move |store, uid| {
        Box::pin(async move { ops::ban(&store, uid, until, &req.reason).await })
    })
}

fn unban(shared: &Shared, req: UidReq) -> Result<Planned<UidStandingRsp>, InvalidRequest> {
    standing_reply(shared, req.uid, |store, uid| {
        Box::pin(async move { ops::unban(&store, uid).await })
    })
}

fn delete_player(shared: &Shared, req: UidReq) -> Result<Planned<UidStandingRsp>, InvalidRequest> {
    let grace = shared.delete_grace;
    standing_reply(shared, req.uid, move |store, uid| {
        Box::pin(async move { ops::delete_player(&store, uid, UnixMillis::now(), grace).await })
    })
}

fn reactivate(shared: &Shared, req: UidReq) -> Result<Planned<UidStandingRsp>, InvalidRequest> {
    standing_reply(shared, req.uid, |store, uid| {
        Box::pin(async move { ops::reactivate_player(&store, uid, UnixMillis::now()).await })
    })
}

fn gacha_append(
    shared: &Shared,
    req: AppendGachaRecordsReq,
) -> Result<Planned<AppendGachaRecordsRsp>, InvalidRequest> {
    let (uid, records) = convert::gacha_writes(req)?;
    let store = Arc::clone(&shared.store);

    Ok(Planned::new(LaneKey::Player(uid), async move {
        store.append_gacha_records(uid, &records).await?;
        Ok(AppendGachaRecordsRsp { retcode: SUCC, ..AppendGachaRecordsRsp::default() })
    }))
}

fn gacha_list(
    shared: &Shared,
    req: ListGachaRecordsReq,
) -> Result<Planned<ListGachaRecordsRsp>, InvalidRequest> {
    let uid = convert::uid(req.uid)?;
    let (page, size, since) = (req.page, req.size, UnixMillis(req.since_ms));
    let gacha_types = convert::gacha_types(req.gacha_types)?;
    let store = Arc::clone(&shared.store);

    Ok(Planned::new(LaneKey::Player(uid), async move {
        let (records, more) =
            ops::gacha_records(&store, uid, &gacha_types, page, size, since).await?;
        Ok(ListGachaRecordsRsp {
            retcode: SUCC,
            records: records.into_iter().map(convert::gacha_record).collect(),
            more,
            ..ListGachaRecordsRsp::default()
        })
    }))
}

/// One lane per `(kind, owner)`, so one mailbox's saves keep their order across keys.
fn multi_lane(key: MultiBlobKey) -> LaneKey {
    LaneKey::Multi { kind: u32::from(key.kind), owner: key.owner }
}

fn multi_load(
    shared: &Shared,
    req: LoadMultiBlobsReq,
) -> Result<Planned<LoadMultiBlobsRsp>, InvalidRequest> {
    let owner = convert::multi_blob_key(req.kind, req.owner, 0)?;
    let store = Arc::clone(&shared.store);

    Ok(Planned::new(multi_lane(owner), async move {
        let records = store
            .load_multi_blobs(owner.kind, owner.owner, &req.keys)
            .await?;
        Ok(LoadMultiBlobsRsp {
            retcode: SUCC,
            blobs: records.into_iter().map(convert::multi_blob).collect(),
            ..LoadMultiBlobsRsp::default()
        })
    }))
}

fn multi_save(
    shared: &Shared,
    req: SaveMultiBlobReq,
) -> Result<Planned<SaveMultiBlobRsp>, InvalidRequest> {
    multi_write(shared, req, MultiWrite::Save)
}

fn multi_create(
    shared: &Shared,
    req: SaveMultiBlobReq,
) -> Result<Planned<SaveMultiBlobRsp>, InvalidRequest> {
    multi_write(shared, req, MultiWrite::Create)
}

#[derive(Clone, Copy)]
enum MultiWrite {
    Save,
    Create,
}

fn multi_write(
    shared: &Shared,
    req: SaveMultiBlobReq,
    write: MultiWrite,
) -> Result<Planned<SaveMultiBlobRsp>, InvalidRequest> {
    let record = convert::multi_blob_record(req)?;
    let store = Arc::clone(&shared.store);

    Ok(Planned::new(multi_lane(record.key), async move {
        let now = UnixMillis::now();
        let outcome = match write {
            MultiWrite::Save => store.save_multi_blob(&record, now).await?,
            MultiWrite::Create => store.create_multi_blob(&record, now).await?,
        };
        let saved = SaveResult::from(outcome);
        let MultiBlobKey { kind, owner, key } = record.key;
        let row = format_args!("multi blob {kind}/{owner}/{key}");
        match (write, saved) {
            (MultiWrite::Create, SaveResult::Stale { .. }) => {
                debug!("multi create of {row} found the key taken");
                counter!("open_shen_dbgate_saves_total", "aggregate" => "multi", "result" => "taken")
                    .increment(1);
            }
            _ => record_save("multi", &row, record.data_version.0, saved),
        }
        let (result, stored_data_version) = convert::save_result(saved);

        Ok(SaveMultiBlobRsp {
            retcode: SUCC,
            result,
            stored_data_version,
            ..SaveMultiBlobRsp::default()
        })
    }))
}

fn multi_delete(
    shared: &Shared,
    req: DeleteMultiBlobReq,
) -> Result<Planned<DeleteMultiBlobRsp>, InvalidRequest> {
    let key = convert::multi_blob_key(req.kind, req.owner, req.key)?;
    let version = DataVersion(req.data_version);
    let store = Arc::clone(&shared.store);

    Ok(Planned::new(multi_lane(key), async move {
        let deleted = store.delete_multi_blob(key, version).await?;
        Ok(DeleteMultiBlobRsp {
            retcode: SUCC,
            deleted,
            ..DeleteMultiBlobRsp::default()
        })
    }))
}

/// Writes to one row share a lane, so their fan-out keeps the commit order.
fn plugin_kv(shared: &Shared, req: PluginKvReq) -> Result<Planned<PluginKvRsp>, InvalidRequest> {
    let call = convert::plugin_kv_call(req)?;
    let lane = match call.kind {
        PluginKvKind::List => LaneKey::PluginKv(shared.unkeyed.fetch_add(1, Ordering::Relaxed)),
        PluginKvKind::Get | PluginKvKind::Write { .. } => {
            let mut hasher = DefaultHasher::new();
            (&call.plugin, &call.key).hash(&mut hasher);
            LaneKey::PluginKv(hasher.finish())
        }
    };
    let (store, broker) = (Arc::clone(&shared.store), shared.broker.clone());

    Ok(Planned::new(lane, async move {
        let result = |result| PluginKvRsp { result, ..PluginKvRsp::default() };
        let PluginKvCall { plugin, key, kind } = call;
        let (expected, value) = match kind {
            PluginKvKind::Get => {
                let row = store.plugin_kv_get(&plugin, &key).await?;
                let entries = row.into_iter().map(convert::plugin_kv_entry).collect();
                return Ok(PluginKvRsp { entries, ..PluginKvRsp::default() });
            }
            PluginKvKind::List => {
                let listed = store.plugin_kv_list(&plugin, &key, PLUGIN_KV_MAX_LIST_BYTES);
                let Some(rows) = listed.await? else {
                    return Ok(result(PluginKvResult::TOO_LARGE));
                };

                let entries = rows.into_iter().map(convert::plugin_kv_entry).collect();
                return Ok(PluginKvRsp { entries, ..PluginKvRsp::default() });
            }
            PluginKvKind::Write { expected, value } => (expected, value),
        };

        let write = PluginKvWrite {
            plugin: &plugin,
            key: &key,
            expected,
            value: value.as_deref(),
            max_rows: PLUGIN_KV_MAX_ROWS,
            now: UnixMillis::now(),
        };
        let version = match store.plugin_kv_write(&write).await? {
            PluginKvWritten::Stored(version) | PluginKvWritten::Removed(version) => version,
            PluginKvWritten::Lost => return Ok(result(PluginKvResult::LOST)),
            PluginKvWritten::Full => return Ok(result(PluginKvResult::FULL)),
        };

        let changed = PluginKvChanged {
            plugin,
            key,
            value,
            version,
            ..PluginKvChanged::default()
        };
        let route = broker.topic(&dbgate::PLUGIN_KV_CHANGED);
        if let Err(error) = broker.publish(&route, &changed, &Context::default()).await {
            warn!("plugin key-value change not fanned out: {error}");
        }

        Ok(result(PluginKvResult::OK))
    }))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_data::DatabaseConfig;
    use open_shen_data::{BlobKind, PLUGIN_KV_MAX_VALUE_BYTES, SealedBlob};
    use open_shen_transport::catalogue::dbgate;
    use open_shen_transport::proto::SaveResult;
    use open_shen_transport::proto::{
        DeleteMultiBlobReq, LoadMultiBlobsReq, LoadPlayerReq, MultiBlob, PluginKvEntry, PluginKvOp,
        SaveMultiBlobReq, SavePlayerReq, UidReq,
    };
    use open_shen_transport::{
        BrokerConfig, Context, FailStatus, Identity, InProcessBus, Region, Scope, ServerId,
        ServiceKind,
    };
    use tokio::sync::Notify;
    use tokio::task::JoinHandle;

    use super::*;
    use crate::service::lanes::{Job, LaneKey};

    fn broker(bus: &InProcessBus, kind: ServiceKind) -> Broker {
        let scope = Scope::Region(Region::new("dev").unwrap());
        let identity = Identity::new(scope, kind, ServerId::new(1).unwrap()).unwrap();
        let config: BrokerConfig = toml::from_str("kind = \"in_process\"").unwrap();
        Broker::in_process(bus, identity, &config)
    }

    async fn shared(bus: &InProcessBus, lanes: usize, lane_queue: usize) -> Shared {
        let config = DbgateConfig {
            database: DatabaseConfig {
                url: "sqlite::memory:".into(),
                ..DatabaseConfig::default()
            },
            lanes,
            lane_queue,
            ..DbgateConfig::default()
        };
        let store = Store::connect(&config.database).await.unwrap();
        Shared::new(Arc::new(store), broker(bus, ServiceKind::Dbgate), &config)
    }

    /// Occupies `key`'s lane until the returned `Notify` is notified.
    fn block_lane(shared: &Shared, key: LaneKey) -> Arc<Notify> {
        let release = Arc::new(Notify::new());
        let wait = Arc::clone(&release);
        let job = Job::new("blocker", None, async move { wait.notified().await });
        shared.lanes.reserve(key).unwrap().send(job);
        release
    }

    fn start(
        server: Broker,
        shared: Shared,
        shutdown: &CancellationToken,
    ) -> JoinHandle<Result<(), BrokerError>> {
        let shutdown = shutdown.clone();
        tokio::spawn(async move {
            subscribe(&server, shared, shutdown).await?.drain().await;
            Ok(())
        })
    }

    /// `player.save` is subscribed after `player.uid` and `player.load`, the other probes.
    async fn until_served(client: &Broker) {
        let route = client.route(&dbgate::PLAYER_SAVE);
        loop {
            match client.request(&route, &save(0), &Context::default()).await {
                Err(BrokerError::NoResponders { .. }) => tokio::task::yield_now().await,
                _ => return,
            }
        }
    }

    /// Every save sent before this one has been taken off the subject and queued.
    async fn settle(client: &Broker) {
        let route = client.route(&dbgate::PLAYER_SAVE);
        let invalid = client.request(&route, &save(0), &Context::default()).await;
        assert!(matches!(
            invalid,
            Err(BrokerError::Remote { status: FailStatus::BadRequest, .. })
        ));
    }

    fn save(version: u32) -> SavePlayerReq {
        SavePlayerReq {
            uid: 100_000_000,
            data_version: version,
            nickname: format!("v{version}"),
            level: 1,
            blob: SealedBlob::seal(BlobKind::Player, b"save")
                .unwrap()
                .as_bytes()
                .to_vec(),
            ..SavePlayerReq::default()
        }
    }

    const MAILBOX: u32 = 1;
    const OWNER: u32 = 100_000_000;

    /// `multi.save` is the last subject but one.
    ///
    /// A save without a blob is refused there.
    async fn until_multi_served(client: &Broker) {
        let route = client.route(&dbgate::MULTI_SAVE);
        let invalid = SaveMultiBlobReq::default();
        loop {
            match client.request(&route, &invalid, &Context::default()).await {
                Err(BrokerError::NoResponders { .. }) => tokio::task::yield_now().await,
                Err(BrokerError::Remote { status: FailStatus::BadRequest, .. }) => return,
                other => panic!("an empty multi save was answered {other:?}"),
            }
        }
    }

    /// A dbgate server, its state and a multi client on one bus.
    async fn serve_multi(lanes: usize) -> (Broker, Shared, Broker, CancellationToken) {
        let bus = InProcessBus::new();
        let shared = shared(&bus, lanes, 8).await;
        let (server, client) = (
            broker(&bus, ServiceKind::Dbgate),
            broker(&bus, ServiceKind::Multi),
        );
        (server, shared, client, CancellationToken::new())
    }

    fn multi_save(key: u32, version: u32) -> SaveMultiBlobReq {
        let blob = MultiBlob {
            kind: MAILBOX,
            owner: OWNER,
            key,
            data_version: version,
            blob: format!("v{version}").into_bytes(),
            ..MultiBlob::default()
        };
        SaveMultiBlobReq { blob: Some(blob), ..SaveMultiBlobReq::default() }
    }

    async fn load_multi(client: &Broker, keys: &[u32]) -> Vec<(u32, u32)> {
        let req = LoadMultiBlobsReq {
            kind: MAILBOX,
            owner: OWNER,
            keys: keys.to_vec(),
            ..LoadMultiBlobsReq::default()
        };
        let route = client.route(&dbgate::MULTI_LOAD);
        let reply = client.request(&route, &req, &Context::default()).await;
        let reply = reply.unwrap();
        assert_eq!(reply.retcode, SUCC);
        reply
            .blobs
            .iter()
            .map(|blob| (blob.key, blob.data_version))
            .collect()
    }

    #[tokio::test]
    async fn multi_blob_saves_for_one_owner_run_in_order() {
        let (server, shared, client, shutdown) = serve_multi(4).await;
        let release = block_lane(&shared, LaneKey::Multi { kind: MAILBOX, owner: OWNER });
        let store = Arc::clone(&shared.store);
        let served = start(server, shared, &shutdown);
        until_multi_served(&client).await;

        let route = client.route(&dbgate::MULTI_SAVE);
        let (first, second, third) = (multi_save(0, 1), multi_save(0, 2), multi_save(0, 3));
        let context = Context::default();
        let release_once_queued = async {
            until_multi_served(&client).await;
            let written = store.load_multi_blobs(1, OWNER, &[]).await.unwrap();
            assert!(written.is_empty(), "a save ran outside its owner's lane");
            release.notify_one();
        };
        let (first, second, third, ()) = tokio::join!(
            client.request(&route, &first, &context),
            client.request(&route, &second, &context),
            client.request(&route, &third, &context),
            release_once_queued
        );
        let results = [first, second, third].map(|reply| reply.unwrap().result);
        assert_eq!(results, [SaveResult::WRITTEN; 3]);
        assert_eq!(load_multi(&client, &[]).await, [(0, 3)]);
        shutdown.cancel();
        served.await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn a_saved_multi_blob_loads_back_by_owner_and_by_key() {
        let (server, shared, client, shutdown) = serve_multi(2).await;
        let served = start(server, shared, &shutdown);
        until_multi_served(&client).await;

        let route = client.route(&dbgate::MULTI_SAVE);
        for (key, version) in [(5, 1), (2, 1), (2, 2)] {
            let saved = client
                .request(&route, &multi_save(key, version), &Context::default())
                .await;
            assert_eq!(saved.unwrap().result, SaveResult::WRITTEN);
        }
        assert_eq!(load_multi(&client, &[]).await, [(2, 2), (5, 1)]);
        assert_eq!(load_multi(&client, &[5, 9]).await, [(5, 1)]);

        let req = LoadMultiBlobsReq {
            kind: MAILBOX,
            owner: OWNER,
            keys: vec![5],
            ..LoadMultiBlobsReq::default()
        };
        let load = client.route(&dbgate::MULTI_LOAD);
        let reply = client.request(&load, &req, &Context::default()).await;
        assert_eq!(reply.unwrap().blobs, [multi_save(5, 1).blob.unwrap()]);
        shutdown.cancel();
        served.await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn a_multi_blob_save_below_the_stored_version_is_stale_and_names_it() {
        let (server, shared, client, shutdown) = serve_multi(2).await;
        let served = start(server, shared, &shutdown);
        until_multi_served(&client).await;

        let route = client.route(&dbgate::MULTI_SAVE);
        let context = Context::default();
        for version in 1..=4 {
            let newer = client
                .request(&route, &multi_save(0, version), &context)
                .await;
            assert_eq!(newer.unwrap().result, SaveResult::WRITTEN);
        }
        let older = client.request(&route, &multi_save(0, 3), &context).await;
        let older = older.unwrap();
        assert_eq!(
            (older.retcode, older.result, older.stored_data_version),
            (SUCC, SaveResult::STALE, 4)
        );
        assert_eq!(load_multi(&client, &[0]).await, [(0, 4)]);
        shutdown.cancel();
        served.await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn a_resent_multi_blob_save_is_written_and_another_at_its_version_is_stale() {
        let (server, shared, client, shutdown) = serve_multi(2).await;
        let served = start(server, shared, &shutdown);
        until_multi_served(&client).await;

        let route = client.route(&dbgate::MULTI_SAVE);
        let context = Context::default();
        let first = client.request(&route, &multi_save(0, 1), &context).await;
        let resent = client.request(&route, &multi_save(0, 1), &context).await;
        assert_eq!(first.unwrap().result, SaveResult::WRITTEN);
        assert_eq!(resent.unwrap().result, SaveResult::WRITTEN);

        let mut other = multi_save(0, 1);
        other.blob.as_mut().unwrap().blob = b"other".to_vec();
        let other = client.request(&route, &other, &context).await.unwrap();
        assert_eq!(
            (other.retcode, other.result, other.stored_data_version),
            (SUCC, SaveResult::STALE, 1)
        );

        let load = client.route(&dbgate::MULTI_LOAD);
        let req = LoadMultiBlobsReq {
            kind: MAILBOX,
            owner: OWNER,
            ..LoadMultiBlobsReq::default()
        };
        let reply = client.request(&load, &req, &context).await.unwrap();
        assert_eq!(reply.blobs, [multi_save(0, 1).blob.unwrap()]);
        shutdown.cancel();
        served.await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn a_multi_blob_create_on_a_taken_key_is_stale_and_keeps_the_row() {
        let (server, shared, client, shutdown) = serve_multi(2).await;
        let served = start(server, shared, &shutdown);
        until_multi_served(&client).await;

        let route = client.route(&dbgate::MULTI_CREATE);
        let context = Context::default();
        let created = client.request(&route, &multi_save(0, 1), &context).await;
        assert_eq!(created.unwrap().result, SaveResult::WRITTEN);
        let mut theirs = multi_save(0, 1);
        theirs.blob.as_mut().unwrap().blob = b"theirs".to_vec();
        let taken = client.request(&route, &theirs, &context).await.unwrap();
        assert_eq!(
            (taken.retcode, taken.result, taken.stored_data_version),
            (SUCC, SaveResult::STALE, 1)
        );

        let load = client.route(&dbgate::MULTI_LOAD);
        let req = LoadMultiBlobsReq {
            kind: MAILBOX,
            owner: OWNER,
            ..LoadMultiBlobsReq::default()
        };
        let reply = client.request(&load, &req, &context).await.unwrap();
        assert_eq!(reply.blobs, [multi_save(0, 1).blob.unwrap()]);
        shutdown.cancel();
        served.await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn deleting_a_multi_blob_at_another_version_keeps_it() {
        let (server, shared, client, shutdown) = serve_multi(2).await;
        let served = start(server, shared, &shutdown);
        until_multi_served(&client).await;

        let context = Context::default();
        let save = client.route(&dbgate::MULTI_SAVE);
        for version in 1..=2 {
            let saved = client
                .request(&save, &multi_save(7, version), &context)
                .await;
            assert_eq!(saved.unwrap().result, SaveResult::WRITTEN);
        }

        let route = client.route(&dbgate::MULTI_DELETE);
        let req = DeleteMultiBlobReq {
            kind: MAILBOX,
            owner: OWNER,
            key: 7,
            data_version: 1,
            ..DeleteMultiBlobReq::default()
        };
        let behind = client.request(&route, &req, &context).await.unwrap();
        assert_eq!((behind.retcode, behind.deleted), (SUCC, false));
        assert_eq!(load_multi(&client, &[]).await, [(7, 2)]);
        shutdown.cancel();
        served.await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn deleting_a_multi_blob_twice_reports_false_the_second_time() {
        let (server, shared, client, shutdown) = serve_multi(2).await;
        let served = start(server, shared, &shutdown);
        until_multi_served(&client).await;

        let context = Context::default();
        let save = client.route(&dbgate::MULTI_SAVE);
        let saved = client.request(&save, &multi_save(7, 1), &context).await;
        assert_eq!(saved.unwrap().result, SaveResult::WRITTEN);

        let route = client.route(&dbgate::MULTI_DELETE);
        let req = DeleteMultiBlobReq {
            kind: MAILBOX,
            owner: OWNER,
            key: 7,
            data_version: 1,
            ..DeleteMultiBlobReq::default()
        };
        let first = client.request(&route, &req, &context).await.unwrap();
        let second = client.request(&route, &req, &context).await.unwrap();
        assert_eq!((first.retcode, first.deleted), (SUCC, true));
        assert_eq!((second.retcode, second.deleted), (SUCC, false));
        assert!(load_multi(&client, &[]).await.is_empty());
        shutdown.cancel();
        served.await.unwrap().unwrap();
    }

    async fn serve_plugin_kv() -> (
        Broker,
        JoinHandle<Result<(), BrokerError>>,
        CancellationToken,
    ) {
        let bus = InProcessBus::new();
        let shared = shared(&bus, 2, 8).await;
        serve_plugin_kv_on(&bus, shared).await
    }

    /// A game client of a dbgate on `shared` whose `plugin.kv`, the last subject, is served.
    async fn serve_plugin_kv_on(
        bus: &InProcessBus,
        shared: Shared,
    ) -> (
        Broker,
        JoinHandle<Result<(), BrokerError>>,
        CancellationToken,
    ) {
        let (server, client) = (
            broker(bus, ServiceKind::Dbgate),
            broker(bus, ServiceKind::Game),
        );
        let shutdown = CancellationToken::new();
        let served = start(server, shared, &shutdown);

        let route = client.route(&dbgate::PLUGIN_KV);
        loop {
            match client
                .request(&route, &PluginKvReq::default(), &Context::default())
                .await
            {
                Err(BrokerError::NoResponders { .. }) => tokio::task::yield_now().await,
                Err(BrokerError::Remote { status: FailStatus::BadRequest, .. }) => break,
                other => panic!("a kv call without a plugin was answered {other:?}"),
            }
        }

        (client, served, shutdown)
    }

    fn kv(op: PluginKvOp, key: &str, value: Option<&[u8]>, expected: Option<u64>) -> PluginKvReq {
        PluginKvReq {
            plugin: "login_guard".into(),
            op,
            key: key.into(),
            value: value.map(<[u8]>::to_vec),
            expected,
            ..PluginKvReq::default()
        }
    }

    async fn call(client: &Broker, req: &PluginKvReq) -> PluginKvRsp {
        let route = client.route(&dbgate::PLUGIN_KV);
        client
            .request(&route, req, &Context::default())
            .await
            .unwrap()
    }

    fn entry(key: &str, value: &[u8], version: u64) -> PluginKvEntry {
        PluginKvEntry {
            key: key.into(),
            value: value.to_vec(),
            version,
            ..PluginKvEntry::default()
        }
    }

    #[tokio::test]
    async fn a_plugin_kv_put_reads_back_lists_and_fans_out() {
        let (client, served, shutdown) = serve_plugin_kv().await;
        let changes = client.topic(&dbgate::PLUGIN_KV_CHANGED);
        let mut changes = client.subscribe(&changes, Delivery::Fanout).await.unwrap();

        let put = call(&client, &kv(PluginKvOp::PUT, "ip/1", Some(b"3"), None)).await;
        let got = call(&client, &kv(PluginKvOp::GET, "ip/1", None, None)).await;
        let listed = call(&client, &kv(PluginKvOp::LIST, "ip/", None, None)).await;
        let changed = changes.next().await.unwrap().message;

        assert_eq!(put.result, PluginKvResult::OK);
        let version = got.entries[0].version;
        assert_eq!(got.entries, [entry("ip/1", b"3", version)]);
        assert_eq!(listed.entries, got.entries);
        assert_eq!(
            (changed.plugin.as_str(), changed.key.as_str()),
            ("login_guard", "ip/1")
        );
        assert_eq!(
            (changed.value, changed.version),
            (Some(b"3".to_vec()), version)
        );
        shutdown.cancel();
        served.await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn a_plugin_kv_cas_writes_only_at_the_expected_version() {
        let (client, served, shutdown) = serve_plugin_kv().await;
        call(&client, &kv(PluginKvOp::PUT, "n", Some(b"1"), None)).await;
        let read = call(&client, &kv(PluginKvOp::GET, "n", None, None)).await;
        let version = read.entries[0].version;

        let stale = call(&client, &kv(PluginKvOp::CAS, "n", Some(b"2"), Some(9))).await;
        let absent = call(&client, &kv(PluginKvOp::CAS, "n", Some(b"2"), None)).await;
        let current = call(
            &client,
            &kv(PluginKvOp::CAS, "n", Some(b"2"), Some(version)),
        )
        .await;
        let removed = call(&client, &kv(PluginKvOp::DELETE, "n", None, None)).await;
        let got = call(&client, &kv(PluginKvOp::GET, "n", None, None)).await;

        assert_eq!(stale.result, PluginKvResult::LOST);
        assert_eq!(absent.result, PluginKvResult::LOST);
        assert_eq!(current.result, PluginKvResult::OK);
        assert_eq!(removed.result, PluginKvResult::OK);
        assert!(got.entries.is_empty());
        shutdown.cancel();
        served.await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn a_plugin_kv_call_is_served_while_every_player_lane_is_busy() {
        let bus = InProcessBus::new();
        let shared = shared(&bus, 1, 8).await;
        let release = block_lane(&shared, LaneKey::Unkeyed(0));
        let (client, served, shutdown) = serve_plugin_kv_on(&bus, shared).await;

        let put = call(&client, &kv(PluginKvOp::PUT, "k", Some(b"v"), None)).await;
        let listed = call(&client, &kv(PluginKvOp::LIST, "", None, None)).await;

        assert_eq!(put.result, PluginKvResult::OK);
        assert_eq!(listed.entries.len(), 1);
        release.notify_one();
        shutdown.cancel();
        served.await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn a_plugin_kv_value_over_64_kib_is_refused_as_bad_request() {
        let (client, served, shutdown) = serve_plugin_kv().await;
        let value = vec![0; PLUGIN_KV_MAX_VALUE_BYTES + 1];

        let route = client.route(&dbgate::PLUGIN_KV);
        let req = kv(PluginKvOp::PUT, "big", Some(&value), None);
        let result = client.request(&route, &req, &Context::default()).await;

        let Err(BrokerError::Remote { status, .. }) = result else {
            panic!("a value past the cap was stored");
        };
        assert_eq!(status, FailStatus::BadRequest);
        shutdown.cancel();
        served.await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn a_request_failing_validation_is_answered_with_bad_request() {
        let bus = InProcessBus::new();
        let (server, client) = (
            broker(&bus, ServiceKind::Dbgate),
            broker(&bus, ServiceKind::Game),
        );
        let shutdown = CancellationToken::new();
        let served = start(server, shared(&bus, 2, 8).await, &shutdown);
        until_served(&client).await;

        let route = client.route(&dbgate::PLAYER_LOAD);
        let result = client
            .request(&route, &LoadPlayerReq::default(), &Context::default())
            .await;
        let Err(BrokerError::Remote { status, error, .. }) = result else {
            panic!("uid 0 was accepted");
        };
        assert_eq!((status, error.as_str()), (FailStatus::BadRequest, "uid 0"));
        shutdown.cancel();
        served.await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn a_subject_refuses_a_kind_its_table_row_does_not_name() {
        let bus = InProcessBus::new();
        let (server, game) = (
            broker(&bus, ServiceKind::Dbgate),
            broker(&bus, ServiceKind::Game),
        );
        let shutdown = CancellationToken::new();
        let served = start(server, shared(&bus, 2, 8).await, &shutdown);
        until_served(&game).await;

        let route = game.route(&dbgate::PLAYER_DELETE);
        let req = UidReq { uid: 100_000_000, ..UidReq::default() };
        let result = game.request(&route, &req, &Context::default()).await;
        let Err(BrokerError::Remote { status, error, .. }) = result else {
            panic!("a game deleted a player");
        };
        assert_eq!(
            (status, error.as_str()),
            (FailStatus::BadRequest, "game may not call player.delete")
        );
        shutdown.cancel();
        served.await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn a_full_lane_is_answered_unavailable() {
        let bus = InProcessBus::new();
        let (server, client) = (
            broker(&bus, ServiceKind::Dbgate),
            broker(&bus, ServiceKind::Game),
        );
        let shared = shared(&bus, 1, 1).await;
        let release = block_lane(&shared, LaneKey::Unkeyed(0));
        tokio::task::yield_now().await;
        let filler = Job::new("filler", None, async {});
        shared
            .lanes
            .reserve(LaneKey::Unkeyed(0))
            .unwrap()
            .send(filler);
        let shutdown = CancellationToken::new();
        let served = start(server, shared, &shutdown);
        until_served(&client).await;

        let route = client.route(&dbgate::PLAYER_SAVE);
        let result = client.request(&route, &save(1), &Context::default()).await;
        assert!(matches!(
            result,
            Err(BrokerError::Remote { status: FailStatus::Unavailable, .. })
        ));
        release.notify_one();
        shutdown.cancel();
        served.await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn an_older_save_queued_behind_a_newer_one_is_superseded() {
        let bus = InProcessBus::new();
        let (server, client) = (
            broker(&bus, ServiceKind::Dbgate),
            broker(&bus, ServiceKind::Game),
        );
        let shared = shared(&bus, 1, 8).await;
        let release = block_lane(&shared, LaneKey::Unkeyed(0));
        let shutdown = CancellationToken::new();
        let served = start(server, shared, &shutdown);
        until_served(&client).await;

        let route = client.route(&dbgate::PLAYER_SAVE);
        let (first, second, context) = (save(1), save(2), Context::default());
        let older = client.request(&route, &first, &context);
        let newer = client.request(&route, &second, &context);
        let release_once_queued = async {
            settle(&client).await;
            release.notify_one();
        };
        let (older, newer, ()) = tokio::join!(older, newer, release_once_queued);
        assert_eq!(older.unwrap().result, SaveResult::SUPERSEDED);
        assert_eq!(newer.unwrap().result, SaveResult::WRITTEN);
        shutdown.cancel();
        served.await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn shutdown_unsubscribes_before_draining() {
        let bus = InProcessBus::new();
        let (server, client) = (
            broker(&bus, ServiceKind::Dbgate),
            broker(&bus, ServiceKind::Game),
        );
        let shared = shared(&bus, 1, 8).await;
        let release = block_lane(&shared, LaneKey::Unkeyed(0));
        let shutdown = CancellationToken::new();
        let served = start(server, shared, &shutdown);
        until_served(&client).await;

        let route = client.route(&dbgate::PLAYER_SAVE);
        let (first, context) = (save(1), Context::default());
        let queued = client.request(&route, &first, &context);
        let shut_down_while_queued = async {
            settle(&client).await;
            shutdown.cancel();
            let load = client.route(&dbgate::PLAYER_LOAD);
            let invalid = LoadPlayerReq::default();
            // A probe taken off the subject as the listener stops is never answered.
            let probe_timeout = Duration::from_millis(50);
            loop {
                let probe = client.request_with_timeout(&load, &invalid, &context, probe_timeout);
                match probe.await {
                    Err(BrokerError::NoResponders { .. }) => break,
                    _ => tokio::task::yield_now().await,
                }
            }
            let draining = !served.is_finished();
            release.notify_one();
            draining
        };
        let (queued, draining) = tokio::join!(queued, shut_down_while_queued);
        assert!(draining, "serve returned before its queued save ran");
        assert_eq!(queued.unwrap().result, SaveResult::WRITTEN);
        served.await.unwrap().unwrap();
    }
}
