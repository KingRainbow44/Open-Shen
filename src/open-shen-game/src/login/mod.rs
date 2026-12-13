//! Login: the per-session driver, the online directory, node bookkeeping, kicks and ping.

mod account;
pub mod born;
pub mod burst;
mod driver;
mod enter;
mod hotfix;
pub mod language;
mod load;
pub(crate) mod nickname;
pub(crate) mod node;
pub mod ping;
pub(crate) mod resend;
pub mod segment_crc;

use std::collections::HashMap;
use std::num::NonZeroU64;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};

use metrics::{Unit, describe_counter, describe_gauge, describe_histogram, gauge};
use open_shen_ecs::prelude::{PLUGIN_API, Plugin, ProtocolVersion, Registrar};
use open_shen_proto::Packet;
use open_shen_proto::game::{
    CheckSegmentCRCReq, PingReq, PlayerForceExitReq, PlayerLogoutReq, PlayerSetLanguageReq,
    SetPlayerBornDataReq,
};
use open_shen_transport::proto::TunnelSessionOpen;
use open_shen_transport::tunnel::{ClientSeq, CloseReason, SessionKey};
use open_shen_transport::{Context, HotfixConfig, TraceId, hotfix_for};
use open_shen_transport::{OperatorKey, OperatorTokenKind};
use open_shen_types::{AccountId, PermissionSet, Uid, UnixMillis};
use tokio::sync::mpsc;
use tokio::task::AbortHandle;
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;
use tracing::{Instrument, Span, debug, field, info_span, warn};

pub use driver::LoginError;
pub(crate) use enter::Grants;
pub use enter::{ClientToken, LoginInfo, LoginKind};
pub(crate) use node::run_save_events;
pub use node::{PresenceTask, start_presence};

use crate::config::LoginSaveConfig;
use crate::coop::Target;
use crate::runtime::{RuntimeEnv, SessionRef, SessionTable, WorldCx, WorldHandle, WorldTaskId};
use crate::save::wait::SaveWaitCache;
use crate::save::{LeaveReason, leave_world};

/// Frames held until the driver reads `PlayerLoginReq`, as many as the gate parks behind it.
const LOGIN_FRAMES: usize = 64;

/// The game binary's own handlers: ping, segment CRC, language, logout, the born screen, GM talk.
pub fn plugin() -> Plugin {
    Plugin {
        name: "game-login",
        api: PLUGIN_API,
        build: register,
    }
}

fn register(registrar: &mut Registrar) {
    registrar.persist(crate::save::offline::OFFLINE_OP_CURSOR);
    registrar.on_request::<PingReq, _>(ping::on_ping);
    registrar.on_notify::<CheckSegmentCRCReq>(segment_crc::on_check_segment_crc);
    registrar.on_request::<PlayerSetLanguageReq, _>(language::on_set_language);
    registrar.on_notify::<PlayerLogoutReq>(crate::save::on_logout);
    registrar.on_request::<PlayerForceExitReq, _>(crate::save::on_force_exit);
    // Whatever the plugin order: without player-core it answers FAIL, as no born screen was sent.
    registrar.on_notify::<SetPlayerBornDataReq>(born::on_set_born_data);
    crate::frontend::gm_talk::register(registrar);
}

/// Node's epoch for one login of a uid.
///
/// Node ignores a status or abort at any other epoch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LoginEpoch(NonZeroU64);

impl LoginEpoch {
    pub fn new(epoch: u64) -> Option<Self> {
        NonZeroU64::new(epoch).map(Self)
    }

    pub fn get(self) -> u64 {
        self.0.get()
    }
}

#[derive(Clone)]
pub struct OnlineEntry {
    pub world: WorldHandle,
    /// `None` while held for reconnect.
    pub session: Option<SessionRef>,
    pub epoch: LoginEpoch,
    pub account: AccountId,
    /// From sdk at login, replaced on `AccountChangedNotify`, and what chat commands check.
    pub permissions: PermissionSet,
    pub created_at: UnixMillis,
    /// sdk's `AccountInfo.updated_at_ms` last applied, shared with the login that entered it.
    pub account_updated_at: Arc<AtomicU64>,
    /// The key of the session's combo token, which signs the player's account commands.
    pub operator: Option<Arc<OperatorKey>>,
}

