//! One login attempt per session: the request, the commit at node, the load, the world.

use std::collections::BTreeMap;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use metrics::counter;
use open_shen_data::{DataVersion, OfflineOpRow};
use open_shen_ecs::prelude::{PersistError, ProtocolVersion, WorldKind, WorldRole};
use open_shen_proto::Packet;
use open_shen_proto::game::PlayerLoginReq;
use open_shen_transport::catalogue::node;
use open_shen_transport::proto::{CommitOutcome, LoginCommitReq, PlayerPresence};
use open_shen_transport::tunnel::{OutFrame, OutboundBatch};
use open_shen_transport::{BrokerError, Context, HotfixConfig, OperatorKey};
use open_shen_types::{BlockId, ClientSeq, CloseReason, PermissionSet, Retcode, Uid, UnixMillis};
use tokio::sync::mpsc;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;
use tracing::{debug, info, warn};

use super::account;
use super::enter::{LoginInput, TransferEnter, TransferEntry, enter_world, login_rsp, rebind};
use super::load::{LoadedBlock, LoadedPlayer, load};
use super::node::{publish_abort, publish_status_on, status};
use super::{LoginEpoch, OnlineEntry, Opened, lock};
use crate::coop::{self, Admission, Target};
use crate::runtime::{RuntimeEnv, SessionRef, WorldError, WorldHandle, WorldKey};
use crate::save::envelope::{BlockGroups, EnvelopeError};
use crate::save::{SaveVersions, offline};

