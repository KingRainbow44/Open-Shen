//! Node bookkeeping: presence, player status, re-announce, kicks and the save events.

use std::collections::HashSet;
use std::time::Duration;

use open_shen_data::DataVersion;
use open_shen_ecs::persist::mark_dirty;
use open_shen_ecs::prelude::PlayerIndex;
use open_shen_transport::catalogue::{game, node, sdk};
use open_shen_transport::proto::{
    Endpoint, KickPlayerNotify, LoginAbortNotify, NicknameChangedNotify, PlayerPresence,
    PlayerStatus, PlayerStatusNotify, ReannounceReq, ReannounceRsp, TunnelSessionTransfer,
};
use open_shen_transport::tunnel::OutboundBatch;
use open_shen_transport::{
    Broker, BrokerError, Context, Delivery, Load, LoadReport, Presence, PresenceEvent, Scope,
    ServerState,
};
use open_shen_types::{CloseReason, Uid};
use open_shen_world_group::persist::{BlockStore, mark_block_dirty};
use rand::SeedableRng;
use rand::rngs::StdRng;
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;
use tokio::time::{Instant, MissedTickBehavior};
use tokio_util::sync::CancellationToken;
use tracing::{Instrument, debug, error, info, warn};

use super::account::{SdkSequences, run_rechecks};
use super::resend::{Sent, Uids, resend};
use super::{LoginEpoch, PendingTransfer, nickname};
use crate::commands::line::remote;
use crate::runtime::{RuntimeEnv, SessionRef, SessionTable, WorldCx};
use crate::save::offline;
use crate::save::queue::{AckOutcome, AfterAck, AggregateKey, SaveEvent};
use crate::save::{LeaveReason, leave_world};

/// The endpoint name node's region table lists a game's tunnel listener under.
pub(crate) const TUNNEL_ENDPOINT: &str = "tunnel";

/// The first wait before re-announcing what node left unanswered, doubled each time.
const REANNOUNCE_RETRY: Duration = Duration::from_secs(1);
const REANNOUNCE_RETRY_MAX: Duration = Duration::from_secs(30);

pub(crate) fn status(
    uid: Uid,
    presence: PlayerPresence,
    epoch: LoginEpoch,
    session: Option<&SessionRef>,
) -> PlayerStatus {
    PlayerStatus {
        uid: uid.0,
        presence,
        login_epoch: epoch.get(),
        gate_id: session.map_or(0, |session| session.key.gate.get()),
        session_id: session.map_or(0, |session| session.key.session.get()),
        ..PlayerStatus::default()
    }
}

/// Published at once, one status per notify, off the caller's task, on a fresh player trace.
pub(crate) fn publish_status(env: &RuntimeEnv, status: PlayerStatus) {
    let context = Context::for_player(Uid(status.uid));
    publish_status_on(env, status, &context);
}

/// `publish_status` on a trace the caller already has, such as a failed login's.
pub(crate) fn publish_status_on(env: &RuntimeEnv, status: PlayerStatus, context: &Context) {
    env.login.sent.record(Sent::Status(status.clone()));
    let broker = env.broker.clone();
    let context = context.clone();
    env.login
        .spawn(async move { publish(&broker, status, &context).await });
}

pub(crate) async fn publish(broker: &Broker, status: PlayerStatus, context: &Context) {
    let route = broker.topic(&node::PLAYER_STATUS);
    let notify = PlayerStatusNotify {
        players: vec![status],
        ..PlayerStatusNotify::default()
    };

    if let Err(error) = broker.publish(&route, &notify, context).await {
        warn!(
            "player status for {} not published: {error}",
            notify.players[0].uid
        );
    }
}