/// Every uid present in a world of this process. Std lock, never held across an await.
#[derive(Default)]
pub struct PlayerLocator(RwLock<Players>);

#[derive(Default)]
struct Players {
    entries: HashMap<Uid, OnlineEntry>,
    /// Kept in step with `entries` by `insert` and `remove`, the only writers of either.
    by_account: HashMap<AccountId, Vec<Uid>>,
}

impl Players {
    fn insert(&mut self, uid: Uid, entry: OnlineEntry) {
        self.by_account.entry(entry.account).or_default().push(uid);
        if let Some(old) = self.entries.insert(uid, entry) {
            self.unlink(old.account, uid);
        }
    }

    fn remove(&mut self, uid: Uid) -> Option<OnlineEntry> {
        let entry = self.entries.remove(&uid)?;
        self.unlink(entry.account, uid);
        Some(entry)
    }

    /// Drops one link, so a uid inserted twice under the same account keeps the other.
    fn unlink(&mut self, account: AccountId, uid: Uid) {
        let Some(uids) = self.by_account.get_mut(&account) else {
            return;
        };
        if let Some(at) = uids.iter().position(|&linked| linked == uid) {
            uids.swap_remove(at);
        }
        if uids.is_empty() {
            self.by_account.remove(&account);
        }
    }

    fn of_account(&self, account: AccountId) -> impl Iterator<Item = (Uid, &OnlineEntry)> {
        let uids = self.by_account.get(&account).map_or(&[][..], Vec::as_slice);
        uids.iter().map(|uid| (*uid, &self.entries[uid]))
    }
}

impl PlayerLocator {
    pub fn get(&self, uid: Uid) -> Option<OnlineEntry> {
        self.read().entries.get(&uid).cloned()
    }

    pub fn world_of(&self, uid: Uid) -> Option<WorldHandle> {
        self.read()
            .entries
            .get(&uid)
            .map(|entry| entry.world.clone())
    }

    pub fn uids(&self) -> Vec<Uid> {
        self.read().entries.keys().copied().collect()
    }

    pub fn len(&self) -> usize {
        self.read().entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.read().entries.is_empty()
    }

    pub(crate) fn insert(&self, uid: Uid, entry: OnlineEntry) {
        self.write().insert(uid, entry);
    }

    /// Only while the entry is still `world`'s, as a newer world's entry for the uid stays.
    pub(crate) fn remove_from(&self, uid: Uid, world: WorldTaskId) -> Option<OnlineEntry> {
        let mut players = self.write();
        if players.entries.get(&uid)?.world.id() != world {
            return None;
        }

        players.remove(uid)
    }

    /// Drops the players of a world that died outside its guard, which no leave took out.
    pub(crate) fn remove_world(&self, world: WorldTaskId) -> Vec<(Uid, OnlineEntry)> {
        let mut players = self.write();
        let uids: Vec<Uid> = players
            .entries
            .iter()
            .filter(|(_, entry)| entry.world.id() == world)
            .map(|(&uid, _)| uid)
            .collect();

        let removed = uids
            .into_iter()
            .filter_map(|uid| Some((uid, players.remove(uid)?)));
        removed.collect()
    }

    /// The online players of `account` for which `keep` holds.
    pub(crate) fn uids_of(
        &self,
        account: AccountId,
        keep: impl Fn(&OnlineEntry) -> bool,
    ) -> Vec<Uid> {
        let players = self.read();
        let uids = players.of_account(account).filter(|(_, entry)| keep(entry));
        uids.map(|(uid, _)| uid).collect()
    }

    /// Each account online here, with the oldest `account_updated_at` its players hold.
    pub(crate) fn oldest_stamps(&self) -> Vec<(AccountId, u64)> {
        let players = self.read();
        let stamps = players.by_account.keys().map(|&account| {
            let entries = players.of_account(account);
            let held = entries.map(|(_, entry)| entry.account_updated_at.load(Ordering::Relaxed));
            (account, held.min().unwrap_or_default())
        });
        stamps.collect()
    }