const COMMIT_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, thiserror::Error)]
pub enum LoginError {
    #[error("login superseded by epoch {0}")]
    Superseded(u64),
    #[error("broker: {0}")]
    Broker(#[from] BrokerError),
    #[error("dbgate refused the load with retcode {0}")]
    LoadRefused(i32),
    #[error("save: {0}")]
    Decode(#[from] EnvelopeError),
    #[error("the save decode task failed")]
    DecodeTask,
    #[error("restore: {0}")]
    Restore(#[from] PersistError),
    #[error("world: {0}")]
    World(#[from] WorldError),
    #[error("the player left before the rebind")]
    NotHere,
    #[error("session closed: {0:?}")]
    Closed(CloseReason),
    #[error("login timed out")]
    Timeout,
    /// sdk's own retcode, logged, with the client getting `account::client_retcode` of it.
    #[error("sdk refused the account with retcode {}", .0.0)]
    AccountClosed(Retcode),
}

impl LoginError {
    /// `LOGIN_DB_FAIL` for a load, `LOGIN_INIT_FAIL` for a decode or restore.
    ///
    /// `None` only closes.
    pub fn retcode(&self) -> Option<Retcode> {
        match self {
            Self::Broker(_) | Self::LoadRefused(_) => Some(Retcode::LOGIN_DB_FAIL),
            Self::Decode(_) | Self::DecodeTask | Self::Restore(_) | Self::World(_) => {
                Some(Retcode::LOGIN_INIT_FAIL)
            }
            Self::AccountClosed(sdk) => Some(account::client_retcode(*sdk)),
            Self::Superseded(_) | Self::NotHere | Self::Closed(_) | Self::Timeout => None,
        }
    }

    fn label(&self) -> &'static str {
        match self {
            Self::Superseded(_) => "superseded",
            Self::Broker(_) | Self::LoadRefused(_) => "db_fail",
            Self::Decode(_) | Self::DecodeTask | Self::Restore(_) | Self::World(_) => "init_fail",
            Self::NotHere | Self::Closed(_) => "closed",
            Self::Timeout => "timeout",
            Self::AccountClosed(_) => "account_closed",
        }
    }
}

pub(crate) struct Attempt {
    pub env: RuntimeEnv,
    pub session: SessionRef,
    pub opened: Opened,
    pub operator: Option<Arc<OperatorKey>>,
    /// One trace for the login's broker messages, the gate session's when it sent one.
    pub context: Context,
    pub hotfix: Option<HotfixConfig>,
    pub protocol_version: ProtocolVersion,
    pub frames: mpsc::Receiver<(ClientSeq, Packet)>,
    pub closed: CancellationToken,
    pub reason: Arc<Mutex<Option<CloseReason>>>,
    pub kick: Arc<Mutex<Option<CloseReason>>>,
    pub granted: Arc<Mutex<Option<PermissionSet>>>,
    pub account_updated_at: Arc<AtomicU64>,
    pub committed: Arc<AtomicBool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Entered {
    Loaded,
    Rebound,
}

/// Where an attempt failed: before its commit node still holds a pending login to abort.
struct Failure {
    error: LoginError,
    commit: Commit,
    req_seq: Option<ClientSeq>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Commit {
    Before,
    Done,
}

pub(crate) async fn drive(attempt: Attempt) {
    let (env, session, opened) = (attempt.env.clone(), attempt.session.clone(), attempt.opened);
    let context = attempt.context.clone();
    let result = run(attempt).await;
    env.login.forget_attempt(&session);

    let label = match &result {
        Ok(Entered::Loaded) => "ok",
        Ok(Entered::Rebound) => "rebind",
        Err(failure) => failure.error.label(),
    };

    counter!("open_shen_game_logins_total", "result" => label).increment(1);

    match result {
        Ok(entered) => info!("player {} logged in ({entered:?})", opened.uid.0),
        Err(failure) => fail(&env, &session, opened, &context, failure),
    }
}

async fn run(attempt: Attempt) -> Result<Entered, Failure> {
    let Attempt {
        env,
        session,
        opened,
        operator,
        context,
        hotfix,
        protocol_version,
        mut frames,
        closed,
        reason,
        kick,
        granted,
        account_updated_at,
        committed: committed_flag,
    } = attempt;

    let uid = opened.uid;
    let deadline = Instant::now() + env.login.config.login_timeout();
    let window = Window { closed: &closed, reason: &reason, deadline };
    let uncommitted = |error| Failure { error, commit: Commit::Before, req_seq: None };

    // Step 1: Read the login request and check the account with sdk.
    let (req_seq, req, permissions) = read_and_check(
        &env,
        &opened,
        &context,
        &account_updated_at,
        &mut frames,
        &window,
    )
    .await?;

    // Step 2: Wait for the uid lock, then commit the login at node.
    let uid_lock = env.login.uid_lock(uid);
    let locked = Box::pin(async { Ok(uid_lock.lock_owned().await) });
    let _locked = before_commit(locked, &window).await.map_err(uncommitted)?;
    if closed.is_cancelled() {
        return Err(uncommitted(closed_error(&reason)));
    }

    // Not raced against a close: node's answer, not the session, says which epoch is current.
    commit(&env, uid, opened.epoch, deadline, &context)
        .await
        .map_err(|error| Failure {
            error,
            commit: Commit::Before,
            req_seq: Some(req_seq),
        })?;

    committed_flag.store(true, Ordering::Relaxed);

    let committed = |error| Failure {
        error,
        commit: Commit::Done,
        req_seq: Some(req_seq),
    };

    let input = |world: WorldHandle| LoginInput {
        uid,
        session: session.clone(),
        world,
        epoch: opened.epoch,
        account: opened.account,
        permissions: permissions.clone(),
        created_at: UnixMillis(0),
        req_seq,
        req: req.clone(),
        is_new: false,
        envelope: Arc::default(),
        versions: SaveVersions::default(),
        blocks: Vec::new(),
        emptied: Vec::new(),
        from_wait: None,
        kick: kick.clone(),
        granted: granted.clone(),
        account_updated_at: account_updated_at.clone(),
        hotfix: hotfix.clone(),
        protocol_version: protocol_version.clone(),
        offline_ops: Vec::new(),
        transfer: None,
        operator: operator.clone(),
    };

    // Step 3: Enter the world, rebinding a player already here.
    enter_player(&env, uid, opened.transfer, &context, input)
        .await
        .map_err(committed)
}

/// Reads the login request and checks its account, both before the commit.
async fn read_and_check(
    env: &RuntimeEnv,
    opened: &Opened,
    context: &Context,
    account_updated_at: &AtomicU64,
    frames: &mut mpsc::Receiver<(ClientSeq, Packet)>,
    window: &Window<'_>,
) -> Result<(ClientSeq, PlayerLoginReq, PermissionSet), Failure> {
    let uncommitted = |error| Failure { error, commit: Commit::Before, req_seq: None };

    let timeout = env.login.config.login_req_timeout();
    let request = Box::pin(wait_for_request(frames, timeout));
    let (req_seq, req) = before_commit(request, window).await.map_err(uncommitted)?;

    let checked = account::check(env, opened.account, context, account_updated_at);
    let checked = Box::pin(async { Ok(checked.await) });
    let checked = before_commit(checked, window).await.map_err(uncommitted)?;
    let permissions = match checked {
        Ok(permissions) => permissions,
        Err(retcode) => {
            return Err(Failure {
                error: LoginError::AccountClosed(retcode),
                commit: Commit::Before,
                req_seq: Some(req_seq),
            });
        }
    };

    Ok((req_seq, req, permissions))
}

/// Rebinds a player already here, else loads the player and enters its world.
async fn enter_player(
    env: &RuntimeEnv,
    uid: Uid,
    transfer: Option<Target>,
    context: &Context,
    input: impl Fn(WorldHandle) -> LoginInput,
) -> Result<Entered, LoginError> {
    // Step 1: Rebind a player already here.
    if let Some(online) = env.login.locator.get(uid) {
        let rebinding = LoginInput {
            created_at: online.created_at,
            ..input(online.world.clone())
        };

        if rebind_online(&online, rebinding, uid).await? {
            return Ok(Entered::Rebound);
        }
    }

    // Step 2: Load the player and its offline ops.
    let (loaded, offline_ops) = load_player(env, uid, context).await?;

    // Step 3: Enter the world.
    let entry = match transfer {
        None => Entry::fresh(env.directory.get_or_start(big(uid), env)),
        Some(target) => Entry::admitted(target, coop::admit(env, uid, target).await),
    };

    let (versions, blocks, emptied) = split_blocks(loaded.version, loaded.blocks);

    let entering = LoginInput {
        created_at: loaded.created_at,
        is_new: loaded.is_new,
        envelope: loaded.envelope,
        versions,
        blocks,
        emptied,
        from_wait: loaded.from_wait,
        offline_ops,
        transfer: entry.transfer,
        ..input(entry.world.clone())
    };

    // Sent at once: a handle held across a whole idle window can find its world gone.
    match entry.world.run(move |cx| enter_world(cx, entering)).await {
        Ok(Ok(())) => {}
        Ok(Err(error)) => return Err(error),
        Err(error) => return Err(error.into()),
    }

    Ok(Entered::Loaded)
}

/// Rebinds the login to the player already online.
///
/// `false` when the player left before the rebind and a load follows.
async fn rebind_online(
    online: &OnlineEntry,
    rebinding: LoginInput,
    uid: Uid,
) -> Result<bool, LoginError> {
    match online.world.run(move |cx| rebind(cx, rebinding)).await {
        Ok(Ok(())) => return Ok(true),
        Ok(Err(LoginError::NotHere)) => {
            debug!("player {} left before the rebind, loading instead", uid.0);
        }
        Err(WorldError::Gone(_)) => {
            // Its leave fills the save-wait cache; loading sooner reads dbgate's older row.
            online.world.finished().await;
            debug!("player {} left a stopped world, loading instead", uid.0);
        }
        Ok(Err(error)) => return Err(error),
        Err(error) => return Err(error.into()),
    }

    Ok(false)
}

/// Loads the player's blocks and offline ops, shutting down a stale world still holding the uid.
async fn load_player(
    env: &RuntimeEnv,
    uid: Uid,
    context: &Context,
) -> Result<(LoadedPlayer, Vec<OfflineOpRow>), LoginError> {
    let loaded = load(&env.broker, &env.login.waits, uid, context).await?;

    let cursor = offline::cursor_in(&loaded.envelope);
    let offline_ops = offline::list(&env.broker, uid, cursor, context).await?;

    // Left running since the owner went offline, its blocks may be older than dbgate's rows.
    if loaded.from_wait.is_none()
        && let Some(stale) = env.directory.get(big(uid))
    {
        stale.shutdown().await;
    }

    Ok((loaded, offline_ops))
}

/// The versions to track, the groups to restore and the blocks emptied over a row dbgate holds.
fn split_blocks(
    player: DataVersion,
    loaded: BTreeMap<BlockId, LoadedBlock>,
) -> (SaveVersions, Vec<(BlockId, BlockGroups)>, Vec<BlockId>) {
    let mut versions = SaveVersions { player, ..SaveVersions::default() };
    let mut blocks = Vec::with_capacity(loaded.len());
    let mut emptied = Vec::new();
    for (block, loaded) in loaded {
        versions.blocks.insert(block, loaded.version);
        blocks.push((block, loaded.groups));
        if loaded.dirty {
            emptied.push(block);
        }
    }

    (versions, blocks, emptied)
}

fn big(uid: Uid) -> WorldKey {
    WorldKey { kind: WorldKind::Big, owner: uid }
}

/// The world a loaded player enters, and how, for a fresh login or a transfer.
struct Entry {
    world: WorldHandle,
    transfer: Option<TransferEntry>,
}

impl Entry {
    fn fresh(world: WorldHandle) -> Self {
        Self { world, transfer: None }
    }

    fn admitted(target: Target, admission: Admission) -> Self {
        let (world, role, enter) = match admission {
            Admission::Join { world, role, arrival } => {
                (world, role, TransferEnter::Arrival(arrival))
            }
            Admission::Fallback { world, retcode } => {
                (world, WorldRole::Owner, TransferEnter::Fallback(retcode))
            }
        };

        let transfer = TransferEntry { target, role, enter };

        Self { world, transfer: Some(transfer) }
    }
}

type Step<'a, T> = Pin<Box<dyn Future<Output = Result<T, LoginError>> + Send + 'a>>;

/// What ends an attempt before its commit: a closed session or the login timeout.
struct Window<'a> {
    closed: &'a CancellationToken,
    reason: &'a Mutex<Option<CloseReason>>,
    deadline: Instant,
}

/// Until the commit, a closed session or the login timeout ends the attempt.
async fn before_commit<T>(step: Step<'_, T>, window: &Window<'_>) -> Result<T, LoginError> {
    tokio::select! {
        biased;
        () = window.closed.cancelled() => Err(closed_error(window.reason)),
        () = tokio::time::sleep_until(window.deadline) => Err(LoginError::Timeout),
        result = step => result,
    }
}

fn closed_error(reason: &Mutex<Option<CloseReason>>) -> LoginError {
    LoginError::Closed((*lock(reason)).unwrap_or(CloseReason::ClientClose))
}

async fn wait_for_request(
    frames: &mut mpsc::Receiver<(ClientSeq, Packet)>,
    timeout: Duration,
) -> Result<(ClientSeq, PlayerLoginReq), LoginError> {
    let deadline = Instant::now() + timeout;
    loop {
        let next = tokio::time::timeout_at(deadline, frames.recv()).await;
        let Ok(Some((seq, packet))) = next else {
            return Err(LoginError::Timeout);
        };

        match PlayerLoginReq::try_from(packet) {
            Ok(req) => return Ok((seq, req)),
            Err(other) => debug!("{} before PlayerLoginReq, dropped", other.kind().name()),
        }
    }
}

/// Asks again after a timeout while `deadline` allows, as node answers a retry `COMMITTED`.
async fn commit(
    env: &RuntimeEnv,
    uid: Uid,
    epoch: LoginEpoch,
    deadline: Instant,
    context: &Context,
) -> Result<(), LoginError> {
    loop {
        match ask_commit(env, uid, epoch, context).await {
            Err(LoginError::Broker(BrokerError::Timeout { .. }))
                if Instant::now() + COMMIT_TIMEOUT <= deadline =>
            {
                debug!("commit of {} timed out, asking again", uid.0);
            }
            result => return result,
        }
    }
}

async fn ask_commit(
    env: &RuntimeEnv,
    uid: Uid,
    epoch: LoginEpoch,
    context: &Context,
) -> Result<(), LoginError> {
    let request = LoginCommitReq {
        uid: uid.0,
        login_epoch: epoch.get(),
        ..LoginCommitReq::default()
    };

    let route = env.broker.route(&node::LOGIN_COMMIT);
    let rsp = env
        .broker
        .request_with_timeout(&route, &request, context, COMMIT_TIMEOUT)
        .await?;

    match rsp.outcome {
        CommitOutcome::COMMITTED => Ok(()),
        _ => Err(LoginError::Superseded(rsp.current_epoch)),
    }
}

/// Answers and closes the session, then tells node: an abort before the commit, else a status.
fn fail(
    env: &RuntimeEnv,
    session: &SessionRef,
    opened: Opened,
    context: &Context,
    failure: Failure,
) {
    let Failure { error, commit, req_seq } = failure;
    let uid = opened.uid;

    let close = match &error {
        LoginError::Closed(reason) => *reason,
        LoginError::Timeout => CloseReason::LoginUnfinished,
        LoginError::Superseded(_) => CloseReason::ServerRelogin,
        _ => CloseReason::ServerKick,
    };

    if let (Some(retcode), Some(seq)) = (error.retcode(), req_seq) {
        let rsp: Packet = login_rsp(retcode.0, false, DataVersion(0)).into();
        let mut batch = OutboundBatch::default();
        batch.frames(session.key.session, &[OutFrame::encode(&rsp, seq)]);
        if let Err(error) = session.tunnel.send(batch) {
            debug!("login failure response not sent: {error}");
        }
    }

    env.sessions.kick_session(session, close);

    match error {
        LoginError::Closed(_) | LoginError::Timeout | LoginError::NotHere => {
            debug!("login of {} ended: {error}", uid.0)
        }
        LoginError::Superseded(_) => info!("login of {} ended: {error}", uid.0),
        _ => warn!("login of {} failed: {error}", uid.0),
    }

    if matches!(error, LoginError::AccountClosed(_)) {
        account::kick_account(env, opened.account);
    }

    if commit == Commit::Before {
        if !matches!(error, LoginError::Superseded(_)) {
            publish_abort(env, uid, opened.epoch, context);
        }
        return;
    }

    if env.login.locator.get(uid).is_some() {
        return;
    }

    let presence = if env.login.waits.set_epoch(uid, opened.epoch) {
        PlayerPresence::SAVE_WAIT
    } else {
        PlayerPresence::OFFLINE
    };

    let status = status(uid, presence, opened.epoch, None);
    publish_status_on(env, status, context);
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use open_shen_data::SealedBlob;
    use open_shen_ecs::prelude::{LastPing, PlayerIndex, SaveEnvelope, WallClock};
    use open_shen_transport::TraceId;
    use open_shen_transport::proto::{
        AccountInfo, BlockData, LoadPlayerRsp, LoginCommitRsp, TunnelSessionOpen,
    };
    use open_shen_types::{BlockId, GroupId};
    use open_shen_world_group::persist::BlockStore;

    use super::*;
    use crate::config::LoginSaveConfig;
    use crate::login::ping::PingClock;
    use crate::proto::{PartData, PlayerData};
    use crate::runtime::testing::{Harness, LEVEL, Sent, login_registry, until};
    use crate::runtime::{Route, WorldCx};
    use crate::save::envelope::{BlockGroups, seal_block, seal_player};
    use crate::save::wait::SaveWaitEntry;

    async fn harness() -> Harness {
        Harness::new(login_registry(), LoginSaveConfig::default()).await
    }

    #[tokio::test(start_paused = true)]
    async fn a_new_player_logs_in_and_gets_the_login_response_last() {
        let mut harness = harness().await;
        harness.start_login(7, 10001);
        assert_eq!(harness.node.commit().await, 10001);
        assert_eq!(harness.answer_load(None, 0).await, 10001);
        let (rsp, seq) = harness.gate.login_rsp(7).await;
        assert_eq!((rsp.retcode, rsp.is_new_player, seq), (0, true, 1));
        let route = harness.env.sessions.route(harness.gate.key(7));
        assert!(matches!(
            route,
            Some(Route::InWorld { uid: Uid(10001), .. })
        ));
        assert!(harness.env.login.locator.get(Uid(10001)).is_some());
        harness.shutdown().await;
    }

    fn standing(banned_until_ms: u64, deleted_at_ms: u64) -> AccountInfo {
        AccountInfo {
            account_id: 10001,
            banned_until_ms,
            deleted_at_ms,
            ..AccountInfo::default()
        }
    }

    /// Refused with `retcode` and `ServerKick`, aborted, never committed.
    async fn refused_before_commit(harness: &mut Harness, retcode: Retcode) {
        let (rsp, seq) = harness.gate.login_rsp(7).await;
        assert_eq!((rsp.retcode, seq), (retcode.0, 1));
        assert_eq!(harness.gate.closed(7).await, CloseReason::ServerKick);
        let abort = harness.node.next_abort().await;
        assert_eq!((abort.uid, abort.login_epoch), (10001, 7));
        let commit = tokio::time::timeout(Duration::from_secs(1), harness.node.next_commit());
        assert!(commit.await.is_err(), "node was not asked to commit");
        assert!(harness.env.login.locator.get(Uid(10001)).is_none());
    }

    #[tokio::test(start_paused = true)]
    async fn a_banned_account_is_refused_before_the_commit() {
        let mut harness = harness().await;
        let mut sdk = harness.sdk().await;
        harness.start_login(7, 10001);
        assert_eq!(sdk.answer(standing(u64::MAX, 0)).await, 10001);
        refused_before_commit(&mut harness, Retcode::BLACK_UID).await;
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_deleted_account_is_refused_before_the_commit() {
        let mut harness = harness().await;
        let mut sdk = harness.sdk().await;
        harness.start_login(7, 10001);
        sdk.answer(standing(0, 5)).await;
        refused_before_commit(&mut harness, Retcode::ACCOUNT_VEIRFY_ERROR).await;
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn an_account_sdk_refuses_is_refused_before_the_commit() {
        let refusals = [
            (Retcode::ACCOUNT_NOT_EXIST, Retcode::ACCOUNT_VEIRFY_ERROR),
            (Retcode::ACCOUNT_FREEZE, Retcode::BLACK_UID),
        ];
        for (refusal, answered) in refusals {
            let mut harness = harness().await;
            let mut sdk = harness.sdk().await;
            harness.start_login(7, 10001);
            sdk.refuse(refusal).await;
            refused_before_commit(&mut harness, answered).await;
            harness.shutdown().await;
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_ban_refusal_kicks_the_player_already_online() {
        let mut harness = harness().await;
        let mut sdk = harness.sdk().await;
        harness.start_login(8, 10001);
        sdk.answer(standing(0, 0)).await;
        harness.node.commit().await;
        harness.answer_load(None, 0).await;
        harness.gate.login_rsp(8).await;
        harness.start_login(7, 10001);
        sdk.answer(standing(u64::MAX, 0)).await;
        let (rsp, _) = harness.gate.login_rsp(7).await;
        assert_eq!(rsp.retcode, Retcode::BLACK_UID.0);
        assert_eq!(harness.gate.closed(8).await, CloseReason::ServerKick);
        until(|| harness.env.login.locator.get(Uid(10001)).is_none()).await;
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_second_login_of_a_uid_asks_sdk_while_the_first_holds_the_uid_lock() {
        let mut harness = harness().await;
        let mut sdk = harness.sdk().await;
        harness.start_login(7, 10001);
        sdk.answer(standing(0, 0)).await;
        let first = harness.node.next_commit().await;
        harness.start_login(8, 10001);
        let second = tokio::time::timeout(Duration::from_secs(1), sdk.next()).await;
        assert!(second.is_ok(), "the second login asked sdk at once");
        drop(first);
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn an_account_in_good_standing_logs_in() {
        let mut harness = harness().await;
        let mut sdk = harness.sdk().await;
        harness.start_login(7, 10001);
        sdk.answer(standing(0, 0)).await;
        harness.node.commit().await;
        harness.answer_load(None, 0).await;
        let (rsp, _) = harness.gate.login_rsp(7).await;
        assert_eq!(rsp.retcode, 0);
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_login_goes_on_unchecked_when_sdk_does_not_answer() {
        let mut harness = harness().await;
        let _sdk = harness.sdk().await;
        harness.start_login(7, 10001);
        tokio::time::sleep(account::ACCOUNT_TIMEOUT + Duration::from_secs(1)).await;
        harness.node.commit().await;
        harness.answer_load(None, 0).await;
        let (rsp, _) = harness.gate.login_rsp(7).await;
        assert_eq!(rsp.retcode, 0);
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_login_goes_on_unchecked_when_sdk_fails_otherwise() {
        let mut harness = harness().await;
        let mut sdk = harness.sdk().await;
        harness.start_login(7, 10001);
        sdk.refuse(Retcode::FAIL).await;
        harness.node.commit().await;
        harness.answer_load(None, 0).await;
        let (rsp, _) = harness.gate.login_rsp(7).await;
        assert_eq!(rsp.retcode, 0);
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_superseded_commit_stops_before_loading() {
        let mut harness = harness().await;
        harness.start_login(7, 10001);
        let commit = harness.node.next_commit().await;
        let reply = LoginCommitRsp {
            outcome: CommitOutcome::SUPERSEDED,
            current_epoch: 99,
            ..LoginCommitRsp::default()
        };

        commit.reply(&reply).await.unwrap();
        assert_eq!(harness.gate.closed(7).await, CloseReason::ServerRelogin);
        let load = tokio::time::timeout(Duration::from_secs(1), harness.dbgate.next_load());
        assert!(load.await.is_err(), "nothing was loaded");
    }

    fn close(harness: &Harness, session: u32) {
        let mut batch = OutboundBatch::default();
        batch.session_close(harness.gate.key(session).session, CloseReason::ClientClose);
        harness.gate.tx.send(batch).unwrap();
    }

    fn waiting(epoch: u64) -> SaveWaitEntry {
        SaveWaitEntry {
            epoch: LoginEpoch::new(epoch).unwrap(),
            version: open_shen_data::DataVersion(4),
            envelope: Some(Arc::default()),
            account: open_shen_types::AccountId(10001),
            created_at: open_shen_types::UnixMillis(42),
            blocks: Default::default(),
            coverage: crate::save::wait::BlockCoverage::Every,
            player_acked: false,
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_session_closed_before_commit_aborts_the_login_at_node() {
        let mut harness = harness().await;
        harness.gate.open_login(7, 10001, 7);
        until(|| harness.env.sessions.route(harness.gate.key(7)).is_some()).await;
        close(&harness, 7);
        let abort = harness.node.next_abort().await;
        assert_eq!((abort.uid, abort.login_epoch), (10001, 7));
    }

    #[tokio::test(start_paused = true)]
    async fn a_commit_refused_after_the_session_closed_keeps_the_save_wait_epoch() {
        let mut harness = harness().await;
        harness.env.login.waits.insert(Uid(10001), waiting(3));
        harness.start_login(7, 10001);
        let commit = harness.node.next_commit().await;
        close(&harness, 7);
        until(|| harness.env.sessions.route(harness.gate.key(7)).is_none()).await;
        let reply = LoginCommitRsp {
            outcome: CommitOutcome::NOT_PENDING,
            ..LoginCommitRsp::default()
        };

        commit.reply(&reply).await.unwrap();
        until(|| harness.env.login.load() == 0).await;
        let epoch = harness.env.login.waits.get(Uid(10001)).unwrap().epoch;
        assert_eq!(epoch.get(), 3, "node rolled back to the save-wait epoch");
        let status = tokio::time::timeout(Duration::from_secs(1), harness.node.next_status());
        assert!(status.await.is_err(), "node holds no epoch 7 to report on");
    }

    #[tokio::test(start_paused = true)]
    async fn a_commit_that_timed_out_is_asked_again() {
        let mut harness = harness().await;
        harness.start_login(7, 10001);
        let _first = harness.node.next_commit().await;
        tokio::time::sleep(COMMIT_TIMEOUT + Duration::from_secs(1)).await;
        harness.node.commit().await;
        harness.answer_load(None, 0).await;
        let (rsp, _) = harness.gate.login_rsp(7).await;
        assert_eq!(rsp.retcode, 0);
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_commit_never_answered_aborts_and_keeps_the_save_wait_epoch() {
        let mut harness = harness().await;
        harness.env.login.waits.insert(Uid(10001), waiting(3));
        harness.start_login(7, 10001);
        let _first = harness.node.next_commit().await;
        close(&harness, 7);
        tokio::time::sleep(LoginSaveConfig::default().login_timeout()).await;
        let abort = harness.node.next_abort().await;
        assert_eq!((abort.uid, abort.login_epoch), (10001, 7));
        until(|| harness.env.login.load() == 0).await;
        let epoch = harness.env.login.waits.get(Uid(10001)).unwrap().epoch;
        assert_eq!(epoch.get(), 3);
    }

    #[tokio::test(start_paused = true)]
    async fn a_relogin_closed_during_its_commit_moves_the_player_to_the_new_epoch() {
        let mut harness = harness().await;
        harness.log_in_new(7, 10001).await;
        harness.start_login(8, 10001);
        let commit = harness.node.next_commit().await;
        close(&harness, 8);
        until(|| harness.env.sessions.route(harness.gate.key(8)).is_none()).await;
        let reply = LoginCommitRsp {
            outcome: CommitOutcome::COMMITTED,
            current_epoch: 8,
            ..LoginCommitRsp::default()
        };

        commit.reply(&reply).await.unwrap();
        assert_eq!(harness.gate.closed(7).await, CloseReason::ServerRelogin);
        until(|| harness.env.login.load() == 1).await;
        let online = harness.env.login.locator.get(Uid(10001)).unwrap();
        assert_eq!(online.epoch.get(), 8);
        let announced = crate::login::node::reannounce_request(&harness.env).players;
        let announced: Vec<_> = announced
            .iter()
            .map(|player| (player.uid, player.presence, player.login_epoch))
            .collect();
        assert_eq!(announced, [(10001, PlayerPresence::ONLINE, 8)]);
        let abort = tokio::time::timeout(Duration::from_secs(1), harness.node.next_abort());
        assert!(
            abort.await.is_err(),
            "node committed epoch 8, nothing to abort"
        );
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn no_login_request_within_ten_seconds_closes_the_session() {
        let mut harness = harness().await;
        harness.gate.open_login(7, 10001, 7);
        tokio::time::sleep(Duration::from_secs(9)).await;
        assert!(harness.env.sessions.route(harness.gate.key(7)).is_some());
        tokio::time::sleep(Duration::from_secs(2)).await;
        assert_eq!(harness.gate.closed(7).await, CloseReason::LoginUnfinished);
        let abort = harness.node.next_abort().await;
        assert_eq!((abort.uid, abort.login_epoch), (10001, 7));
    }

    #[tokio::test(start_paused = true)]
    async fn a_save_wait_hit_loads_without_asking_dbgate() {
        let mut harness = harness().await;
        let entry = SaveWaitEntry {
            epoch: LoginEpoch::new(3).unwrap(),
            version: open_shen_data::DataVersion(4),
            envelope: Some(Arc::default()),
            account: open_shen_types::AccountId(10001),
            created_at: open_shen_types::UnixMillis(42),
            blocks: Default::default(),
            coverage: crate::save::wait::BlockCoverage::Every,
            player_acked: false,
        };

        harness.env.login.waits.insert(Uid(10001), entry);
        harness.start_login(7, 10001);
        harness.node.commit().await;
        let (rsp, _) = harness.gate.login_rsp(7).await;
        assert_eq!((rsp.is_new_player, rsp.player_data_version), (false, 4));
        assert!(harness.env.login.waits.get(Uid(10001)).is_none());
        let load = tokio::time::timeout(Duration::from_secs(1), harness.dbgate.next_load());
        assert!(load.await.is_err(), "dbgate was not asked");
        assert_eq!(harness.dbgate.block_loads(), 0);
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_leave_while_entering_from_save_wait_keeps_the_newer_entry() {
        let config = LoginSaveConfig {
            reconnect_grace_ms: 0,
            ..LoginSaveConfig::default()
        };

        let mut harness = Harness::new(login_registry(), config).await;
        let entry = SaveWaitEntry {
            epoch: LoginEpoch::new(3).unwrap(),
            version: open_shen_data::DataVersion(4),
            envelope: Some(Arc::default()),
            account: open_shen_types::AccountId(10001),
            created_at: open_shen_types::UnixMillis(42),
            blocks: Default::default(),
            coverage: crate::save::wait::BlockCoverage::Every,
            player_acked: false,
        };

        harness.env.login.waits.insert(Uid(10001), entry);
        harness.start_login(7, 10001);
        let commit = harness.node.next_commit().await;
        harness
            .env
            .sessions
            .kick(harness.gate.key(7), CloseReason::ServerKick);
        let reply = LoginCommitRsp {
            outcome: CommitOutcome::COMMITTED,
            current_epoch: commit.message.login_epoch,
            ..LoginCommitRsp::default()
        };

        commit.reply(&reply).await.unwrap();
        until(|| harness.env.login.load() == 0).await;
        let waiting = harness.env.login.waits.get(Uid(10001));
        assert_eq!(
            waiting.map(|entry| entry.version),
            Some(open_shen_data::DataVersion(5)),
            "the leave's save is still waiting for dbgate"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_rebind_into_a_stopping_world_loads_only_after_its_leave() {
        let mut harness = harness().await;
        let (world, inbox) = WorldHandle::unserved(big(Uid(10001)), 1);
        drop(inbox);
        let online = crate::login::OnlineEntry {
            world: world.clone(),
            session: None,
            epoch: LoginEpoch::new(3).unwrap(),
            account: open_shen_types::AccountId(10001),
            permissions: open_shen_types::PermissionSet::empty(),
            created_at: open_shen_types::UnixMillis(42),
            account_updated_at: Default::default(),
            operator: None,
        };

        harness.env.login.locator.insert(Uid(10001), online);
        harness.start_login(7, 10001);
        harness.node.commit().await;
        let load = tokio::time::timeout(Duration::from_secs(1), harness.dbgate.next_load());
        assert!(
            load.await.is_err(),
            "nothing loads before the old world has left"
        );

        harness
            .env
            .login
            .locator
            .remove_from(Uid(10001), world.id());
        let entry = SaveWaitEntry {
            epoch: LoginEpoch::new(3).unwrap(),
            version: open_shen_data::DataVersion(4),
            envelope: Some(Arc::default()),
            account: open_shen_types::AccountId(10001),
            created_at: open_shen_types::UnixMillis(42),
            blocks: Default::default(),
            coverage: crate::save::wait::BlockCoverage::Every,
            player_acked: false,
        };

        harness.env.login.waits.insert(Uid(10001), entry);
        world.finish();
        let (rsp, _) = harness.gate.login_rsp(7).await;
        assert!(!rsp.is_new_player, "the leave's save-wait entry was loaded");
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_kick_after_the_commit_makes_the_player_leave_as_it_enters() {
        let mut harness = harness().await;
        harness.start_login(7, 10001);
        harness.node.commit().await;
        let load = harness.dbgate.next_load().await;
        crate::login::node::kick(&harness.env, Uid(10001), CloseReason::ServerKillClient);
        load.reply(&LoadPlayerRsp::default()).await.unwrap();
        assert_eq!(harness.gate.closed(7).await, CloseReason::ServerKillClient);
        let status = harness.node.next_status().await;
        assert_eq!(status.presence, PlayerPresence::SAVE_WAIT);
        assert!(harness.env.login.locator.get(Uid(10001)).is_none());
    }

    #[tokio::test(start_paused = true)]
    async fn a_future_envelope_format_refuses_the_login_and_writes_nothing() {
        let mut harness = harness().await;
        harness.start_login(7, 10001);
        harness.node.commit().await;
        let newer = PlayerData { format: 2, ..PlayerData::default() };
        let blob = SealedBlob::seal(
            open_shen_data::BlobKind::Player,
            &open_shen_protobuf::Message::encode_to_vec(&newer),
        )
        .unwrap();
        harness.answer_load(Some(blob.as_bytes().to_vec()), 5).await;
        let (rsp, _) = harness.gate.login_rsp(7).await;
        assert_eq!(rsp.retcode, Retcode::LOGIN_INIT_FAIL.0);
        assert_eq!(harness.gate.closed(7).await, CloseReason::ServerKick);
        let offline = harness.node.next_status().await;
        assert_eq!(
            (offline.uid, offline.presence),
            (10001, PlayerPresence::OFFLINE)
        );
        let save = tokio::time::timeout(Duration::from_secs(1), harness.dbgate.next_save());
        assert!(save.await.is_err(), "nothing was saved");
    }

    #[tokio::test(start_paused = true)]
    async fn a_future_part_version_refuses_the_login_and_writes_nothing() {
        let mut harness = harness().await;
        harness.start_login(7, 10001);
        harness.node.commit().await;
        let newer = PlayerData {
            format: 1,
            parts: vec![PartData {
                tag: LEVEL.tag.to_owned(),
                version: u32::from(LEVEL.schema.0) + 1,
                bytes: 9u32.to_le_bytes().to_vec(),
                ..PartData::default()
            }],
            ..PlayerData::default()
        };

        let blob = SealedBlob::seal(
            open_shen_data::BlobKind::Player,
            &open_shen_protobuf::Message::encode_to_vec(&newer),
        )
        .unwrap();
        harness.answer_load(Some(blob.as_bytes().to_vec()), 5).await;
        let (rsp, _) = harness.gate.login_rsp(7).await;
        assert_eq!(rsp.retcode, Retcode::LOGIN_INIT_FAIL.0);
        assert_eq!(harness.gate.closed(7).await, CloseReason::ServerKick);
        let offline = harness.node.next_status().await;
        assert_eq!(offline.presence, PlayerPresence::OFFLINE);
        let save = tokio::time::timeout(Duration::from_secs(1), harness.dbgate.next_save());
        assert!(save.await.is_err(), "nothing was saved");
    }

    #[tokio::test(start_paused = true)]
    async fn a_relogin_rebinds_and_closes_the_old_session_with_relogin() {
        let mut harness = harness().await;
        harness.log_in_new(7, 10001).await;
        harness.start_login(8, 10001);
        harness.node.commit().await;
        let mut closed_old = false;
        loop {
            match harness.gate.next_sent().await {
                Sent::Closed(7, reason) => {
                    assert_eq!(reason, CloseReason::ServerRelogin);
                    closed_old = true;
                }
                Sent::Packet(8, Packet::PlayerLoginRsp(rsp), _) => {
                    assert!(!rsp.is_new_player);
                    break;
                }
                _ => {}
            }
        }

        assert!(
            closed_old,
            "the old session closes before the new one's response"
        );
        let load = tokio::time::timeout(Duration::from_secs(1), harness.dbgate.next_load());
        assert!(load.await.is_err(), "a rebind loads nothing");
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn the_commit_and_load_carry_the_gate_sessions_trace() {
        let mut harness = harness().await;
        let open = TunnelSessionOpen {
            uid: 10001,
            account_id: 10001,
            login_epoch: 7,
            ..TunnelSessionOpen::default()
        };

        harness.gate.open_with(7, &open, TraceId::new(0x0A0B_0C0D));
        harness
            .gate
            .send_packet(7, PlayerLoginReq::default().into(), 1);

        let commit = harness.node.next_commit().await;
        let trace = (commit.context.trace, commit.context.uid);
        assert_eq!(trace, (TraceId::new(0x0A0B_0C0D), Some(Uid(10001))));
        let committed = LoginCommitRsp {
            outcome: CommitOutcome::COMMITTED,
            current_epoch: 7,
            ..LoginCommitRsp::default()
        };

        commit.reply(&committed).await.unwrap();

        let load = harness.dbgate.next_load().await;
        assert_eq!(load.context.trace, TraceId::new(0x0A0B_0C0D));
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_login_without_a_gate_trace_keeps_one_trace_of_its_own() {
        let mut harness = harness().await;
        harness.start_login(7, 10001);

        let commit = harness.node.next_commit().await;
        let trace = commit.context.trace;
        assert!(trace.is_some());
        let committed = LoginCommitRsp {
            outcome: CommitOutcome::COMMITTED,
            current_epoch: 7,
            ..LoginCommitRsp::default()
        };

        commit.reply(&committed).await.unwrap();

        assert_eq!(harness.dbgate.next_load().await.context.trace, trace);
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_rebind_restamps_the_last_ping_and_forgets_the_old_ping_clock() {
        let mut harness = harness().await;
        harness.log_in_new(7, 10001).await;
        let world = harness.world(10001);
        let pinged = |cx: &mut crate::runtime::WorldCx<'_>| {
            let player = cx.world.resource::<PlayerIndex>().get(Uid(10001)).unwrap();
            let last = cx.world.get::<LastPing>(player).copied();

            (last, cx.world.get::<PingClock>(player).is_some())
        };

        let before = world
            .run(|cx| {
                let player = cx.world.resource::<PlayerIndex>().get(Uid(10001)).unwrap();
                let pinged = (LastPing(UnixMillis(1)), PingClock::default());
                cx.world.entity_mut(player).insert(pinged);
                cx.world.resource::<WallClock>().now()
            })
            .await
            .unwrap();
        assert_eq!(
            world.run(pinged).await.unwrap(),
            (Some(LastPing(UnixMillis(1))), true)
        );

        harness.start_login(8, 10001);
        harness.node.commit().await;
        harness.gate.login_rsp(8).await;

        let (last, clock) = world.run(pinged).await.unwrap();
        assert!(last.is_some_and(|LastPing(at)| at >= before), "{last:?}");
        assert!(!clock);
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_login_request_with_the_gate_s_parked_frames_behind_it_commits() {
        let mut harness = harness().await;
        harness.gate.open_login(7, 10001, 7);
        let req: Packet = PlayerLoginReq::default().into();
        let ping: Packet = open_shen_proto::game::PingReq::default().into();
        let mut frames = vec![OutFrame::encode(&req, ClientSeq(1))];
        frames.extend((2..=64).map(|seq| OutFrame::encode(&ping, ClientSeq(seq))));
        harness.gate.send(7, &frames);
        assert_eq!(harness.node.commit().await, 10001);
    }

    #[tokio::test(start_paused = true)]
    async fn two_attempts_for_one_uid_run_one_after_the_other() {
        let mut harness = harness().await;
        harness.start_login(7, 10001);
        harness.start_login(8, 10001);
        let first = harness.node.next_commit().await;
        let second = tokio::time::timeout(Duration::from_secs(1), harness.node.next_commit());
        assert!(second.await.is_err(), "the second waits for the first");
        let reply = LoginCommitRsp {
            outcome: CommitOutcome::COMMITTED,
            current_epoch: first.message.login_epoch,
            ..LoginCommitRsp::default()
        };

        first.reply(&reply).await.unwrap();
        harness.answer_load(None, 0).await;
        harness.gate.login_rsp(7).await;
        harness.node.commit().await;
        harness.gate.login_rsp(8).await;
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn block_pages_are_fetched_until_the_cursor_is_zero() {
        let mut harness = crate::login::born::tests::stock_harness("").await;
        for (block, version) in [(1, 5), (2, 6), (3, 7)] {
            let groups = BlockGroups::from([(GroupId(block * 10), SaveEnvelope::default())]);
            let row = BlockData {
                block_id: block,
                data_version: version,
                blob: seal_block(&groups).unwrap().as_bytes().to_vec(),
                ..BlockData::default()
            };
            harness.dbgate.put_block(row);
        }

        let blob = seal_player(&SaveEnvelope::default()).unwrap();
        harness.start_login(7, 10001);
        harness.node.commit().await;
        harness.answer_load(Some(blob.as_bytes().to_vec()), 2).await;
        harness.gate.login_rsp(7).await;
        let world = harness.world(10001);
        let read = |cx: &mut WorldCx<'_>| {
            let store = cx.world.resource::<BlockStore>();
            let held: Vec<bool> = (1..=3)
                .map(|block| store.group(BlockId(block), GroupId(block * 10)).is_some())
                .collect();
            let player = cx.world.resource::<PlayerIndex>().get(Uid(10001)).unwrap();
            let versions = cx.world.get::<SaveVersions>(player).unwrap().blocks.clone();

            (held, versions)
        };

        let (held, versions) = world.run(read).await.unwrap();
        assert_eq!(held, [true, true, true]);
        let expected = [(1, 5), (2, 6), (3, 7)]
            .map(|(block, version)| (BlockId(block), open_shen_data::DataVersion(version)));
        assert_eq!(versions, BTreeMap::from(expected));
    }
}