/// `Offline` first, then a pending transfer, so the gate's login for it finds the player free.
pub(crate) fn went_offline(env: &RuntimeEnv, uid: Uid, epoch: LoginEpoch) {
    let transfer = env.login.take_transfer(uid);

    if let Some(console) = env.console.get() {
        let target = transfer.as_ref().map(|transfer| transfer.target);
        console.targets().forget_unless_transfer(uid, target);
    }

    let (broker, sessions) = (env.broker.clone(), env.sessions.clone());
    let status = status(uid, PlayerPresence::OFFLINE, epoch, None);
    env.login.sent.record(Sent::Status(status.clone()));
    let context = Context::for_player(uid);
    env.login.spawn(async move {
        publish(&broker, status, &context).await;
        if let Some(transfer) = transfer {
            send_transfer(&sessions, uid, transfer);
        }
    });
}

/// The gate re-points the session and this game forgets it, as the gate sends no close for it.
fn send_transfer(sessions: &SessionTable, uid: Uid, transfer: PendingTransfer) {
    let PendingTransfer { session, target } = transfer;
    if !sessions.end_transfer(&session) {
        debug!("session of {} closed before its transfer", uid.0);
        return;
    }

    let mut batch = OutboundBatch::default();
    let transfer = TunnelSessionTransfer {
        target: Some(target.to_proto()),
        ..TunnelSessionTransfer::default()
    };

    batch.session_transfer(session.key.session, &transfer);

    match session.tunnel.send(batch) {
        Ok(()) => info!("player {} transferred to {target:?}", uid.0),
        Err(error) => warn!("transfer of {} not sent: {error}", uid.0),
    }
}

pub(crate) fn publish_abort(env: &RuntimeEnv, uid: Uid, epoch: LoginEpoch, context: &Context) {
    let broker = env.broker.clone();
    let context = context.clone();
    let notify = LoginAbortNotify {
        uid: uid.0,
        login_epoch: epoch.get(),
        ..LoginAbortNotify::default()
    };
    env.login.sent.record(Sent::Abort(notify.clone()));
    env.login.spawn(async move {
        let route = broker.topic(&node::LOGIN_ABORT);
        if let Err(error) = broker.publish(&route, &notify, &context).await {
            warn!("login abort for {} not published: {error}", uid.0);
        }
    });
}

/// Online players with their session, save-wait players without, and each home claimed here.
pub(crate) fn reannounce_request(env: &RuntimeEnv) -> ReannounceReq {
    let mut players = Vec::new();
    let mut listed = HashSet::new();

    // A committed login's epoch is newer than the one a rebinding player still holds here.
    for (uid, epoch, session) in env.login.committed_attempts() {
        if listed.insert(uid) {
            players.push(status(uid, PlayerPresence::ONLINE, epoch, Some(&session)));
        }
    }

    for (uid, online) in env.login.locator.entries() {
        if listed.insert(uid) {
            let session = online.session.as_ref();
            players.push(status(uid, PlayerPresence::ONLINE, online.epoch, session));
        }
    }

    for uid in env.login.waits.uids() {
        if let Some(waiting) = env.login.waits.get(uid)
            && listed.insert(uid)
        {
            players.push(status(uid, PlayerPresence::SAVE_WAIT, waiting.epoch, None));
        }
    }

    ReannounceReq {
        players,
        homes: crate::coop::announced_homes(env),
        ..ReannounceReq::default()
    }
}

/// Kicks every conflicting uid with `ServerRelogin`.
///
/// Another game or node's refusal won it.
pub(crate) fn on_reannounce_rsp(env: &RuntimeEnv, rsp: ReannounceRsp) {
    for uid in rsp.conflicting_uids {
        warn!("node gave {uid} to another login, kicking it here");
        kick(env, Uid(uid), CloseReason::ServerRelogin);
    }
    crate::coop::on_conflicting_homes(env, &rsp.conflicting_homes);
}

