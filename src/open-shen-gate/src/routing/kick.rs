//! Kicks: a game's own, node declaring a game down, and sdk banning or deleting an account.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use open_shen_proto::game::ServerDisconnectClientNotify;
use open_shen_proto::{MessageKind, Packet};
use open_shen_transport::proto::{
    AccountChange, AccountChangedNotify, ServerChange, ServerChangedNotify,
};
use open_shen_transport::{ServerId, ServiceKind, Subscription};
use open_shen_types::{AccountId, ClientSeq, CloseReason, UnixMillis};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;
use tracing::{debug, warn};

use crate::routing::{Phase, Routing, RoutingDeps};
use crate::session::cipher::OutboundKey;
use crate::session::outbound::Outbound;
use crate::session::{DriverCmd, Flush, SessionInput};
use crate::table::{SessionHandle, SessionTable};

/// How long a game's kick replies get to reach the client before KCP drops it.
pub(crate) const KICK_GRACE: Duration = Duration::from_secs(5);

/// `ServerDisconnectClientNotify` when the client's version has it, then a close after flush.
pub(crate) fn game_kick(out: &mut Outbound<'_>, reason: CloseReason) {
    let has_notify = out.version().is_some_and(|version| {
        version
            .cmd_id(MessageKind::ServerDisconnectClientNotify)
            .is_some()
    });
    if has_notify {
        let notify = Packet::ServerDisconnectClientNotify(Box::new(ServerDisconnectClientNotify {
            data: reason.code(),
            ..ServerDisconnectClientNotify::default()
        }));
        if let Err(error) = out.send(&notify, ClientSeq::NONE, Flush::Now, OutboundKey::Current) {
            debug!("kick notify not sent: {error}");
        }
    }
    out.close_after_flush(reason, Instant::now() + KICK_GRACE);
}

/// Closes every session on `game`, even one whose tunnel still looks open.
pub(crate) fn close_game_sessions(
    table: &SessionTable,
    driver: &mpsc::Sender<DriverCmd>,
    game: ServerId,
) {
    for handle in table.snapshot() {
        if handle.game() == Some(game) {
            let reason = CloseReason::ServerShutdown;
            kick(&handle, SessionInput::Kick(reason), reason, driver);
        }
    }
}

/// Hands the session `input`, or has KCP close it with `reason` when its inbox is full.
fn kick(
    handle: &SessionHandle,
    input: SessionInput,
    reason: CloseReason,
    driver: &mpsc::Sender<DriverCmd>,
) {
    if handle.inbox.try_send(input).is_ok() {
        return;
    }
    close(handle, reason, driver);
}

fn close(handle: &SessionHandle, reason: CloseReason, driver: &mpsc::Sender<DriverCmd>) {
    let close = DriverCmd::Close {
        conv: handle.conv,
        reason,
    };
    if driver.try_send(close).is_err() {
        debug!(
            "session {} not closed, its inbox and the udp task are full",
            handle.id.get()
        );
    }
}

impl Routing {
    /// sdk banned or deleted the account; a routed session is its game's to kick.
    pub(crate) fn on_account_kick(&mut self) -> Option<CloseReason> {
        match self.phase {
            Phase::Routed { .. } | Phase::Rejected | Phase::Closed => None,
            _ => Some(CloseReason::ServerKick),
        }
    }
}

/// Until `stop`, kicks every session of an account sdk bans or deletes.
pub(crate) async fn watch_account_changes(
    mut changes: Subscription<AccountChangedNotify>,
    table: Arc<SessionTable>,
    driver: mpsc::Sender<DriverCmd>,
    stop: CancellationToken,
) {
    loop {
        let change = tokio::select! {
            () = stop.cancelled() => return,
            change = changes.next() => change,
        };
        let Some(change) = change else {
            warn!("sdk's account change feed ended; banned accounts keep their unrouted sessions");
            return;
        };
        let _span = change.context.span().entered();
        let Some(account) = closed_account(&change.message, UnixMillis::now()) else {
            continue;
        };
        let info = change.message.account.as_ref();
        let updated_at = info.map_or(0, |info| info.updated_at_ms);
        debug!("sdk closed account {account}, kicking its sessions");
        kick_account(&table, account, updated_at, &driver);
    }
}

