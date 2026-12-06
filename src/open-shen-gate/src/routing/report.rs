//! Node presence with the gate's load, the drain hook and the encode drop totals.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use metrics::counter;
use open_shen_proto::{EncodeDrops, Version};
use open_shen_transport::{Load, LoadReport, Presence, PresenceEvent, ServerState};
use tokio::sync::{mpsc, watch};
use tokio_util::sync::CancellationToken;
use tracing::{debug, error, info, warn};

use crate::metrics::ENCODE_DROPS;
use crate::routing::RoutingDeps;

/// Mirrors the session count into the load report, `Draining` once `shutdown` fires.
pub(crate) async fn follow_load(
    mut sessions: watch::Receiver<usize>,
    max: u32,
    shutdown: CancellationToken,
    report: watch::Sender<LoadReport>,
    stop: CancellationToken,
) {
    let mut state = ServerState::Live;
    loop {
        let current = *sessions.borrow_and_update();
        let current = u32::try_from(current).unwrap_or(u32::MAX);
        report.send_replace(LoadReport {
            load: Load { current, max },
            state,
        });
        tokio::select! {
            () = stop.cancelled() => return,
            () = shutdown.cancelled(), if state == ServerState::Live => {
                state = ServerState::Draining;
            }
            changed = sessions.changed() => {
                if changed.is_err() {
                    return;
                }
            }
        }
    }
}

/// A newer gate took this id: log and shut down, as node will not take this one back.
pub(crate) async fn watch_presence(
    mut events: mpsc::Receiver<PresenceEvent>,
    shutdown: CancellationToken,
) {
    while let Some(event) = events.recv().await {
        match event {
            PresenceEvent::Registered { node } => info!("registered with node {}", node.get()),
            PresenceEvent::NodeRestarted { node } => info!("node {} took us back", node.get()),
            PresenceEvent::Superseded => {
                error!("another gate registered with this id, shutting down");
                shutdown.cancel();
            }
        }
    }
}

/// The drain hook: `GoAway` on every tunnel, the presence unregisters, then late aborts finish.
pub(crate) async fn drain(deps: Arc<RoutingDeps>, presence: Presence) {
    for tunnel in deps.open_tunnels() {
        if let Err(error) = tunnel.go_away() {
            debug!("go away not sent: {error}");
        }
    }

    presence.stop().await;
    deps.late_aborts.close();
    deps.late_aborts.wait().await;
}

/// Once a second until `stop`, the per-version totals the encoders left out.
pub(crate) async fn report_encode_drops(stop: CancellationToken) {
    let mut seen = HashMap::new();
    let mut ticker = tokio::time::interval(Duration::from_secs(1));
    loop {
        tokio::select! {
            () = stop.cancelled() => return,
            _ = ticker.tick() => read_encode_drops(&mut seen),
        }
    }
}

fn read_encode_drops(seen: &mut HashMap<Version, u64>) {
    for version in Version::ALL.iter().copied() {
        set_encode_drops(version, version.encode_drops(), seen);
    }
}

/// Sets the drop counters; `seen` keeps each version's entity id total for the rise warning.
fn set_encode_drops(version: Version, drops: EncodeDrops, seen: &mut HashMap<Version, u64>) {
    let name = version.name();
    counter!(ENCODE_DROPS, "version" => name, "kind" => "raw_entry").absolute(drops.raw_entries);
    counter!(ENCODE_DROPS, "version" => name, "kind" => "entity_id").absolute(drops.entity_ids);
    let before = seen.insert(version, drops.entity_ids).unwrap_or(0);
    if drops.entity_ids > before {
        // Server ids fit `ENTITY_MAX_INDEX`: an allocation bug, or a forwarded client id.
        let rise = drops.entity_ids - before;
        warn!("{rise} entity ids too wide for {version:?} left out of its packets");
    }
}

#[cfg(test)]
mod tests {
    use std::net::SocketAddr;

    use open_shen_kcp::Conv;
    use open_shen_transport::InProcessBus;
    use open_shen_transport::tunnel::TunnelEvent;
    use open_shen_types::CloseReason;

    use super::*;
    use crate::config::LimitsConfig;
    use crate::metrics::ENCODE_DROPS;
    use crate::metrics::testing::Counters;
    use crate::routing::testing::{GAME, deps, game_listener, next_event};
    use crate::session::DriverCmd;
    use crate::session::testing::shared;
    use crate::table::SessionTable;
    use crate::udp::NewSession;

    fn insert(table: &Arc<SessionTable>) -> crate::table::SessionLease {
        let peer = SocketAddr::from(([127, 0, 0, 1], 5000));
        table.insert(Conv::new(9).unwrap(), peer, mpsc::channel(1).0)
    }

    async fn changed(report: &mut watch::Receiver<LoadReport>) -> LoadReport {
        let wait = Duration::from_secs(5);
        tokio::time::timeout(wait, report.changed())
            .await
            .unwrap()
            .unwrap();
        *report.borrow_and_update()
    }