/// A login still before its commit is cancelled, and a present player leaves with the reason.
pub(crate) fn kick(env: &RuntimeEnv, uid: Uid, reason: CloseReason) {
    let cancelled = env.login.cancel_attempts(uid, reason);
    let Some(world) = env.login.locator.world_of(uid) else {
        if !cancelled {
            debug!("kick for {} who is not here", uid.0);
        }
        return;
    };

    let leaving = async move {
        let leave = move |cx: &mut WorldCx<'_>| leave_world(cx, uid, LeaveReason::Kick(reason));
        if let Err(error) = world.run(leave).await {
            debug!("kicking {} failed: {error}", uid.0);
        }
    };

    env.login.spawn(leaving.in_current_span());
}

/// Acks complete save-wait entries, foreign writes drop the player, failures re-dirty them.
pub(crate) async fn run_save_events(env: RuntimeEnv, mut events: mpsc::Receiver<SaveEvent>) {
    while let Some(event) = events.recv().await {
        on_save_event(&env, event);
    }
}

fn on_save_event(env: &RuntimeEnv, event: SaveEvent) {
    if let AggregateKey::Home(owner) = event.key() {
        return crate::coop::on_home_save_event(env, owner, event);
    }

    match event {
        SaveEvent::Acked { key, version, outcome, after_ack } => {
            on_acked(env, key, version, outcome, after_ack);
        }
        SaveEvent::Foreign { key, sent, stored } => on_foreign(env, key, sent, stored),
        SaveEvent::Failed { key, version } => on_failed(env, key, version),
    }
}

/// Trims the acked offline ops and completes a save-wait entry the ack covers.
fn on_acked(
    env: &RuntimeEnv,
    key: AggregateKey,
    version: DataVersion,
    outcome: AckOutcome,
    after_ack: AfterAck,
) {
    let uid = key.uid();
    if outcome == AckOutcome::Written
        && let AfterAck::TrimOfflineOps { upto } = after_ack
    {
        offline::trim(env, uid, upto);
    }

    if let Some(done) = env.login.waits.mark_acked(key, version) {
        went_offline(env, uid, done.epoch);
    }
}

/// Drops our copy of the player and ends its session, as dbgate holds another writer's save.
fn on_foreign(env: &RuntimeEnv, key: AggregateKey, sent: DataVersion, stored: DataVersion) {
    let uid = key.uid();
    error!(
        "dbgate holds version {} of another writer for {key:?}, ours was {}; dropping our copy",
        stored.0, sent.0
    );

    if let Some(dropped) = env.login.waits.remove(uid) {
        publish_status(
            env,
            status(uid, PlayerPresence::OFFLINE, dropped.epoch, None),
        );
    }

    if let Some(transfer) = env.login.take_transfer(uid) {
        env.sessions
            .kick_session(&transfer.session, CloseReason::ServerKick);
    }

    let Some(world) = env.login.locator.world_of(uid) else {
        return;
    };

    env.login.spawn(async move {
        let leave = move |cx: &mut WorldCx<'_>| leave_world(cx, uid, LeaveReason::ForeignWrite);
        if let Err(error) = world.run(leave).await {
            debug!("dropping {} after a foreign write failed: {error}", uid.0);
        }
    });
}

/// Marks the refused state dirty in its world so the next save sends it again.
fn on_failed(env: &RuntimeEnv, key: AggregateKey, version: DataVersion) {
    let uid = key.uid();
    error!(
        "save of {key:?} version {} was refused and will not be retried",
        version.0
    );

    let Some(world) = env.login.locator.world_of(uid) else {
        return;
    };

    env.login.spawn(async move {
        if let Err(error) = world.run(move |cx| redirty(cx, key)).await {
            debug!("marking {} dirty failed: {error}", uid.0);
        }
    });
}

/// The refused state goes out again with the next save instead of being forgotten.
fn redirty(cx: &mut WorldCx<'_>, key: AggregateKey) {
    match key {
        AggregateKey::Player(uid) => {
            let index = cx.world.resource::<PlayerIndex>();
            if let Some(player) = index.get(uid) {
                mark_dirty(cx.world, player);
            }
        }
        AggregateKey::Block(_, block) => {
            if cx.world.contains_resource::<BlockStore>() {
                mark_block_dirty(cx.world, block);
            }
        }
        AggregateKey::Home(_) => {}
    }
}