    /// Returns the online players of `account` that now hold `permissions`.
    pub(crate) fn set_permissions(
        &self,
        account: AccountId,
        permissions: &PermissionSet,
        updated_at: Option<u64>,
    ) -> Vec<Uid> {
        let mut players = self.write();
        let Players { entries, by_account } = &mut *players;
        let uids = by_account.get(&account).map_or(&[][..], Vec::as_slice);

        let mut updated = Vec::new();
        for uid in uids {
            let entry = entries.get_mut(uid).expect("an indexed uid has an entry");
            if applies(&entry.account_updated_at, updated_at) {
                entry.permissions = permissions.clone();
                updated.push(*uid);
            }
        }

        updated
    }

    pub(crate) fn set_session(&self, uid: Uid, session: Option<SessionRef>) {
        if let Some(entry) = self.write().entries.get_mut(&uid) {
            entry.session = session;
        }
    }

    pub(crate) fn entries(&self) -> Vec<(Uid, OnlineEntry)> {
        let players = self.read();
        players
            .entries
            .iter()
            .map(|(&uid, entry)| (uid, entry.clone()))
            .collect()
    }

    fn held(&self) -> usize {
        self.read()
            .entries
            .values()
            .filter(|entry| entry.session.is_none())
            .count()
    }

    fn read(&self) -> RwLockReadGuard<'_, Players> {
        self.0.read().unwrap_or_else(PoisonError::into_inner)
    }

    fn write(&self) -> RwLockWriteGuard<'_, Players> {
        self.0.write().unwrap_or_else(PoisonError::into_inner)
    }
}

/// What the gate's `TunnelSessionOpen` says about the login it routed here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Opened {
    pub uid: Uid,
    pub account: AccountId,
    pub epoch: LoginEpoch,
    /// The session's `TunnelSessionOpen.transfer`, never the request's own target fields.
    pub transfer: Option<Target>,
}

/// A transfer out of this game, sent on the session once the player's saves are acknowledged.
#[derive(Clone)]
pub(crate) struct PendingTransfer {
    pub session: SessionRef,
    pub target: Target,
}

struct Attempt {
    uid: Uid,
    account: AccountId,
    epoch: LoginEpoch,
    /// Set once node committed the login, which makes it the player's online epoch at node.
    committed: Arc<AtomicBool>,
    session: SessionRef,
    frames: mpsc::Sender<(ClientSeq, Packet)>,
    /// Cancelled with the reason the session ends.
    ///
    /// The driver reads it before its commit only.
    closed: CancellationToken,
    reason: Arc<Mutex<Option<CloseReason>>>,
    /// A kick's reason, read when the player enters.
    ///
    /// So a kick after the commit is still honoured.
    kick: Arc<Mutex<Option<CloseReason>>>,
    /// The latest permissions change before the player is in the locator, which `attach` applies.
    granted: Arc<Mutex<Option<PermissionSet>>>,
    /// Raised by sdk's answer at login and by each account notify applied since.
    account_updated_at: Arc<AtomicU64>,
}

/// Logins in progress, the online directory, save-wait players and reconnect holds.
pub struct LoginService {
    pub config: LoginSaveConfig,
    /// `[[dispatch.hotfix]]`, picked per login by the client version the gate's ticket named.
    pub hotfix: Vec<HotfixConfig>,
    pub locator: PlayerLocator,
    pub waits: SaveWaitCache,
    /// Per session, not per key: a restarted gate reuses keys while a committed attempt loads.
    attempts: Mutex<Vec<Attempt>>,
    uid_locks: Mutex<HashMap<Uid, Arc<tokio::sync::Mutex<()>>>>,
    /// Each hold's id, so a grace expiry already queued on the world ends only its own hold.
    holds: Mutex<HashMap<Uid, (u64, AbortHandle)>>,
    next_hold: AtomicU64,
    /// Each transfer's id, so a timeout ends only its own transfer, not a later one of the uid.
    transfers: Mutex<HashMap<Uid, (u64, PendingTransfer)>>,
    next_transfer: AtomicU64,
    pub(crate) sent: resend::SentToNode,
    tasks: TaskTracker,
    stopping: CancellationToken,
}

