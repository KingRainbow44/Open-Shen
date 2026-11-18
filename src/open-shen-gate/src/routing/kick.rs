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
        let Some(game) = downed_game(&change.message) else {
            continue;
        };
        warn!(
            "node declared game {} down, closing its sessions",
            game.get()
        );
        close_game_sessions(&table, &driver, game);
        if let Some(tunnel) = deps.tunnels().remove(&game) {
            tunnel.close();
        }
    }
}

fn downed_game(change: &ServerChangedNotify) -> Option<ServerId> {
    let server = change.server.as_ref()?;
    let is_game = server.kind == ServiceKind::Game as u32;
    (is_game && change.change == ServerChange::DOWN)
        .then(|| ServerId::new(server.server_id))
        .flatten()
}

#[cfg(test)]
mod tests {
    use std::net::SocketAddr;

    use open_shen_kcp::Conv;
    use open_shen_proto::Version;
    use open_shen_transport::catalogue::node;
    use open_shen_transport::proto::ServerInfo;
    use open_shen_transport::{Delivery, InProcessBus};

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

    #[tokio::test]
    async fn a_down_notice_from_node_closes_the_games_sessions_and_tunnel() {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let _listener = game_listener(&bus, GAME).await;
        let tunnel = deps.tunnel(GAME).await.unwrap();
        let table = Arc::new(SessionTable::default());
        let (driver, _commands) = mpsc::channel(4);
        let (_on_game, mut on_game) = session(&table, Some(GAME));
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
        let node = broker(&bus, ServiceKind::Node, ServerId::new(9).unwrap());
        let down = |kind: ServiceKind, change| ServerChangedNotify {
            server: Some(ServerInfo {
                kind: kind as u32,
                server_id: GAME.get(),
                ..ServerInfo::default()
            }),
            change,
            ..ServerChangedNotify::default()
        };
        let context = Default::default();
        node.publish(&route, &down(ServiceKind::Game, ServerChange::UP), &context)
            .await
            .unwrap();
        node.publish(
            &route,
            &down(ServiceKind::Gate, ServerChange::DOWN),
            &context,
        )
        .await
        .unwrap();
        node.publish(
            &route,
            &down(ServiceKind::Game, ServerChange::DOWN),
            &context,
        )
        .await
        .unwrap();
        let wait = Duration::from_secs(5);
        let kick = tokio::time::timeout(wait, on_game.recv()).await.unwrap();
        assert!(matches!(
            kick,
            Some(SessionInput::Kick(CloseReason::ServerShutdown))
        ));
        assert!(on_game.try_recv().is_err());
        assert!(tunnel.is_closed());
        stop.cancel();
        watcher.await.unwrap();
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