/// A full inbox gets a KCP close only with no game yet; once pointed at a game it is the game's.
fn kick_account(
    table: &SessionTable,
    account: AccountId,
    updated_at: u64,
    driver: &mpsc::Sender<DriverCmd>,
) {
    for handle in table.snapshot() {
        if !closes(&handle, account, updated_at) {
            continue;
        }
        if handle.inbox.try_send(SessionInput::AccountKick).is_ok() {
            continue;
        }
        if handle.game().is_some() {
            debug!(
                "session {} with a game left open, its inbox is full",
                handle.id.get()
            );
            continue;
        }
        close(&handle, CloseReason::ServerKick, driver);
    }
}

/// A session of `account` whose token check did not read a newer row; 0 is an unstamped sdk's.
fn closes(handle: &SessionHandle, account: AccountId, updated_at: u64) -> bool {
    let checked = handle.account_updated_at.load(Ordering::Relaxed);
    handle.account.get() == Some(&account) && (updated_at == 0 || checked <= updated_at)
}

/// The account a `BANNED` or `DELETED` names, or any change whose row is banned or deleted.
fn closed_account(change: &AccountChangedNotify, now: UnixMillis) -> Option<AccountId> {
    let account = change.account.as_ref()?;
    let closes = [AccountChange::BANNED, AccountChange::DELETED].contains(&change.change)
        || account.deleted_at_ms != 0
        || account.banned_until_ms > now.0;
    closes.then_some(AccountId(account.account_id))
}

/// Until `stop`, closes a game's sessions and its tunnel when node declares it down.
pub(crate) async fn watch_node_downs(
    mut changes: Subscription<ServerChangedNotify>,
    deps: Arc<RoutingDeps>,
    table: Arc<SessionTable>,
    driver: mpsc::Sender<DriverCmd>,
    stop: CancellationToken,
) {
    loop {
        let change = tokio::select! {
            () = stop.cancelled() => return,
            change = changes.next() => change,
        };
        let Some(change) = change else {
            warn!("node's server change feed ended; games node declares down stay routed");
            return;
        };
        // Dropped before the next await, so no other task logs inside it.
        let _span = change.context.span().entered();
        let Some((game, incarnation)) = downed_game(&change.message) else {
            continue;
        };
        let Some(tunnels) = deps.down_tunnels(game, incarnation) else {
            debug!(
                "node declared incarnation {incarnation} of game {} down, not the one we reach",
                game.get()
            );
            continue;
        };
        warn!(
            "node declared game {} down, closing its sessions",
            game.get()
        );
        close_game_sessions(&table, &driver, game);
        for tunnel in tunnels {
            tunnel.close();
        }
    }
}

/// The game and the incarnation node declared down.
fn downed_game(change: &ServerChangedNotify) -> Option<(ServerId, u64)> {
    let server = change.server.as_ref()?;
    let is_game = server.kind == ServiceKind::Game as u32;
    if !is_game || change.change != ServerChange::DOWN {
        return None;
    }
    Some((ServerId::new(server.server_id)?, server.incarnation))
}

#[cfg(test)]
mod tests {
    use std::net::SocketAddr;

    use open_shen_kcp::Conv;
    use open_shen_proto::Version;
    use open_shen_transport::catalogue::{node, sdk};
    use open_shen_transport::proto::{AccountInfo, ServerInfo, TransferTarget};
    use open_shen_transport::tunnel::{TunnelListener, TunnelTx};
    use open_shen_transport::{Broker, Delivery, InProcessBus};
    use tokio::task::JoinHandle;

    use super::*;
    use crate::routing::testing::{
        GAME, Harness, OTHER_GAME, Sent, broker, deps, game_listener, sdk_broker,
    };
    use crate::routing::{Grant, TunnelInput};
    use crate::table::SessionLease;