impl LoginService {
    pub fn new(config: LoginSaveConfig, hotfix: Vec<HotfixConfig>) -> Self {
        Self {
            config,
            hotfix,
            locator: PlayerLocator::default(),
            waits: SaveWaitCache::default(),
            attempts: Mutex::default(),
            uid_locks: Mutex::default(),
            holds: Mutex::default(),
            next_hold: AtomicU64::new(0),
            transfers: Mutex::default(),
            next_transfer: AtomicU64::new(0),
            sent: resend::SentToNode::default(),
            tasks: TaskTracker::new(),
            stopping: CancellationToken::new(),
        }
    }

    /// Online plus logging in, for the presence load report.
    pub fn load(&self) -> u32 {
        let count = self.locator.len() + lock(&self.attempts).len();
        u32::try_from(count).unwrap_or(u32::MAX)
    }

    pub(crate) fn record_players(&self) {
        let held = self.locator.held();
        let online = self.locator.len() - held;
        gauge!("open_shen_game_players", "state" => "online").set(online as f64);
        gauge!("open_shen_game_players", "state" => "held").set(held as f64);
        gauge!("open_shen_game_players", "state" => "save_wait").set(self.waits.len() as f64);
    }

    /// Refuses new logins, cancels those not yet committed and waits for every driver and hold.
    pub async fn stop(&self) {
        self.stopping.cancel();

        for attempt in lock(&self.attempts).iter() {
            lock(&attempt.reason).get_or_insert(CloseReason::ServerShutdown);
            attempt.closed.cancel();
        }

        for (_, (_, hold)) in lock(&self.holds).drain() {
            hold.abort();
        }

        self.tasks.close();
        self.tasks.wait().await;
    }

    /// Waits for the status publishes and holds spawned since `stop`.
    pub async fn settle(&self) {
        self.tasks.wait().await;
    }

    pub(crate) fn stopping(&self) -> &CancellationToken {
        &self.stopping
    }

    pub(crate) fn spawn<F>(&self, task: F)
    where
        F: Future<Output = ()> + Send + 'static,
    {
        self.tasks.spawn(task);
    }

    pub(crate) fn tasks(&self) -> TaskTracker {
        self.tasks.clone()
    }

    /// Committed logins whose player is not in a world yet, as uid, epoch and session.
    pub(crate) fn committed_attempts(&self) -> Vec<(Uid, LoginEpoch, SessionRef)> {
        lock(&self.attempts)
            .iter()
            .filter(|attempt| attempt.committed.load(Ordering::Relaxed))
            .map(|attempt| (attempt.uid, attempt.epoch, attempt.session.clone()))
            .collect()
    }

    /// Only `session`'s, as a newer session under the key keeps its own.
    fn forget_attempt(&self, session: &SessionRef) {
        lock(&self.attempts).retain(|attempt| !attempt.session.same_session(session));
    }

    /// One login lock per uid, so two attempts for one player run one after the other.
    fn uid_lock(&self, uid: Uid) -> Arc<tokio::sync::Mutex<()>> {
        let mut locks = lock(&self.uid_locks);
        locks.retain(|_, held| Arc::strong_count(held) > 1);

        locks.entry(uid).or_default().clone()
    }

    /// Leaves `world` after the grace unless a login rebinds, never once stopping (worlds save it).
    pub(crate) fn hold(&self, uid: Uid, world: WorldHandle) -> u64 {
        let grace = self.config.reconnect_grace();
        let id = self.next_hold.fetch_add(1, Ordering::Relaxed);

        // Checked under the lock `stop` drains with, or a hold could slip in after the drain.
        let mut holds = lock(&self.holds);
        if self.stopping.is_cancelled() {
            return id;
        }

        let handle = self.tasks.spawn(async move {
            tokio::time::sleep(grace).await;
            let leave = move |cx: &mut WorldCx<'_>| {
                if cx.env().login.end_hold(uid, id) {
                    leave_world(cx, uid, LeaveReason::GraceExpired);
                }
            };

            if let Err(error) = world.run(leave).await {
                debug!("logging out held player {} failed: {error}", uid.0);
            }
        });