/// Presence plus the kick and account change feeds.
///
/// `stop` drains, unregisters and waits.
pub struct PresenceTask {
    presence: Presence,
    load: watch::Sender<LoadReport>,
    task: JoinHandle<()>,
    stop: CancellationToken,
}

impl PresenceTask {
    /// Node chooses no new logins here from the next heartbeat on.
    pub fn drain(&self) {
        self.load
            .send_modify(|report| report.state = ServerState::Draining);
    }

    pub async fn stop(self) {
        self.stop.cancel();
        if let Err(error) = self.task.await {
            warn!("presence events task ended abnormally: {error}");
        }
        self.presence.stop().await;
    }
}

/// Registers with the region's node, cancelling `superseded` if a newer process owns the id.
pub async fn start_presence(
    env: &RuntimeEnv,
    tunnel_endpoint: String,
    heartbeat: Duration,
    superseded: CancellationToken,
) -> Result<PresenceTask, BrokerError> {
    let reconnects = env.broker.reconnects();
    start_presence_with(env, tunnel_endpoint, heartbeat, superseded, reconnects).await
}

/// `start_presence` with the broker's reconnect count handed in, which tests bump themselves.
pub(super) async fn start_presence_with(
    env: &RuntimeEnv,
    tunnel_endpoint: String,
    heartbeat: Duration,
    superseded: CancellationToken,
    mut reconnects: watch::Receiver<u64>,
) -> Result<PresenceTask, BrokerError> {
    let broker = env.broker.clone();
    let Scope::Region(region) = broker.scope().clone() else {
        unreachable!("the game is a regional server");
    };

    // Step 1: Subscribe to the kick, offline op, account, recheck and resync feeds.
    let kicks = broker.topic_to(&game::PLAYER_KICK, broker.identity().id);
    let mut kicks = broker.subscribe(&kicks, Delivery::Fanout).await?;
    let pushes = broker.topic_to(&game::PUSH_OFFLINE_OP, broker.identity().id);
    let mut pushes = broker.subscribe(&pushes, Delivery::Fanout).await?;
    let account_changes = broker.topic(&sdk::ACCOUNT_CHANGED);
    let mut account_changes = broker.subscribe(&account_changes, Delivery::Fanout).await?;
    let sdk_back = broker.topic(&node::SDK_BACK);
    let mut sdk_back = broker.subscribe(&sdk_back, Delivery::Fanout).await?;
    let resyncs = broker.topic(&node::RESYNC);
    let mut resyncs = broker.subscribe(&resyncs, Delivery::Fanout).await?;
    let reannounce_asks = broker.topic(&node::REANNOUNCE_ASK);
    let mut reannounce_asks = broker.subscribe(&reannounce_asks, Delivery::Fanout).await?;

    // Step 2: Register with node.
    let endpoints = vec![Endpoint {
        name: TUNNEL_ENDPOINT.to_owned(),
        address: tunnel_endpoint,
        ..Endpoint::default()
    }];

    let commands = remote::reported(&env.commands.get());
    let (load, load_rx) = watch::channel(LoadReport::default());
    let (presence, mut events) =
        Presence::start(broker, region, endpoints, commands, load_rx, heartbeat);

    // Step 3: Serve the feeds and the load report until stopped.
    let stop = CancellationToken::new();
    let (env, task_stop, load_tx) = (env.clone(), stop.clone(), load.clone());
    let command_list = presence.command_list();
    let mut command_changes = env.commands.changes();
    let task = tokio::spawn(async move {
        let mut report = tokio::time::interval(heartbeat);
        report.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let mut account_feed = true;
        let mut reconnect_feed = true;
        let mut sequences = SdkSequences::default();
        let (recheck, triggers) = watch::channel(0_u64);
        let trigger = || recheck.send_modify(|bumps| *bumps += 1);
        let rechecks = run_rechecks(env.clone(), triggers, jitter_rng());
        let rechecks = tokio::spawn(rechecks.in_current_span());
        let (owed, owing) = mpsc::unbounded_channel();
        let reannounces = tokio::spawn(run_reannounces(env.clone(), owing).in_current_span());
        loop {
            tokio::select! {
                biased;
                () = task_stop.cancelled() => break,
                Some(event) = events.recv() => match event {
                    PresenceEvent::Registered { .. } => info!("registered with node"),
                    PresenceEvent::NodeRestarted { .. } => {
                        let _ = owed.send(Uids::All);
                    }
                    PresenceEvent::Superseded => {
                        error!("a newer game process owns this server id, stopping");
                        superseded.cancel();
                    }
                },
                Some(kick) = kicks.next() => {
                    kick.context.span().in_scope(|| on_kick(&env, kick.message));
                }
                Some(push) = pushes.next() => offline::on_push(&env, push.message),
                Ok(()) = command_changes.changed() => {
                    command_list.send_replace(remote::reported(&env.commands.get()));
                }
                change = account_changes.next(), if account_feed => match change {
                    Some(change) => change.context.span().in_scope(|| {
                        if sequences.missed(&change.message, Instant::now()) {
                            debug!("an account change from sdk was lost, rechecking");
                            trigger();
                        }
                        super::account::on_account_changed(&env, change.message);
                    }),
                    None => {
                        warn!("sdk's account change feed ended; banned accounts keep playing here");
                        account_feed = false;
                    }
                },
                Some(_) = sdk_back.next() => trigger(),
                Some(resync) = resyncs.next() => {
                    let resync = resync.message;
                    let uids = Uids::named(resync.partition_count, &resync.partitions);
                    resend(&env.broker, &env.login.sent, &uids).await;
                }
                Some(ask) = reannounce_asks.next() => {
                    let ask = ask.message;
                    let _ = owed.send(Uids::named(ask.partition_count, &ask.partitions));
                }
                changed = reconnects.changed(), if reconnect_feed => match changed {
                    Ok(()) => trigger(),
                    Err(_) => reconnect_feed = false,
                },
                _ = report.tick() => {
                    let current = env.login.load();
                    load_tx.send_modify(|report| report.load = Load { current, max: 0 });
                    env.login.record_players();
                }
            }
        }

        rechecks.abort();
        reannounces.abort();
    });

    Ok(PresenceTask { presence, load, task, stop })
}