    fn session(
        table: &Arc<SessionTable>,
        game: Option<ServerId>,
    ) -> (SessionLease, mpsc::Receiver<SessionInput>) {
        let (inbox, receiver) = mpsc::channel(4);
        let peer = SocketAddr::from(([127, 0, 0, 1], 5000));
        let lease = table.insert(Conv::new(9).unwrap(), peer, inbox);
        lease.version.set(Version::V72).unwrap();
        lease.set_game(game);
        (lease, receiver)
    }

    fn kicked(receiver: &mut mpsc::Receiver<SessionInput>) -> Option<CloseReason> {
        match receiver.try_recv() {
            Ok(SessionInput::Kick(reason)) => Some(reason),
            _ => None,
        }
    }

    #[tokio::test]
    async fn node_down_for_a_game_closes_its_sessions() {
        let table = Arc::new(SessionTable::default());
        let (driver, _commands) = mpsc::channel(4);
        let (_on_game, mut on_game) = session(&table, Some(GAME));
        let (_elsewhere, mut elsewhere) = session(&table, Some(OTHER_GAME));
        let (_unrouted, mut unrouted) = session(&table, None);
        close_game_sessions(&table, &driver, GAME);
        assert_eq!(kicked(&mut on_game), Some(CloseReason::ServerShutdown));
        assert_eq!(kicked(&mut elsewhere), None);
        assert_eq!(kicked(&mut unrouted), None);
    }

    struct Watched {
        deps: Arc<RoutingDeps>,
        tunnel: TunnelTx,
        on_game: mpsc::Receiver<SessionInput>,
        node: Broker,
        stop: CancellationToken,
        watcher: JoinHandle<()>,
        _session: SessionLease,
        _listener: TunnelListener,
    }

    /// A watcher over node's changes, with one session routed on `GAME`'s remembered tunnel.
    async fn watched(bus: &InProcessBus) -> Watched {
        let (deps, _events) = deps(bus);
        let listener = game_listener(bus, GAME).await;
        let tunnel = deps.tunnel(GAME).await.unwrap();
        let table = Arc::new(SessionTable::default());
        let (driver, _commands) = mpsc::channel(4);
        let (session, on_game) = session(&table, Some(GAME));
        let route = deps.broker.topic(&node::SERVER_CHANGED);
        let changes = deps
            .broker
            .subscribe(&route, Delivery::Fanout)
            .await
            .unwrap();
        let stop = CancellationToken::new();
        let watcher = tokio::spawn(watch_node_downs(
            changes,
            deps.clone(),
            table,
            driver,
            stop.clone(),
        ));
        Watched {
            deps,
            tunnel,
            on_game,
            node: broker(bus, ServiceKind::Node, ServerId::new(9).unwrap()),
            stop,
            watcher,
            _session: session,
            _listener: listener,
        }
    }