        if let Some((_, old)) = holds.insert(uid, (id, handle.abort_handle())) {
            old.abort();
        }

        id
    }

    /// True when hold `id` was still the uid's, and it is over either way.
    fn end_hold(&self, uid: Uid, id: u64) -> bool {
        let mut holds = lock(&self.holds);
        if holds.get(&uid).is_none_or(|&(held, _)| held != id) {
            return false;
        }

        holds.remove(&uid);

        true
    }

    /// Holds the transfer for `went_offline`, closing `TransferFailed` past `transfer_timeout`.
    pub(crate) fn begin_transfer(
        self: &Arc<Self>,
        uid: Uid,
        pending: PendingTransfer,
        sessions: Arc<SessionTable>,
    ) {
        let session = pending.session.clone();
        let id = self.next_transfer.fetch_add(1, Ordering::Relaxed);
        lock(&self.transfers).insert(uid, (id, pending));

        let (login, stopping) = (self.clone(), self.stopping.clone());
        let timeout = self.config.transfer_timeout();
        self.tasks.spawn(async move {
            tokio::select! {
                () = tokio::time::sleep(timeout) => {}
                () = stopping.cancelled() => return,
            }
            if login.end_transfer(uid, id) {
                warn!("transfer of {} not saved within {timeout:?}, closed", uid.0);
                sessions.kick_session(&session, CloseReason::TransferFailed);
            }
        });
    }

    pub(crate) fn take_transfer(&self, uid: Uid) -> Option<PendingTransfer> {
        lock(&self.transfers)
            .remove(&uid)
            .map(|(_, pending)| pending)
    }

    /// True when transfer `id` was still the uid's, and it is over either way.
    fn end_transfer(&self, uid: Uid, id: u64) -> bool {
        let mut transfers = lock(&self.transfers);
        if transfers.get(&uid).is_none_or(|(held, _)| *held != id) {
            return false;
        }

        transfers.remove(&uid);

        true
    }

    pub(crate) fn cancel_hold(&self, uid: Uid) {
        if let Some((_, hold)) = lock(&self.holds).remove(&uid) {
            hold.abort();
        }
    }

    /// Uids of `account` logging in or present here, each once, and with a stamp only those behind.
    pub(crate) fn uids_of(&self, account: AccountId, updated_at: Option<u64>) -> Vec<Uid> {
        let behind = |held: &AtomicU64| applies(held, updated_at);
        let mut uids: Vec<Uid> = lock(&self.attempts)
            .iter()
            .filter(|attempt| attempt.account == account && behind(&attempt.account_updated_at))
            .map(|attempt| attempt.uid)
            .collect();

        let online = self
            .locator
            .uids_of(account, |entry| behind(&entry.account_updated_at));
        uids.extend(online);

        uids.sort_unstable();
        uids.dedup();

        uids
    }

    /// Each account logging in or present here, with the oldest `updated_at_ms` its uids hold.
    pub(crate) fn accounts(&self) -> Vec<(AccountId, u64)> {
        let mut oldest: HashMap<AccountId, u64> =
            self.locator.oldest_stamps().into_iter().collect();
        for attempt in lock(&self.attempts).iter() {
            let held = attempt.account_updated_at.load(Ordering::Relaxed);
            let oldest = oldest.entry(attempt.account).or_insert(held);
            *oldest = (*oldest).min(held);
        }

        oldest.into_iter().collect()
    }

    /// Logins still entering keep it for their attach; returns the present players that took it.
    pub(crate) fn set_permissions(
        &self,
        account: AccountId,
        permissions: &PermissionSet,
        updated_at: Option<u64>,
    ) -> Vec<Uid> {
        for attempt in lock(&self.attempts)
            .iter()
            .filter(|attempt| attempt.account == account)
        {
            if applies(&attempt.account_updated_at, updated_at) {
                *lock(&attempt.granted) = Some(permissions.clone());
            }
        }

        self.locator
            .set_permissions(account, permissions, updated_at)
    }

    /// Cancels a login of `uid` before its commit, or makes it leave as it enters, true if any.
    pub(crate) fn cancel_attempts(&self, uid: Uid, reason: CloseReason) -> bool {
        let attempts = lock(&self.attempts);
        let mut cancelled = false;
        for attempt in attempts.iter().filter(|attempt| attempt.uid == uid) {
            lock(&attempt.kick).get_or_insert(reason);
            lock(&attempt.reason).get_or_insert(reason);
            attempt.closed.cancel();
            cancelled = true;
        }

        cancelled
    }
}