/// Seeded in tests, so a recheck's waits are the same on every run.
fn jitter_rng() -> StdRng {
    if cfg!(test) {
        StdRng::seed_from_u64(0x5eed)
    } else {
        rand::make_rng()
    }
}

fn on_kick(env: &RuntimeEnv, notify: KickPlayerNotify) {
    let reason = CloseReason::from_code(notify.reason).unwrap_or(CloseReason::ServerKick);
    kick(env, Uid(notify.uid), reason);
}

/// Re-announces what node asks for until it answers for every partition.
///
/// The wait grows after each partial answer.
/// A new ask joins what is still owed and goes out at once.
async fn run_reannounces(env: RuntimeEnv, mut asks: mpsc::UnboundedReceiver<Uids>) {
    let mut owed: Option<Uids> = None;
    let mut pause = REANNOUNCE_RETRY;
    loop {
        let waiting = owed.is_some();
        let retry = async move {
            match waiting {
                true => tokio::time::sleep(pause).await,
                false => std::future::pending().await,
            }
        };
        tokio::select! {
            ask = asks.recv() => {
                let Some(ask) = ask else {
                    return;
                };
                match &mut owed {
                    Some(uids) => uids.merge(ask),
                    None => owed = Some(ask),
                }
                pause = REANNOUNCE_RETRY;
            }
            () = retry => pause = (pause * 2).min(REANNOUNCE_RETRY_MAX),
        }

        if let Some(uids) = owed.take() {
            owed = reannounce(&env, uids).await;
        }
    }
}