    async fn publish(node: &Broker, kind: ServiceKind, change: ServerChange, incarnation: u64) {
        let notify = ServerChangedNotify {
            server: Some(ServerInfo {
                kind: kind as u32,
                server_id: GAME.get(),
                incarnation,
                ..ServerInfo::default()
            }),
            change,
            ..ServerChangedNotify::default()
        };
        let route = node.topic(&node::SERVER_CHANGED);
        node.publish(&route, &notify, &Default::default())
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn a_down_notice_from_node_closes_the_games_sessions_and_tunnel() {
        let bus = InProcessBus::new();
        let mut watched = watched(&bus).await;
        let incarnation = watched.tunnel.peer().incarnation.get();
        let node = &watched.node;
        publish(node, ServiceKind::Game, ServerChange::UP, incarnation).await;
        publish(node, ServiceKind::Gate, ServerChange::DOWN, incarnation).await;
        publish(node, ServiceKind::Game, ServerChange::DOWN, incarnation).await;
        let wait = Duration::from_secs(5);
        let kick = tokio::time::timeout(wait, watched.on_game.recv())
            .await
            .unwrap();
        assert!(matches!(
            kick,
            Some(SessionInput::Kick(CloseReason::ServerShutdown))
        ));
        assert!(watched.on_game.try_recv().is_err());
        assert!(watched.tunnel.is_closed());
        watched.stop.cancel();
        watched.watcher.await.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn a_down_for_another_incarnation_closes_nothing() {
        let bus = InProcessBus::new();
        let mut watched = watched(&bus).await;
        let older = watched.tunnel.peer().incarnation.get() - 1;
        publish(&watched.node, ServiceKind::Game, ServerChange::DOWN, older).await;
        let wait = Duration::from_secs(5);
        let kick = tokio::time::timeout(wait, watched.on_game.recv()).await;
        assert!(kick.is_err(), "a stale DOWN kicked the session");
        assert!(!watched.tunnel.is_closed());
        watched.stop.cancel();
        watched.watcher.await.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn a_late_down_for_a_lost_incarnation_leaves_sessions_opening_elsewhere() {
        let bus = InProcessBus::new();
        let mut watched = watched(&bus).await;
        let lost = watched.tunnel.peer().incarnation.get();
        watched.tunnel.close();
        assert!(watched.deps.forget_lost(GAME).is_some());
        let node = watched.node.clone();
        publish(&node, ServiceKind::Game, ServerChange::DOWN, lost).await;
        let wait = Duration::from_secs(5);
        let kick = tokio::time::timeout(wait, watched.on_game.recv()).await;
        assert!(kick.is_err(), "a DOWN for the lost incarnation kicked");
        publish(&node, ServiceKind::Game, ServerChange::DOWN, lost + 1).await;
        let kick = tokio::time::timeout(wait, watched.on_game.recv()).await;
        assert!(matches!(
            kick,
            Ok(Some(SessionInput::Kick(CloseReason::ServerShutdown)))
        ));
        watched.stop.cancel();
        watched.watcher.await.unwrap();
    }

    #[tokio::test]
    async fn a_game_kick_closes_after_flush_with_a_five_second_deadline() {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let _listener = game_listener(&bus, GAME).await;
        let tunnel = deps.tunnel(GAME).await.unwrap();
        let mut harness = Harness::new(&deps);
        harness.routing.phase = Phase::Routed { tunnel };
        let before = Instant::now();
        assert_eq!(
            harness.tunnel(TunnelInput::Closed(CloseReason::ServerKick)),
            None
        );
        let sent = harness.sent().await;
        let [
            Sent::Packet(Packet::ServerDisconnectClientNotify(notify), ClientSeq(1)),
            Sent::CloseAfterFlush(reason, at),
        ] = &sent[..]
        else {
            panic!("expected the disconnect notify then a close after flush, got {sent:?}");
        };
        assert_eq!(notify.data, CloseReason::ServerKick.code());
        assert_eq!(*reason, CloseReason::ServerKick);
        assert!(*at >= before + KICK_GRACE && *at <= Instant::now() + KICK_GRACE);
        assert!(matches!(harness.routing.phase, Phase::Closed));
    }

    fn account_session(
        table: &Arc<SessionTable>,
        account: u32,
    ) -> (SessionLease, mpsc::Receiver<SessionInput>) {
        let (lease, receiver) = session(table, Some(GAME));
        lease.account.set(AccountId(account)).unwrap();
        (lease, receiver)
    }

    async fn account_kicked(receiver: &mut mpsc::Receiver<SessionInput>) {
        let wait = Duration::from_secs(5);
        let input = tokio::time::timeout(wait, receiver.recv()).await.unwrap();
        assert!(matches!(input, Some(SessionInput::AccountKick)));
    }

    struct AccountWatch {
        table: Arc<SessionTable>,
        sdk: Broker,
        stop: CancellationToken,
        watcher: JoinHandle<()>,
    }

    impl AccountWatch {
        async fn start(bus: &InProcessBus) -> Self {
            let (deps, _events) = deps(bus);
            let route = deps.broker.topic(&sdk::ACCOUNT_CHANGED);
            let subscribed = deps.broker.subscribe(&route, Delivery::Fanout).await;
            let table = Arc::new(SessionTable::default());
            let (driver, _commands) = mpsc::channel(4);
            let stop = CancellationToken::new();
            let watcher =
                watch_account_changes(subscribed.unwrap(), table.clone(), driver, stop.clone());
            Self {
                table,
                sdk: sdk_broker(bus),
                stop,
                watcher: tokio::spawn(watcher),
            }
        }

        async fn publish(&self, account: u32, change: AccountChange) {
            self.publish_at(account, change, 0).await;
        }

        async fn publish_at(&self, account: u32, change: AccountChange, updated_at_ms: u64) {
            let info = AccountInfo {
                account_id: account,
                updated_at_ms,
                ..AccountInfo::default()
            };
            self.publish_info(info, change).await;
        }

        async fn publish_info(&self, account: AccountInfo, change: AccountChange) {
            let notify = AccountChangedNotify {
                account: Some(account),
                change,
                ..AccountChangedNotify::default()
            };
            let route = self.sdk.topic(&sdk::ACCOUNT_CHANGED);
            let context = Default::default();
            self.sdk.publish(&route, &notify, &context).await.unwrap();
        }

        async fn stop(self) {
            self.stop.cancel();
            self.watcher.await.unwrap();
        }
    }

    #[tokio::test]
    async fn account_ban_kicks_every_session_of_that_account() {
        let bus = InProcessBus::new();
        let watch = AccountWatch::start(&bus).await;
        let (_first, mut first) = account_session(&watch.table, 7);
        let (_second, mut second) = account_session(&watch.table, 7);
        let (_other, mut other) = account_session(&watch.table, 8);
        let (_unverified, mut unverified) = session(&watch.table, None);
        watch.publish(7, AccountChange::BANNED).await;
        account_kicked(&mut first).await;
        account_kicked(&mut second).await;
        watch.publish(8, AccountChange::DELETED).await;
        account_kicked(&mut other).await;
        assert!(first.try_recv().is_err() && second.try_recv().is_err());
        assert!(unverified.try_recv().is_err());
        watch.stop().await;
    }

    #[tokio::test]
    async fn a_ban_older_than_the_session_s_token_check_kicks_nothing() {
        let bus = InProcessBus::new();
        let watch = AccountWatch::start(&bus).await;
        let (checked, mut later) = account_session(&watch.table, 7);
        checked.account_updated_at.store(20, Ordering::Relaxed);
        let (_other, mut other) = account_session(&watch.table, 8);

        watch.publish_at(7, AccountChange::BANNED, 10).await;
        watch.publish_at(8, AccountChange::BANNED, 10).await;
        account_kicked(&mut other).await;
        assert!(later.try_recv().is_err());
        watch.publish_at(7, AccountChange::BANNED, 20).await;

        account_kicked(&mut later).await;
        watch.stop().await;
    }

    #[tokio::test]
    async fn an_unstamped_ban_kicks_a_session_whose_token_check_read_a_stamp() {
        let bus = InProcessBus::new();
        let watch = AccountWatch::start(&bus).await;
        let (checked, mut banned) = account_session(&watch.table, 7);
        checked.account_updated_at.store(20, Ordering::Relaxed);

        watch.publish_at(7, AccountChange::BANNED, 0).await;

        account_kicked(&mut banned).await;
        watch.stop().await;
    }

    #[tokio::test]
    async fn a_permissions_change_whose_row_is_banned_or_deleted_kicks() {
        let bus = InProcessBus::new();
        let watch = AccountWatch::start(&bus).await;
        let (_banned, mut banned) = account_session(&watch.table, 7);
        let (_deleted, mut deleted) = account_session(&watch.table, 8);
        let (checked, mut newer) = account_session(&watch.table, 9);
        checked.account_updated_at.store(20, Ordering::Relaxed);
        let row = |account_id, banned_until_ms, deleted_at_ms| AccountInfo {
            account_id,
            banned_until_ms,
            deleted_at_ms,
            updated_at_ms: 10,
            ..AccountInfo::default()
        };

        watch
            .publish_info(row(9, u64::MAX, 0), AccountChange::PERMISSIONS)
            .await;
        watch
            .publish_info(row(7, u64::MAX, 0), AccountChange::PERMISSIONS)
            .await;
        watch
            .publish_info(row(8, 0, 5), AccountChange::PERMISSIONS)
            .await;

        account_kicked(&mut banned).await;
        account_kicked(&mut deleted).await;
        assert!(newer.try_recv().is_err());
        watch.stop().await;
    }

    #[tokio::test]
    async fn a_permissions_change_closes_nothing() {
        let bus = InProcessBus::new();
        let watch = AccountWatch::start(&bus).await;
        let (_session, mut changed) = account_session(&watch.table, 7);
        let (_banned, mut banned) = account_session(&watch.table, 8);
        watch.publish(7, AccountChange::PERMISSIONS).await;
        watch.publish(8, AccountChange::BANNED).await;
        account_kicked(&mut banned).await;
        assert!(changed.try_recv().is_err());
        watch.stop().await;
    }

    #[test]
    fn a_full_inbox_closes_a_banned_session_only_while_it_has_no_game() {
        let table = Arc::new(SessionTable::default());
        let (driver, mut commands) = mpsc::channel(4);
        let (pointed, _pointed) = account_session(&table, 7);
        let (unpointed, _unpointed) = session(&table, None);
        unpointed.account.set(AccountId(7)).unwrap();
        for lease in [&pointed, &unpointed] {
            while lease.inbox.try_send(SessionInput::AccountKick).is_ok() {}
        }
        kick_account(&table, AccountId(7), 0, &driver);
        let closes: Vec<_> = std::iter::from_fn(|| commands.try_recv().ok()).collect();
        assert!(
            matches!(
                closes[..],
                [DriverCmd::Close {
                    reason: CloseReason::ServerKick,
                    ..
                }]
            ),
            "{closes:?}"
        );
    }

    #[tokio::test]
    async fn account_ban_closes_unrouted_sessions_of_that_account() {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let grant = Grant {
            game: GAME,
            epoch: 1,
        };
        let target = TransferTarget::default();
        let phases = [
            Phase::AwaitToken,
            Phase::Verifying {
                request: Box::default(),
                client_seq: ClientSeq(1),
            },
            Phase::AwaitLogin,
            Phase::LoggingIn,
            Phase::Opening {
                grant,
                transfer: None,
            },
            Phase::Transferring {
                target: target.clone(),
            },
            Phase::Opening {
                grant,
                transfer: Some(target),
            },
        ];
        for phase in phases {
            let mut routing = Routing::new(deps.clone());
            routing.phase = phase;
            assert_eq!(routing.on_account_kick(), Some(CloseReason::ServerKick));
        }
    }

    #[tokio::test]
    async fn a_routed_session_task_stays_open_through_an_account_kick() {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let _listener = game_listener(&bus, GAME).await;
        let tunnel = deps.tunnel(GAME).await.unwrap();
        let mut harness = Harness::new(&deps);
        harness.routing.phase = Phase::Routed { tunnel };
        let (inbox, mut commands, task) = harness.spawn();
        inbox.send(SessionInput::AccountKick).await.unwrap();
        let shutdown = SessionInput::Kick(CloseReason::ServerShutdown);
        inbox.send(shutdown).await.unwrap();
        let wait = Duration::from_secs(5);
        tokio::time::timeout(wait, task).await.unwrap().unwrap();
        let closes = std::iter::from_fn(|| commands.try_recv().ok());
        let reasons: Vec<_> = closes
            .filter_map(|command| match command {
                DriverCmd::Close { reason, .. } => Some(reason),
                _ => None,
            })
            .collect();
        assert_eq!(reasons, [CloseReason::ServerShutdown]);
    }

    #[tokio::test]
    async fn account_ban_leaves_routed_sessions_to_their_game() {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let _listener = game_listener(&bus, GAME).await;
        let tunnel = deps.tunnel(GAME).await.unwrap();
        let phases = [Phase::Routed { tunnel }, Phase::Rejected, Phase::Closed];
        for phase in phases {
            let mut routing = Routing::new(deps.clone());
            routing.phase = phase;
            assert_eq!(routing.on_account_kick(), None);
        }
    }
}