/// Called by the tunnel reader on `Opened`.
///
/// Never awaits.
pub fn on_session_open(
    env: &RuntimeEnv,
    session: SessionRef,
    open: TunnelSessionOpen,
    trace: Option<TraceId>,
) {
    let (Some(epoch), true) = (LoginEpoch::new(open.login_epoch), open.uid != 0) else {
        warn!("session open without a uid or login epoch, closed");
        env.sessions.kick_session(&session, CloseReason::ServerKick);
        return;
    };

    let opened = Opened {
        uid: Uid(open.uid),
        account: AccountId(open.account_id),
        epoch,
        transfer: open.transfer.as_ref().and_then(Target::from_proto),
    };

    if let Some(console) = env.console.get() {
        console
            .targets()
            .forget_unless_transfer(opened.uid, opened.transfer);
    }

    let context = login_context(trace, opened.uid);
    if env.login.stopping.is_cancelled() {
        env.sessions
            .kick_session(&session, CloseReason::ServerShutdown);
        node::publish_abort(env, opened.uid, epoch, &context);
        return;
    }

    let hotfix = hotfix_for(&open.client_version, &env.login.hotfix);
    debug!(
        "login of {} for client version {:?} has a hotfix entry: {}",
        open.uid,
        open.client_version,
        hotfix.is_some()
    );

    let (frames, received) = mpsc::channel(LOGIN_FRAMES);
    let attempt = Attempt {
        uid: opened.uid,
        account: opened.account,
        epoch,
        committed: Arc::default(),
        session: session.clone(),
        frames,
        closed: CancellationToken::new(),
        reason: Arc::default(),
        kick: Arc::default(),
        granted: Arc::default(),
        account_updated_at: Arc::default(),
    };

    let span = info_span!(
        "login",
        uid = opened.uid.0,
        trace = context.trace.map(field::display)
    );
    let operator = <[u8; 32]>::try_from(open.operator_key.as_slice()).ok();
    let operator = operator.map(|key| {
        let key = OperatorKey::from_key(opened.account, OperatorTokenKind::Combo, key);
        Arc::new(key)
    });
    let driven = driver::Attempt {
        env: env.clone(),
        session,
        opened,
        operator,
        context,
        hotfix,
        protocol_version: ProtocolVersion(open.protocol_version),
        frames: received,
        closed: attempt.closed.clone(),
        reason: attempt.reason.clone(),
        kick: attempt.kick.clone(),
        granted: attempt.granted.clone(),
        account_updated_at: attempt.account_updated_at.clone(),
        committed: attempt.committed.clone(),
    };

    track_attempt(env, attempt, driven, span);
}

/// Cancels the stale attempts of the same session, then tracks the new one and drives it.
fn track_attempt(env: &RuntimeEnv, attempt: Attempt, driven: driver::Attempt, span: Span) {
    let mut attempts = lock(&env.login.attempts);
    for stale in attempts
        .iter()
        .filter(|stale| stale.session.key == attempt.session.key)
    {
        stale.closed.cancel();
    }

    attempts.push(attempt);
    env.login.spawn(driver::drive(driven).instrument(span));
}

/// The gate session's trace so the login reads as one trace from gate to dbgate, else a new one.
fn login_context(trace: Option<TraceId>, uid: Uid) -> Context {
    match trace {
        Some(trace) => Context { trace: Some(trace), uid: Some(uid) },
        None => Context::for_player(uid),
    }
}

/// Called for frames of a session whose route is `Login`.
///
/// Never awaits.
pub fn on_frame(env: &RuntimeEnv, key: SessionKey, client_seq: ClientSeq, packet: Packet) {
    let attempts = lock(&env.login.attempts);
    let Some(attempt) = attempts
        .iter()
        .rev()
        .find(|attempt| attempt.session.key == key)
    else {
        return;
    };

    if attempt.frames.try_send((client_seq, packet)).is_err() {
        debug!(
            "frame from session {} logging in dropped",
            key.session.get()
        );
    }
}