/// Announces the players and homes `uids` names, returning what node still owes.
async fn reannounce(env: &RuntimeEnv, uids: Uids) -> Option<Uids> {
    let mut request = reannounce_request(env);
    request
        .players
        .retain(|player| uids.contains(Uid(player.uid)));
    request
        .homes
        .retain(|home| uids.contains(Uid(home.owner_uid)));
    if request.players.is_empty() && request.homes.is_empty() {
        return None;
    }

    let (players, homes) = (request.players.len(), request.homes.len());
    info!("re-announcing {players} players and {homes} homes to node");
    let route = env.broker.route(&node::PLAYER_REANNOUNCE);
    let answered = env
        .broker
        .request(&route, &request, &Context::new_trace())
        .await;
    let rsp = match answered {
        Ok(rsp) => rsp,
        Err(error) => {
            warn!("re-announce failed, sending it again: {error}");
            return Some(uids);
        }
    };

    let missing = &rsp.missing_partitions;
    let owed = (!missing.is_empty()).then(|| Uids::named(rsp.partition_count, missing));
    on_reannounce_rsp(env, rsp);
    match owed {
        Some(owed) => {
            warn!("node served none of {owed:?} yet, re-announcing them again");
            Some(owed)
        }
        None => {
            env.login.spawn(reannounce_nicknames(env.clone()));
            None
        }
    }
}

