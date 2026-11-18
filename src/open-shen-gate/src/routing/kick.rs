//! Kicks: a game's own, and node declaring a game down.

use std::sync::Arc;
use std::time::{Duration, Instant};

use open_shen_proto::game::ServerDisconnectClientNotify;
use open_shen_proto::{MessageKind, Packet};
use open_shen_transport::proto::{ServerChange, ServerChangedNotify};
use open_shen_transport::{ServerId, ServiceKind, Subscription};
use open_shen_types::{ClientSeq, CloseReason};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;
use tracing::{debug, warn};

use crate::routing::RoutingDeps;
use crate::session::cipher::OutboundKey;
use crate::session::outbound::Outbound;
use crate::session::{DriverCmd, Flush, SessionInput};
use crate::table::SessionTable;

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
        if handle.game() != Some(game) {
            continue;
        }
        let kick = SessionInput::Kick(CloseReason::ServerShutdown);
        if handle.inbox.try_send(kick).is_err() {
            let close = DriverCmd::Close {
                conv: handle.conv,
                reason: CloseReason::ServerShutdown,
            };
            if driver.try_send(close).is_err() {
                debug!(
                    "session {} not closed, its inbox and the udp task are full",
                    handle.id.get()
                );
            }
        }
    }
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
    use open_shen_transport::catalogue::node;
    use open_shen_transport::proto::ServerInfo;
    use open_shen_transport::tunnel::{TunnelListener, TunnelTx};
    use open_shen_transport::{Broker, Delivery, InProcessBus};
    use tokio::task::JoinHandle;

    use super::*;
    use crate::routing::testing::{GAME, Harness, OTHER_GAME, Sent, broker, deps, game_listener};
    use crate::routing::{Phase, TunnelInput};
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
            Sent::Packet(Packet::ServerDisconnectClientNotify(notify), ClientSeq(0)),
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
}
