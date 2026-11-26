//! The gate to game tunnel over each endpoint kind, through the public API only.

use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use open_shen_proto::MessageKind;
use open_shen_transport::proto::TunnelSessionOpen;
use open_shen_transport::tunnel::{
    ClientSeq, CloseReason, DEFAULT_MAX_HANDSHAKES, OutFrame, OutboundBatch, SessionId,
    TunnelConnector, TunnelDialConfig, TunnelError, TunnelEvent, TunnelIdentity,
    TunnelListenConfig, TunnelListener,
};
use open_shen_transport::{
    Broker, BrokerConfig, Identity, InProcessBus, Region, Scope, ServerId, ServiceKind,
};
use rustls::pki_types::PrivatePkcs8KeyDer;
use tokio::io::AsyncReadExt;
use tokio::net::TcpListener;
use tokio::time::timeout;
use tokio_rustls::TlsAcceptor;
use tokio_util::sync::CancellationToken;

const GAME: ServerId = ServerId::new(1).unwrap();
/// A lost event fails the test after this long instead of hanging the suite.
const WAIT: Duration = Duration::from_secs(5);

fn broker(bus: &InProcessBus, kind: ServiceKind, id: u32) -> Broker {
    let scope = Scope::Region(Region::new("dev").unwrap());
    let identity = Identity::new(scope, kind, ServerId::new(id).unwrap()).unwrap();
    let config: BrokerConfig = toml::from_str("kind = \"in_process\"").unwrap();
    Broker::in_process(bus, identity, &config)
}

fn session() -> SessionId {
    SessionId::new(7).unwrap()
}

/// Opaque to the tunnel, and longer than a TLS record and the writer's chunk.
fn body() -> Bytes {
    (0..100_000u32).map(|i| (i % 251) as u8).collect()
}

fn out(client_seq: ClientSeq) -> OutFrame {
    OutFrame {
        kind: MessageKind::ALL[0],
        client_seq,
        body: body(),
        sent_ms: None,
        rtt_ms: None,
    }
}

async fn try_start_listener(
    bus: &InProcessBus,
    listen: &str,
    advertise: Option<String>,
) -> Result<TunnelListener, TunnelError> {
    let game = broker(bus, ServiceKind::Game, GAME.get());
    let config = TunnelListenConfig {
        listen: listen.to_owned(),
        advertise,
        max_handshakes: DEFAULT_MAX_HANDSHAKES,
    };
    let identity = TunnelIdentity::generate().unwrap();
    TunnelListener::start(&game, &config, identity, CancellationToken::new()).await
}

async fn start_listener(
    bus: &InProcessBus,
    listen: &str,
    advertise: Option<String>,
) -> TunnelListener {
    try_start_listener(bus, listen, advertise).await.unwrap()
}

async fn next<T>(receiver: impl Future<Output = Option<T>>) -> T {
    timeout(WAIT, receiver).await.unwrap().unwrap()
}

async fn messages_flow_both_ways(listen: &str) {
    let bus = InProcessBus::new();
    let listener = start_listener(&bus, listen, None).await;
    messages_flow_through(&bus, listener).await;
}