/// Called when a session whose route is `Login` closes.
///
/// Only the attempt `session` opened closes.
pub fn on_session_closed(env: &RuntimeEnv, session: &SessionRef, reason: CloseReason) {
    let attempts = lock(&env.login.attempts);
    if let Some(attempt) = attempts
        .iter()
        .find(|attempt| attempt.session.same_session(session))
    {
        lock(&attempt.reason).get_or_insert(reason);
        attempt.closed.cancel();
    }
}

pub fn describe_metrics() {
    describe_gauge!(
        "open_shen_game_players",
        Unit::Count,
        "Players on this game server, by state: online, held for reconnect, save-wait"
    );
    describe_counter!(
        "open_shen_game_logins_total",
        Unit::Count,
        "Login attempts, by result"
    );
    describe_counter!(
        "open_shen_game_saves_total",
        Unit::Count,
        "Player saves dbgate answered, by aggregate and result"
    );
    describe_gauge!(
        "open_shen_game_saves_pending",
        Unit::Count,
        "Aggregates queued, in flight or backing off"
    );
    describe_histogram!(
        "open_shen_game_save_sealed_bytes",
        Unit::Bytes,
        "Sealed size of each save sent to dbgate, by kind"
    );
    describe_counter!(
        "open_shen_game_ping_check_failures_total",
        Unit::Count,
        "Ping anti-cheat check failures, by check; only with ping_checks on"
    );
}