    fn follow(
        table: &Arc<SessionTable>,
        shutdown: &CancellationToken,
    ) -> (watch::Receiver<LoadReport>, CancellationToken) {
        let (sender, receiver) = watch::channel(LoadReport::default());
        let stop = CancellationToken::new();
        tokio::spawn(follow_load(
            table.load(),
            100,
            shutdown.clone(),
            sender,
            stop.clone(),
        ));
        (receiver, stop)
    }

    #[tokio::test]
    async fn the_load_report_carries_session_count_and_capacity() {
        let table = Arc::new(SessionTable::default());
        let _first = insert(&table);
        let shutdown = CancellationToken::new();
        let (mut report, _stop) = follow(&table, &shutdown);
        let loaded = changed(&mut report).await;
        assert_eq!(
            loaded.load,
            Load {
                current: 1,
                max: 100
            }
        );
        assert_eq!(loaded.state, ServerState::Live);
    }

    #[tokio::test]
    async fn the_load_report_follows_sessions_opening_and_closing() {
        let table = Arc::new(SessionTable::default());
        let shutdown = CancellationToken::new();
        let (mut report, _stop) = follow(&table, &shutdown);
        assert_eq!(changed(&mut report).await.load.current, 0);
        let first = insert(&table);
        assert_eq!(changed(&mut report).await.load.current, 1);
        let _second = insert(&table);
        assert_eq!(changed(&mut report).await.load.current, 2);
        drop(first);
        assert_eq!(changed(&mut report).await.load.current, 1);
    }

    #[tokio::test(start_paused = true)]
    async fn drain_marks_draining_and_closes_every_session_with_server_shutdown() {
        let (shared, mut commands) = shared(LimitsConfig::default());
        let table = Arc::new(SessionTable::default());
        let (sender, accepted) = mpsc::unbounded_channel();
        for conv in [5, 6] {
            let (inbox, receiver) = mpsc::channel(8);
            let peer = SocketAddr::from(([127, 0, 0, 1], 5000));
            let handle = table.insert(Conv::new(conv).unwrap(), peer, inbox);
            let session = NewSession {
                handle,
                inbox: receiver,
            };
            sender.send(session).unwrap();
        }
        let shutdown = CancellationToken::new();
        let (mut report, _stop) = follow(&table, &shutdown);
        let stop_udp = CancellationToken::new();
        let udp = tokio::spawn(stop_udp.clone().cancelled_owned());
        let bus = InProcessBus::new();
        let serving = tokio::spawn(crate::serve(
            shared,
            deps(&bus).0,
            accepted,
            udp,
            stop_udp,
            shutdown.clone(),
            std::future::ready(()),
        ));
        tokio::task::yield_now().await;
        shutdown.cancel();
        serving.await.unwrap().unwrap();
        while report.borrow_and_update().state != ServerState::Draining {
            changed(&mut report).await;
        }
        let mut closed = Vec::new();
        while let Ok(command) = commands.try_recv() {
            if let DriverCmd::Close { conv, reason } = command {
                closed.push((conv.get(), reason));
            }
        }
        closed.sort_by_key(|(conv, _)| *conv);
        let shutdown = CloseReason::ServerShutdown;
        assert_eq!(closed, [(5, shutdown), (6, shutdown)]);
        assert!(table.is_empty());
    }

    #[tokio::test]
    async fn superseded_shuts_the_gate_down() {
        let (events, receiver) = mpsc::channel(1);
        let shutdown = CancellationToken::new();
        let watcher = tokio::spawn(watch_presence(receiver, shutdown.clone()));
        events.send(PresenceEvent::Superseded).await.unwrap();
        tokio::time::timeout(Duration::from_secs(5), shutdown.cancelled())
            .await
            .unwrap();
        drop(events);
        watcher.await.unwrap();
    }

    #[tokio::test]
    async fn drain_sends_go_away_on_every_tunnel() {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let mut listener = game_listener(&bus, GAME).await;
        let _tunnel = deps.tunnel(GAME).await.unwrap();
        let mut game = listener.accept().await.unwrap();
        let (_load_sender, load) = watch::channel(LoadReport::default());
        let (presence, _presence_events) = Presence::start(
            deps.broker.clone(),
            open_shen_transport::Region::new("dev").unwrap(),
            Vec::new(),
            Vec::new(),
            load,
            Duration::from_secs(5),
        );
        drain(deps, presence).await;
        assert!(matches!(next_event(&mut game).await, TunnelEvent::GoAway));
    }

    #[test]
    fn encode_drops_are_set_per_version_and_kind() {
        let counters = Counters::default();
        let mut seen = HashMap::new();
        let drops = EncodeDrops {
            raw_entries: 3,
            entity_ids: 5,
        };
        metrics::with_local_recorder(&counters, || {
            set_encode_drops(Version::V72, drops, &mut seen);
        });
        let count = |kind| {
            counters.get(
                ENCODE_DROPS,
                &[("version", Version::V72.name()), ("kind", kind)],
            )
        };
        assert_eq!(count("raw_entry"), drops.raw_entries);
        assert_eq!(count("entity_id"), drops.entity_ids);
        assert_eq!(seen.get(&Version::V72), Some(&drops.entity_ids));
    }
}