async fn messages_flow_through(bus: &InProcessBus, mut listener: TunnelListener) {
    let gate = broker(bus, ServiceKind::Gate, 2);
    let (connector, mut gate_events) = TunnelConnector::new(gate, TunnelDialConfig::default());
    let tx = connector.get(GAME).await.unwrap();

    let request = out(ClientSeq(5));
    let mut batch = OutboundBatch::default();
    let open = TunnelSessionOpen {
        uid: 10001,
        ..TunnelSessionOpen::default()
    };
    batch.session_open(session(), &open, None);
    batch.frames(session(), std::slice::from_ref(&request));
    tx.send(batch).unwrap();

    let mut game = next(listener.accept()).await;
    assert_eq!(game.peer.kind, ServiceKind::Gate);
    match next(game.rx.recv()).await {
        TunnelEvent::Opened {
            session: opened,
            open,
            ..
        } => {
            assert_eq!(opened, session());
            assert_eq!(open.uid, 10001);
        }
        _ => panic!("expected Opened"),
    }
    match next(game.rx.recv()).await {
        TunnelEvent::Frame {
            session: from,
            client_seq,
            body: got,
            ..
        } => {
            assert_eq!((from, client_seq), (session(), ClientSeq(5)));
            assert_eq!(got, body());
        }
        _ => panic!("expected a Frame"),
    }

    let mut reply = OutboundBatch::default();
    reply.frames(session(), &[out(ClientSeq(5))]);
    reply.fanout(&[session()], &out(ClientSeq::NONE));
    reply.session_close(session(), CloseReason::ServerKick);
    game.tx.send(reply).unwrap();

    let (from, event) = next(gate_events.recv()).await;
    assert_eq!(from, GAME);
    assert!(matches!(
        event,
        TunnelEvent::Frame { session: to, client_seq: ClientSeq(5), body: ref got, .. }
            if to == session() && *got == body()
    ));
    match next(gate_events.recv()).await.1 {
        TunnelEvent::Fanout {
            sessions,
            flags,
            body: got,
            ..
        } => {
            assert_eq!(sessions, Arc::from([session()]));
            assert_eq!(got, body());
            assert!(flags.is_batch_end());
        }
        _ => panic!("expected a Fanout"),
    }
    assert!(matches!(
        next(gate_events.recv()).await.1,
        TunnelEvent::Closed {
            reason: CloseReason::ServerKick,
            ..
        }
    ));
}

#[tokio::test]
async fn session_messages_flow_both_ways_over_a_memory_endpoint() {
    messages_flow_both_ways("mem").await;
}

#[tokio::test]
async fn session_messages_flow_both_ways_over_a_tcp_loopback_endpoint() {
    messages_flow_both_ways("tcp:127.0.0.1:0").await;
}

#[tokio::test]
async fn session_messages_flow_both_ways_over_a_tcp_endpoint_advertised_by_host_name() {
    let bus = InProcessBus::new();
    // The advertised name needs a real port, and a parallel test can take a freed one first.
    let listener = loop {
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let advertise = Some(format!("tcp:localhost:{port}"));
        match try_start_listener(&bus, &format!("tcp:127.0.0.1:{port}"), advertise).await {
            Err(TunnelError::Io(error)) if error.kind() == std::io::ErrorKind::AddrInUse => {}
            listener => break listener.unwrap(),
        }
    };
    messages_flow_through(&bus, listener).await;
}

#[cfg(unix)]
#[tokio::test]
async fn session_messages_flow_both_ways_over_a_unix_socket_endpoint() {
    let name = format!(
        "open-shen-tunnel-{}-{}.sock",
        std::process::id(),
        rand::random::<u32>()
    );
    let path = std::env::temp_dir().join(name);
    messages_flow_both_ways(&format!("unix:{}", path.display())).await;
    let _ = std::fs::remove_file(path);
}

#[tokio::test]
async fn a_gate_pinned_to_another_certificate_never_sends_its_token() {
    let certified =
        rcgen::generate_simple_self_signed(vec!["open-shen-tunnel".to_owned()]).unwrap();
    let key = PrivatePkcs8KeyDer::from(certified.signing_key.serialize_der());
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ServerConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![certified.cert.der().clone()], key.into())
        .unwrap();
    let foreign = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let foreign_address = foreign.local_addr().unwrap();
    let acceptor = TlsAcceptor::from(Arc::new(config));
    let foreign_side = tokio::spawn(async move {
        let (stream, _) = foreign.accept().await.unwrap();
        match acceptor.accept(stream).await {
            Ok(mut stream) => {
                let mut received = Vec::new();
                let _ = stream.read_to_end(&mut received).await;
                received
            }
            Err(_) => Vec::new(),
        }
    });

    let bus = InProcessBus::new();
    let advertise = Some(format!("tcp:{foreign_address}"));
    let _listener = start_listener(&bus, "tcp:127.0.0.1:0", advertise).await;
    let gate = broker(&bus, ServiceKind::Gate, 2);
    let (connector, _events) = TunnelConnector::new(gate, TunnelDialConfig::default());
    let error = connector.get(GAME).await.err().unwrap();
    assert!(matches!(error, TunnelError::Tls(_)), "{error}");
    let received = timeout(WAIT, foreign_side).await.unwrap().unwrap();
    assert!(received.is_empty());
}