/// Raises `held` to a stamped notify's, or returns false when it held a newer stamp.
fn applies(held: &AtomicU64, updated_at: Option<u64>) -> bool {
    updated_at.is_none_or(|stamp| held.fetch_max(stamp, Ordering::Relaxed) <= stamp)
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::testing::{Harness, big, empty_registry, env, login_registry, within};

    #[tokio::test(start_paused = true)]
    async fn a_leaving_world_removes_only_its_own_locator_entry() {
        let env = env(empty_registry());
        let (old, newer) = (
            env.directory.get_or_start(big(1), &env),
            env.directory.get_or_start(big(2), &env),
        );
        let entry = OnlineEntry {
            world: newer.clone(),
            session: None,
            epoch: LoginEpoch::new(1).unwrap(),
            account: AccountId(1),
            permissions: PermissionSet::empty(),
            created_at: UnixMillis(0),
            account_updated_at: Default::default(),
            operator: None,
        };

        env.login.locator.insert(Uid(10001), entry);

        assert!(
            env.login
                .locator
                .remove_from(Uid(10001), old.id())
                .is_none()
        );
        assert!(env.login.locator.get(Uid(10001)).is_some());
        assert!(
            env.login
                .locator
                .remove_from(Uid(10001), newer.id())
                .is_some()
        );
        assert!(env.login.locator.is_empty());

        env.shutdown.cancel();
    }

    #[tokio::test(start_paused = true)]
    async fn the_account_index_follows_many_players_through_moves_and_world_losses() {
        let env = env(empty_registry());
        let (kept, lost) = (
            env.directory.get_or_start(big(1), &env),
            env.directory.get_or_start(big(2), &env),
        );
        let entry = |world: &WorldHandle, account| OnlineEntry {
            world: world.clone(),
            session: None,
            epoch: LoginEpoch::new(1).unwrap(),
            account: AccountId(account),
            permissions: PermissionSet::empty(),
            created_at: UnixMillis(0),
            account_updated_at: Default::default(),
            operator: None,
        };
        let locator = &env.login.locator;
        for n in 0..10_000 {
            let world = if n % 2 == 0 { &kept } else { &lost };
            locator.insert(Uid(10_000 + n), entry(world, n % 1000));
        }
        let of = |account| {
            let mut uids = locator.uids_of(AccountId(account), |_| true);
            uids.sort_unstable();
            uids
        };

        locator.insert(Uid(10_000), entry(&kept, 5000));
        assert_eq!(locator.remove_world(lost.id()).len(), 5000);

        assert_eq!(of(5000), [Uid(10_000)]);
        let rest: Vec<Uid> = (1..10).map(|k| Uid(10_000 + k * 1000)).collect();
        assert_eq!(of(0), rest);
        assert!(of(1).is_empty());
        assert_eq!(locator.oldest_stamps().len(), 501);
        let set = PermissionSet::parse("command.give").unwrap();
        assert_eq!(locator.set_permissions(AccountId(2), &set, None).len(), 10);
        assert_eq!(locator.get(Uid(10_002)).unwrap().permissions, set);

        env.shutdown.cancel();
    }

    #[test]
    fn the_born_handler_is_registered_whatever_the_plugin_order() {
        let mut registrar = Registrar::new();
        registrar.add(plugin());
        registrar.add(crate::seam::PLUGIN);
        let registry = registrar.finish().unwrap();
        let kind = open_shen_proto::MessageKind::SetPlayerBornDataReq;
        assert!(registry.handler(kind).is_some());
    }

    /// The gate sends `PlayerLoginReq` first, then the at most 64 frames it parked.
    #[test]
    fn login_frames_hold_the_gate_s_whole_parked_burst() {
        assert_eq!(LOGIN_FRAMES, 64);
    }

    #[tokio::test(start_paused = true)]
    async fn only_the_latest_hold_of_a_uid_can_end_it() {
        let env = env(empty_registry());
        let world = env.directory.get_or_start(big(1), &env);
        let stale = env.login.hold(Uid(10001), world.clone());
        let current = env.login.hold(Uid(10001), world);

        assert!(!env.login.end_hold(Uid(10001), stale));
        assert!(env.login.end_hold(Uid(10001), current));
        assert!(!env.login.end_hold(Uid(10001), current));

        env.shutdown.cancel();
    }

    #[tokio::test(start_paused = true)]
    async fn a_hold_armed_once_stop_began_does_not_delay_it() {
        let env = env(empty_registry());
        let world = env.directory.get_or_start(big(1), &env);
        within(env.login.stop()).await;
        env.login.hold(Uid(10001), world);
        within(env.login.settle()).await;
        env.shutdown.cancel();
    }

    #[tokio::test(start_paused = true)]
    async fn a_committed_attempt_stays_kickable_when_a_restarted_gate_reuses_its_key() {
        let mut harness = Harness::new(login_registry(), LoginSaveConfig::default()).await;
        harness.start_login(7, 10001);
        harness.node.commit().await;
        let _load = harness.dbgate.next_load().await;

        let open = TunnelSessionOpen {
            uid: 10002,
            account_id: 10002,
            login_epoch: 8,
            ..TunnelSessionOpen::default()
        };

        on_session_open(&harness.env, harness.gate.reused_session(7), open, None);

        let committed = harness.env.login.committed_attempts();
        let committed: Vec<_> = committed
            .iter()
            .map(|(uid, epoch, _)| (*uid, epoch.get()))
            .collect();
        assert_eq!(committed, [(Uid(10001), 7)]);
        assert_eq!(harness.env.login.load(), 2);
        assert!(
            harness
                .env
                .login
                .cancel_attempts(Uid(10001), CloseReason::ServerKick)
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_transfer_timeout_ends_only_its_own_transfer() {
        use crate::coop::testing::{Coop, GUEST, HOST};

        let coop = Coop::pair(open_shen_proto::game::MpSettingType::ENTER_AFTER_APPLY).await;
        let env = coop.harness.env.clone();
        let session = env.sessions.session(coop.harness.gate.key(8)).unwrap();
        let pending = || PendingTransfer {
            session: session.clone(),
            target: Target::Player(HOST),
        };

        env.login
            .begin_transfer(GUEST, pending(), env.sessions.clone());
        coop.pass(20).await;
        assert!(env.login.take_transfer(GUEST).is_some());

        env.login
            .begin_transfer(GUEST, pending(), env.sessions.clone());
        coop.pass(15).await;
        assert!(env.login.take_transfer(GUEST).is_some());

        coop.shutdown().await;
    }
}