/// Sends each world's nicknames as read, so a rename can only race the one publish.
async fn reannounce_nicknames(env: RuntimeEnv) {
    let route = env.broker.topic(&node::PLAYER_NICKNAME);
    for world in env.directory.handles() {
        let players = match world.run(|cx| nickname::nicknames(cx.world)).await {
            Ok(players) if players.is_empty() => continue,
            Ok(players) => players,
            Err(error) => {
                debug!("nicknames of a world not read: {error}");
                continue;
            }
        };

        let notify = NicknameChangedNotify { players, ..NicknameChangedNotify::default() };
        let context = Context::new_trace();
        if let Err(error) = env.broker.publish(&route, &notify, &context).await {
            warn!("re-announced nicknames not published: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_data::DataVersion;
    use open_shen_types::{AccountId, PermissionSet, UnixMillis};

    use super::*;
    use crate::config::LoginSaveConfig;
    use crate::login::OnlineEntry;
    use crate::runtime::WorldHandle;
    use crate::runtime::testing::{Harness, big, login_registry, until};
    use crate::save::wait::{BlockCoverage, SaveWaitEntry};

    #[tokio::test(start_paused = true)]
    async fn a_node_resync_resends_each_players_newest_status() {
        let mut harness = Harness::new(login_registry(), LoginSaveConfig::default()).await;
        let heartbeat = Duration::from_secs(1);
        let endpoint = "mem".to_owned();
        let presence = start_presence(&harness.env, endpoint, heartbeat, CancellationToken::new());
        let presence = presence.await.unwrap();
        let epoch = LoginEpoch::new(3).unwrap();
        publish_status(
            &harness.env,
            status(Uid(10001), PlayerPresence::SAVE_WAIT, epoch, None),
        );
        went_offline(&harness.env, Uid(10001), epoch);
        publish_status(
            &harness.env,
            status(Uid(10002), PlayerPresence::ONLINE, epoch, None),
        );
        for _ in 0..3 {
            harness.node.next_status().await;
        }

        harness.resync().await;
        let resent = harness.node.next_statuses().await;

        let resent: Vec<_> = resent
            .iter()
            .map(|status| (status.uid, status.presence))
            .collect();
        let expected = [
            (10001, PlayerPresence::OFFLINE),
            (10002, PlayerPresence::ONLINE),
        ];
        assert_eq!(resent, expected);
        presence.stop().await;
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_resync_naming_partitions_resends_only_the_uids_in_them() {
        let mut harness = Harness::new(login_registry(), LoginSaveConfig::default()).await;
        let presence = start_presence(
            &harness.env,
            "mem".to_owned(),
            Duration::from_secs(1),
            CancellationToken::new(),
        );
        let presence = presence.await.unwrap();
        let epoch = LoginEpoch::new(3).unwrap();
        for uid in [10001, 10002] {
            publish_status(
                &harness.env,
                status(Uid(uid), PlayerPresence::ONLINE, epoch, None),
            );
            harness.node.next_status().await;
        }

        harness.resync_partitions(2, vec![0]).await;
        let resent = harness.node.next_statuses().await;

        let resent: Vec<u32> = resent.iter().map(|status| status.uid).collect();
        assert_eq!(resent, [10002]);
        presence.stop().await;
        harness.shutdown().await;
    }

    fn save_wait(epoch: u64) -> SaveWaitEntry {
        SaveWaitEntry {
            epoch: LoginEpoch::new(epoch).unwrap(),
            version: DataVersion(2),
            envelope: Some(Arc::default()),
            account: AccountId(1),
            created_at: UnixMillis(0),
            blocks: Default::default(),
            coverage: BlockCoverage::Every,
            player_acked: false,
        }
    }

    /// Node answered for partition 0 only, so partition 1's uid is sent again, alone, later.
    #[tokio::test(start_paused = true)]
    async fn a_reannounce_is_sent_again_for_the_partitions_node_left_unanswered() {
        let harness = Harness::new(login_registry(), LoginSaveConfig::default()).await;
        harness.env.login.waits.insert(Uid(10001), save_wait(3));
        harness.env.login.waits.insert(Uid(10002), save_wait(4));
        let mut reannounces = harness.reannounces().await;
        let presence = start_presence(
            &harness.env,
            "mem".to_owned(),
            Duration::from_secs(1),
            CancellationToken::new(),
        );
        let presence = presence.await.unwrap();

        harness.ask_reannounce(2, vec![0, 1]).await;
        let first = reannounces.next().await.unwrap();
        let first_at = Instant::now();
        let mut uids: Vec<u32> = first
            .message
            .players
            .iter()
            .map(|player| player.uid)
            .collect();
        uids.sort_unstable();
        let partial = ReannounceRsp {
            partition_count: 2,
            missing_partitions: vec![1],
            ..ReannounceRsp::default()
        };
        first.reply(&partial).await.unwrap();
        let second = reannounces.next().await.unwrap();
        let waited = first_at.elapsed();
        let again: Vec<u32> = second
            .message
            .players
            .iter()
            .map(|player| player.uid)
            .collect();
        second.reply(&ReannounceRsp::default()).await.unwrap();
        let third = tokio::time::timeout(Duration::from_secs(60), reannounces.next()).await;

        assert_eq!(uids, [10001, 10002]);
        assert_eq!(again, [10001]);
        assert!(waited >= Duration::from_secs(1), "{waited:?}");
        assert!(
            third.is_err(),
            "every partition answered, so nothing is sent again"
        );
        presence.stop().await;
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_node_restart_reannounces_each_home_claimed_here() {
        let harness = Harness::new(login_registry(), LoginSaveConfig::default()).await;
        harness.env.homes.claimed(Uid(10003), 9);
        harness.env.homes.claimed(Uid(10002), 4);

        let request = reannounce_request(&harness.env);

        let homes: Vec<(u32, u64)> = request
            .homes
            .iter()
            .map(|home| (home.owner_uid, home.home_epoch))
            .collect();
        assert_eq!(homes, [(10002, 4), (10003, 9)]);
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_node_restart_reannounces_online_and_save_wait_players() {
        let mut harness = Harness::new(login_registry(), LoginSaveConfig::default()).await;
        harness.log_in_new(7, 10001).await;
        let waiting = SaveWaitEntry {
            epoch: LoginEpoch::new(3).unwrap(),
            version: DataVersion(2),
            envelope: Some(Arc::default()),
            account: AccountId(10002),
            created_at: UnixMillis(0),
            blocks: Default::default(),
            coverage: BlockCoverage::Every,
            player_acked: false,
        };

        harness.env.login.waits.insert(Uid(10002), waiting);

        let mut request = reannounce_request(&harness.env);
        request.players.sort_by_key(|player| player.uid);
        let online = &request.players[0];
        let key = harness.gate.key(7);
        assert_eq!(
            (online.uid, online.presence),
            (10001, PlayerPresence::ONLINE)
        );
        assert_eq!((online.login_epoch, online.gate_id), (7, key.gate.get()));
        assert_eq!(online.session_id, key.session.get());
        let saving = &request.players[1];
        assert_eq!(
            (saving.uid, saving.presence),
            (10002, PlayerPresence::SAVE_WAIT)
        );
        assert_eq!(saving.login_epoch, 3);
        assert!(request.homes.is_empty());
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_reannounce_lists_each_uid_once_with_committed_logins_still_loading() {
        let mut harness = Harness::new(login_registry(), LoginSaveConfig::default()).await;
        harness.log_in_new(7, 10001).await;
        let waiting = SaveWaitEntry {
            epoch: LoginEpoch::new(3).unwrap(),
            version: DataVersion(2),
            envelope: Some(Arc::default()),
            account: AccountId(10001),
            created_at: UnixMillis(0),
            blocks: Default::default(),
            coverage: BlockCoverage::Every,
            player_acked: false,
        };

        harness.env.login.waits.insert(Uid(10001), waiting);
        harness.start_login(8, 10002);
        harness.node.commit().await;
        let _load = harness.dbgate.next_load().await;

        let mut request = reannounce_request(&harness.env);
        request.players.sort_by_key(|player| player.uid);
        let listed: Vec<_> = request
            .players
            .iter()
            .map(|player| (player.uid, player.presence, player.login_epoch))
            .collect();
        let expected = [
            (10001, PlayerPresence::ONLINE, 7),
            (10002, PlayerPresence::ONLINE, 8),
        ];
        assert_eq!(listed, expected);
        assert_eq!(
            request.players[1].session_id,
            harness.gate.key(8).session.get()
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_reannounce_lists_a_committed_rebind_at_its_new_epoch() {
        let mut harness = Harness::new(login_registry(), LoginSaveConfig::default()).await;
        let (world, _inbox) = WorldHandle::unserved(big(10001), 1);
        let online = OnlineEntry {
            world,
            session: None,
            epoch: LoginEpoch::new(3).unwrap(),
            account: AccountId(10001),
            permissions: PermissionSet::empty(),
            created_at: UnixMillis(0),
            account_updated_at: Default::default(),
            operator: None,
        };

        harness.env.login.locator.insert(Uid(10001), online);
        harness.start_login(7, 10001);
        harness.node.commit().await;
        until(|| !harness.env.login.committed_attempts().is_empty()).await;

        let request = reannounce_request(&harness.env);
        let [player] = request.players.as_slice() else {
            panic!("one player expected, got {:?}", request.players);
        };

        assert_eq!((player.uid, player.login_epoch), (10001, 7));
        assert_eq!(player.session_id, harness.gate.key(7).session.get());
    }

    #[tokio::test(start_paused = true)]
    async fn a_conflicting_uid_in_the_reannounce_reply_is_kicked_with_server_relogin() {
        let mut harness = Harness::new(login_registry(), LoginSaveConfig::default()).await;
        harness.log_in_new(7, 10001).await;
        let rsp = ReannounceRsp {
            conflicting_uids: vec![10001],
            ..ReannounceRsp::default()
        };

        on_reannounce_rsp(&harness.env, rsp);
        assert_eq!(harness.gate.closed(7).await, CloseReason::ServerRelogin);
        harness.shutdown().await;
    }
}
