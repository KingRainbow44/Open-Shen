use std::io;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use bytes::Bytes;
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt, BufWriter, ReadHalf, WriteHalf};
use tokio::net::TcpListener;
#[cfg(unix)]
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::mpsc;
use tokio::task::{JoinHandle, JoinSet};
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;
use tracing::{debug, info, warn};

use crate::config::{HubAddress, HubConfig};
use crate::hub::auth::{HELLO_LABEL, HubSecret, hub_proof, verify};
use crate::hub::frame::{
    Frame, FrameReader, HANDSHAKE_FRAME, HubErrCode, PROTOCOL_VERSION, max_frame, write_frame,
};
use crate::hub::{FrameError, HubError};
use crate::metrics::{self, BackendKind};
use crate::router::{
    ConnId, Delivery, INBOX_PREFIX, Router, RouterError, is_inbox, is_inbox_target,
};
use crate::subject::{QueueGroup, ReplyTo, Subject};

const HELLO_TIMEOUT: Duration = Duration::from_secs(5);
/// EMFILE fails every accept at once; without a pause the loop spins a core.
const ACCEPT_BACKOFF: Duration = Duration::from_millis(100);
/// Keeps an ERR frame inside the handshake limit whatever the client sent.
const MAX_ERR_TEXT: usize = 256;
/// A client pings every 10 s, so 30 s of nothing is a dead peer.
const IDLE_TIMEOUT: Duration = Duration::from_secs(30);
const STALL_TIMEOUT: Duration = Duration::from_secs(10);
const DELIVERY_CAPACITY: usize = 65536;
const CONTROL_CAPACITY: usize = 64;
const WRITE_BUFFER: usize = 64 * 1024;
#[cfg(unix)]
const SOCKET_MODE: u32 = 0o660;

/// Stops the hub when `stop` is called or its `shutdown` token is cancelled.
pub struct HubHandle {
    shutdown: CancellationToken,
    accept: JoinHandle<()>,
}

impl HubHandle {
    /// Closes every connection and, on Unix, removes the socket file before returning.
    pub async fn stop(self) {
        self.shutdown.cancel();
        if let Err(error) = self.accept.await {
            warn!("hub accept task ended abnormally: {error}");
        }
    }
}

/// The state every connection of one hub shares.
pub(crate) struct Hub {
    router: Mutex<Router>,
    secret: Option<HubSecret>,
    incarnation: u64,
    max_payload: usize,
}

impl Hub {
    pub(crate) fn new(max_payload: usize, secret: Option<HubSecret>) -> Arc<Self> {
        Arc::new(Self {
            router: Mutex::new(Router::new(max_payload)),
            secret,
            incarnation: rand::random::<u64>().max(1),
            max_payload,
        })
    }

    pub(crate) fn router(&self) -> MutexGuard<'_, Router> {
        self.router.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

enum Listener {
    #[cfg(unix)]
    Unix(UnixListener, std::path::PathBuf),
    Tcp(TcpListener),
}

/// `dyn` cannot name two non-auto traits, so this names the pair for the boxed socket.
trait Stream: AsyncRead + AsyncWrite + Unpin + Send + 'static {}

impl<S: AsyncRead + AsyncWrite + Unpin + Send + 'static> Stream for S {}

impl Listener {
    async fn accept(&self) -> io::Result<(Box<dyn Stream>, String)> {
        match self {
            #[cfg(unix)]
            Self::Unix(listener, path) => {
                let (stream, _) = listener.accept().await?;
                Ok((Box::new(stream), path.display().to_string()))
            }
            Self::Tcp(listener) => {
                let (stream, peer) = listener.accept().await?;
                Ok((Box::new(stream), peer.to_string()))
            }
        }
    }
}

pub async fn serve_hub(
    config: &HubConfig,
    shutdown: CancellationToken,
) -> Result<HubHandle, HubError> {
    let secret = config
        .secret_file
        .as_deref()
        .map(HubSecret::load)
        .transpose()?;
    let listener = bind(&config.address, secret.is_some()).await?;
    info!("hub listening on {}", config.address);
    let hub = Hub::new(config.max_payload_bytes, secret);
    let accept = tokio::spawn(accept_loop(listener, hub, shutdown.clone()));
    Ok(HubHandle { shutdown, accept })
}

async fn bind(address: &HubAddress, has_secret: bool) -> Result<Listener, HubError> {
    let bind_error = |source| HubError::Bind {
        address: address.to_string(),
        source,
    };
    match address {
        #[cfg(unix)]
        HubAddress::Unix(path) => {
            use std::os::unix::fs::{FileTypeExt, PermissionsExt};

            if path.exists() {
                match UnixStream::connect(path).await {
                    Ok(_) => return Err(HubError::AddressInUse(address.to_string())),
                    Err(error) if error.kind() != io::ErrorKind::ConnectionRefused => {
                        return Err(bind_error(error));
                    }
                    Err(_) => {}
                }
                let metadata = std::fs::symlink_metadata(path).map_err(bind_error)?;
                if !metadata.file_type().is_socket() {
                    return Err(bind_error(io::ErrorKind::AlreadyExists.into()));
                }
                debug!("removing the stale hub socket {}", path.display());
                std::fs::remove_file(path).map_err(bind_error)?;
            }
            let listener = UnixListener::bind(path).map_err(bind_error)?;
            let mode = std::fs::Permissions::from_mode(SOCKET_MODE);
            std::fs::set_permissions(path, mode).map_err(bind_error)?;
            Ok(Listener::Unix(listener, path.clone()))
        }
        HubAddress::Tcp(socket) => {
            if !has_secret {
                return Err(HubError::SecretRequired(*socket));
            }
            if !socket.ip().is_loopback() {
                warn!(
                    "hub on {address} authenticates peers but does not encrypt; use NATS with TLS across an untrusted network"
                );
            }
            match TcpListener::bind(socket).await {
                Ok(listener) => Ok(Listener::Tcp(listener)),
                Err(error) if error.kind() == io::ErrorKind::AddrInUse => {
                    Err(HubError::AddressInUse(address.to_string()))
                }
                Err(error) => Err(bind_error(error)),
            }
        }
    }
}

async fn accept_loop(listener: Listener, hub: Arc<Hub>, shutdown: CancellationToken) {
    let mut connections = JoinSet::new();
    loop {
        tokio::select! {
            () = shutdown.cancelled() => break,
            Some(joined) = connections.join_next(), if !connections.is_empty() => {
                if let Err(error) = joined {
                    warn!("hub connection task failed: {error}");
                }
            }
            accepted = listener.accept() => match accepted {
                Ok((stream, peer)) => {
                    let connection = serve_connection(stream, peer, hub.clone(), shutdown.clone());
                    connections.spawn(connection);
                }
                Err(error) => {
                    warn_accept(&error);
                    tokio::time::sleep(ACCEPT_BACKOFF).await;
                }
            },
        }
    }
    connections.shutdown().await;
    #[cfg(unix)]
    if let Listener::Unix(_, path) = &listener
        && let Err(error) = std::fs::remove_file(path)
    {
        warn!(
            "could not remove the hub socket {}: {error}",
            path.display()
        );
    }
}

/// Detaches the connection from the router when the connection task ends or is aborted.
struct ConnLease {
    hub: Arc<Hub>,
    conn: ConnId,
}

impl Drop for ConnLease {
    fn drop(&mut self) {
        self.hub.router().detach(self.conn);
        metrics::hub_connections(-1.0);
    }
}

pub(crate) async fn serve_connection<S>(
    stream: S,
    peer: String,
    hub: Arc<Hub>,
    shutdown: CancellationToken,
) where
    S: AsyncRead + AsyncWrite + Unpin + Send,
{
    let (reader, writer) = tokio::io::split(stream);
    let mut reader = FrameReader::new(reader, HANDSHAKE_FRAME);
    let mut writer = BufWriter::with_capacity(WRITE_BUFFER, writer);
    let Some((lease, deliveries, name)) = handshake(&mut reader, &mut writer, &peer, &hub).await
    else {
        return;
    };
    reader.set_max_frame(max_frame(hub.max_payload));
    debug!("hub client {name} connected from {peer}");
    let closing = shutdown.child_token();
    let (control, control_rx) = mpsc::channel(CONTROL_CAPACITY);
    tokio::join!(
        read_loop(reader, lease, control, closing.clone()),
        write_loop(writer, deliveries, control_rx, closing),
    );
    debug!("hub client {name} from {peer} disconnected");
}

type Reader<S> = FrameReader<ReadHalf<S>>;
type Writer<S> = BufWriter<WriteHalf<S>>;

/// Challenge, hello, proof check and attach; `None` once the connection has been refused.
async fn handshake<S: AsyncRead + AsyncWrite + Unpin>(
    reader: &mut Reader<S>,
    writer: &mut Writer<S>,
    peer: &str,
    hub: &Arc<Hub>,
) -> Option<(ConnLease, mpsc::Receiver<Delivery>, String)> {
    let hub_nonce: [u8; 32] = rand::random();
    send(writer, &Frame::Challenge { nonce: hub_nonce })
        .await
        .ok()?;
    let hello = match timeout(HELLO_TIMEOUT, reader.next()).await {
        Err(_) => {
            debug!("{peer} sent no HELLO within {HELLO_TIMEOUT:?}");
            return None;
        }
        Ok(Ok(Some(frame))) => frame,
        Ok(Ok(None)) => return None,
        Ok(Err(error)) => {
            refuse(writer, read_error_code(&error), &error.to_string()).await;
            return None;
        }
    };
    let Frame::Hello {
        version,
        name,
        inbox,
        client_nonce,
        proof,
    } = hello
    else {
        refuse(
            writer,
            HubErrCode::HelloRequired,
            "the first frame must be HELLO",
        )
        .await;
        return None;
    };
    if !is_inbox(&inbox) {
        refuse(writer, HubErrCode::BadFrame, "inbox is not _INBOX.<16 hex>").await;
        return None;
    }
    if version != PROTOCOL_VERSION {
        refuse(
            writer,
            HubErrCode::Version,
            &format!("hub speaks version {PROTOCOL_VERSION}"),
        )
        .await;
        return None;
    }
    let hub_side_proof = match &hub.secret {
        None => Bytes::new(),
        Some(secret) if verify(secret, &[HELLO_LABEL, &hub_nonce, &client_nonce], &proof) => {
            Bytes::copy_from_slice(&hub_proof(secret, &client_nonce, &hub_nonce))
        }
        Some(_) => {
            metrics::hub_auth_failed();
            warn_unauthorized(peer, &name);
            refuse(writer, HubErrCode::Unauthorized, "bad proof").await;
            return None;
        }
    };
    let (sink, deliveries) = mpsc::channel(DELIVERY_CAPACITY);
    let Ok(conn) = hub.router().attach(sink, inbox.into()) else {
        refuse(writer, HubErrCode::DuplicateInbox, "inbox already attached").await;
        return None;
    };
    metrics::hub_connections(1.0);
    let lease = ConnLease {
        hub: hub.clone(),
        conn,
    };
    let hello_ok = Frame::HelloOk {
        version: PROTOCOL_VERSION,
        hub_incarnation: hub.incarnation,
        max_payload: u32::try_from(hub.max_payload).unwrap_or(u32::MAX),
        proof: hub_side_proof,
    };
    send(writer, &hello_ok).await.ok()?;
    Some((lease, deliveries, name))
}

async fn read_loop<R: AsyncRead + Unpin>(
    mut reader: FrameReader<R>,
    lease: ConnLease,
    control: mpsc::Sender<Frame>,
    closing: CancellationToken,
) {
    loop {
        let read = tokio::select! {
            () = closing.cancelled() => return,
            read = timeout(IDLE_TIMEOUT, reader.next()) => read,
        };
        let frame = match read {
            Err(_) => {
                debug!("closing a hub connection idle for {IDLE_TIMEOUT:?}");
                return;
            }
            Ok(Ok(Some(frame))) => frame,
            Ok(Ok(None)) => return,
            Ok(Err(error @ HubError::Frame(_))) => {
                let code = read_error_code(&error);
                let _ = control.send(err(code, error.to_string())).await;
                return;
            }
            Ok(Err(error)) => {
                debug!("hub connection read failed: {error}");
                return;
            }
        };
        if let Err((code, text)) = apply(&lease, &control, frame).await {
            let _ = control.send(err(code, text)).await;
            return;
        }
    }
}

/// One client frame against the router; `Err` is answered with `ERR` and the connection closes.
async fn apply(
    lease: &ConnLease,
    control: &mpsc::Sender<Frame>,
    frame: Frame,
) -> Result<(), (HubErrCode, String)> {
    match frame {
        Frame::Sub { sid: 0, .. } => Err((HubErrCode::BadFrame, "sid 0 is the inbox".into())),
        Frame::Sub {
            sid,
            subject,
            group,
        } => {
            let subject = Subject::parse(&subject).map_err(invalid_subject)?;
            let group = group
                .as_deref()
                .map(QueueGroup::new)
                .transpose()
                .map_err(invalid_subject)?;
            let subscribed = lease
                .hub
                .router()
                .subscribe(lease.conn, sid, subject, group);
            subscribed.map_err(|error| router_error(&error))
        }
        Frame::Unsub { sid } => {
            lease.hub.router().unsubscribe(lease.conn, sid);
            Ok(())
        }
        Frame::Pub {
            target,
            reply,
            payload,
        } => {
            if target.starts_with(INBOX_PREFIX) && !is_inbox_target(&target) {
                return Err((HubErrCode::InvalidSubject, format!("bad inbox {target:?}")));
            }
            if let Some(reply) = reply.as_deref()
                && !is_inbox_target(reply)
            {
                return Err((
                    HubErrCode::InvalidSubject,
                    format!("reply {reply:?} is no inbox"),
                ));
            }
            let reply = reply.map(ReplyTo::new);
            let published = lease.hub.router().publish(&target, reply, payload);
            let outcome = published.map_err(|error| router_error(&error))?;
            metrics::dropped(BackendKind::Hub, u64::from(outcome.dropped));
            Ok(())
        }
        Frame::Ping { nonce } => {
            let _ = control.send(Frame::Pong { nonce }).await;
            Ok(())
        }
        Frame::Pong { .. } => Ok(()),
        Frame::Hello { .. } => Err((HubErrCode::BadFrame, "second HELLO".into())),
        _ => Err((HubErrCode::BadFrame, "only the hub sends this frame".into())),
    }
}

async fn write_loop<W: AsyncWrite + Unpin>(
    mut writer: BufWriter<W>,
    mut deliveries: mpsc::Receiver<Delivery>,
    mut control: mpsc::Receiver<Frame>,
    closing: CancellationToken,
) {
    loop {
        let frame = tokio::select! {
            biased;
            frame = control.recv() => match frame {
                Some(frame) => frame,
                None => break,
            },
            delivery = deliveries.recv() => match delivery {
                Some(delivery) => delivery_frame(delivery),
                None => break,
            },
            () = closing.cancelled() => break,
        };
        let idle = control.is_empty() && deliveries.is_empty();
        let written = timeout(STALL_TIMEOUT, write_frame(&mut writer, &frame)).await;
        let flushed = match written {
            Ok(Ok(())) if idle => timeout(STALL_TIMEOUT, writer.flush()).await,
            other => other,
        };
        match flushed {
            Ok(Ok(())) => {}
            Ok(Err(error)) => {
                debug!("hub connection write failed: {error}");
                break;
            }
            Err(_) => {
                warn!("closing a hub connection that accepted no write for {STALL_TIMEOUT:?}");
                break;
            }
        }
    }
    let _ = timeout(STALL_TIMEOUT, writer.shutdown()).await;
    closing.cancel();
}

fn delivery_frame(delivery: Delivery) -> Frame {
    match delivery {
        Delivery::Message {
            sid,
            subject,
            reply,
            payload,
        } => Frame::Msg {
            sid,
            target: subject.to_string(),
            reply: reply.map(|reply| reply.as_str().to_owned()),
            payload,
        },
        Delivery::Reply { to, payload } => Frame::Msg {
            sid: 0,
            target: to.as_str().to_owned(),
            reply: None,
            payload,
        },
        Delivery::NoResponders { to } => Frame::NoResponders {
            reply: to.as_str().to_owned(),
        },
    }
}

async fn send<W: AsyncWrite + Unpin>(writer: &mut W, frame: &Frame) -> io::Result<()> {
    let sent = async {
        write_frame(writer, frame).await?;
        writer.flush().await
    };
    timeout(STALL_TIMEOUT, sent)
        .await
        .unwrap_or_else(|_| Err(io::ErrorKind::TimedOut.into()))
}

async fn refuse<W: AsyncWrite + Unpin>(writer: &mut W, code: HubErrCode, text: &str) {
    let _ = send(writer, &err(code, text.to_owned())).await;
    let _ = timeout(STALL_TIMEOUT, writer.shutdown()).await;
}

/// Cut to `MAX_ERR_TEXT`, since the text can echo a client's subject or group.
fn err(code: HubErrCode, mut text: String) -> Frame {
    text.truncate(text.floor_char_boundary(MAX_ERR_TEXT));
    Frame::Err { code, text }
}

fn read_error_code(error: &HubError) -> HubErrCode {
    match error {
        HubError::Frame(FrameError::Oversized { .. }) => HubErrCode::PayloadTooLarge,
        _ => HubErrCode::BadFrame,
    }
}

fn invalid_subject(error: crate::subject::SubjectError) -> (HubErrCode, String) {
    (HubErrCode::InvalidSubject, error.to_string())
}

fn router_error(error: &RouterError) -> (HubErrCode, String) {
    let code = match error {
        RouterError::PayloadTooLarge { .. } => HubErrCode::PayloadTooLarge,
        RouterError::InvalidSubject(_) => HubErrCode::InvalidSubject,
        RouterError::DuplicateSid(_) => HubErrCode::DuplicateSid,
        RouterError::DuplicateInbox => HubErrCode::DuplicateInbox,
        RouterError::UnknownConn => HubErrCode::BadFrame,
    };
    (code, error.to_string())
}

fn warn_unauthorized(peer: &str, name: &str) {
    static FAILURES: AtomicU32 = AtomicU32::new(0);
    let count = FAILURES.fetch_add(1, Ordering::Relaxed) + 1;
    if count == 1 || count.is_power_of_two() {
        warn!("refused hub client {name} from {peer}: bad proof ({count} so far)");
    }
}

fn warn_accept(error: &io::Error) {
    static FAILURES: AtomicU32 = AtomicU32::new(0);
    let count = FAILURES.fetch_add(1, Ordering::Relaxed) + 1;
    if count == 1 || count.is_power_of_two() {
        warn!("hub accept failed ({count} so far): {error}");
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use tokio::io::DuplexStream;
    use tokio::time::Instant;

    use super::*;
    use crate::hub::auth::client_proof;

    const SECRET: &[u8] = b"0123456789abcdef0123456789abcdef";
    const LIMIT: usize = 1024;

    fn secret(bytes: &[u8]) -> HubSecret {
        let path = temp_path("secret");
        std::fs::write(&path, bytes).unwrap();
        let secret = HubSecret::load(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        secret
    }

    fn temp_path(name: &str) -> PathBuf {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let unique = NEXT.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "open-shen-hub-{}-{name}-{unique}",
            std::process::id()
        ))
    }

    struct Peer {
        reader: FrameReader<ReadHalf<DuplexStream>>,
        writer: WriteHalf<DuplexStream>,
    }

    impl Peer {
        async fn read(&mut self) -> Option<Frame> {
            self.reader.next().await.unwrap()
        }

        async fn send(&mut self, frame: &Frame) {
            write_frame(&mut self.writer, frame).await.unwrap();
        }

        /// Reads the challenge and answers it; the HELLO is returned so a test can replay it.
        async fn hello(&mut self, secret: Option<&HubSecret>, inbox: &str) -> Frame {
            let Some(Frame::Challenge { nonce }) = self.read().await else {
                panic!("expected a challenge");
            };
            let client_nonce = [5; 32];
            let proof = secret.map_or_else(Bytes::new, |secret| {
                Bytes::copy_from_slice(&client_proof(secret, &nonce, &client_nonce))
            });
            let hello = Frame::Hello {
                version: PROTOCOL_VERSION,
                name: "dev-game-1".into(),
                inbox: inbox.into(),
                client_nonce,
                proof,
            };
            self.send(&hello).await;
            hello
        }
    }

    fn connect(hub: &Arc<Hub>, buffer: usize) -> Peer {
        let (client, server) = tokio::io::duplex(buffer);
        let connection =
            serve_connection(server, "test".into(), hub.clone(), CancellationToken::new());
        tokio::spawn(connection);
        let (reader, writer) = tokio::io::split(client);
        Peer {
            reader: FrameReader::new(reader, max_frame(LIMIT)),
            writer,
        }
    }

    fn inbox(index: u64) -> String {
        format!("_INBOX.{index:016x}")
    }

    fn unix_config(path: &std::path::Path) -> HubConfig {
        HubConfig {
            address: HubAddress::Unix(path.to_owned()),
            serve: true,
            secret_file: None,
            max_payload_bytes: LIMIT,
        }
    }

    #[tokio::test(start_paused = true)]
    async fn connection_that_does_not_hello_within_five_seconds_is_closed() {
        let hub = Hub::new(LIMIT, None);
        let mut peer = connect(&hub, 4096);
        let started = Instant::now();

        assert!(matches!(peer.read().await, Some(Frame::Challenge { .. })));
        assert_eq!(peer.read().await, None);
        assert!(started.elapsed() >= HELLO_TIMEOUT);
    }

    #[tokio::test]
    async fn hello_over_the_handshake_frame_limit_is_refused() {
        let hub = Hub::new(LIMIT, None);
        let mut peer = connect(&hub, 64 * 1024);
        assert!(matches!(peer.read().await, Some(Frame::Challenge { .. })));

        let hello = Frame::Hello {
            version: PROTOCOL_VERSION,
            name: "n".repeat(1500),
            inbox: inbox(1),
            client_nonce: [5; 32],
            proof: Bytes::new(),
        };
        peer.send(&hello).await;

        assert!(matches!(
            peer.read().await,
            Some(Frame::Err {
                code: HubErrCode::PayloadTooLarge,
                ..
            })
        ));
        assert_eq!(peer.read().await, None);
    }

    #[tokio::test]
    async fn hello_with_a_malformed_inbox_is_refused() {
        let hub = Hub::new(LIMIT, None);
        for bad in ["_INBOX.short", "_INBOX.ABCDEF0123456789", "dev.game.a"] {
            let mut peer = connect(&hub, 4096);

            peer.hello(None, bad).await;

            let refused = peer.read().await;
            assert!(
                matches!(
                    refused,
                    Some(Frame::Err {
                        code: HubErrCode::BadFrame,
                        ..
                    })
                ),
                "{bad}: {refused:?}"
            );
        }
    }

    #[tokio::test]
    async fn oversized_client_frames_get_a_short_err_instead_of_a_panic() {
        let hub = Hub::new(128 * 1024, None);
        let cases = [
            (
                Frame::Msg {
                    sid: 1,
                    target: "dev.game.a".into(),
                    reply: None,
                    payload: Bytes::from(vec![0xff; 40_000]),
                },
                HubErrCode::BadFrame,
            ),
            (
                Frame::Sub {
                    sid: 1,
                    subject: "dev.game.a".into(),
                    group: Some("A".repeat(65_500)),
                },
                HubErrCode::InvalidSubject,
            ),
        ];
        for (index, (frame, code)) in cases.into_iter().enumerate() {
            let mut peer = connect(&hub, 128 * 1024);
            peer.hello(None, &inbox(index as u64)).await;
            assert!(matches!(peer.read().await, Some(Frame::HelloOk { .. })));

            peer.send(&frame).await;

            let refused = peer.read().await;
            assert!(
                matches!(&refused, Some(Frame::Err { code: got, .. }) if *got == code),
                "{index}: {refused:?}"
            );
        }
    }

    #[tokio::test]
    async fn second_hub_on_a_live_unix_socket_fails_with_address_in_use() {
        let path = temp_path("live.sock");
        let first = serve_hub(&unix_config(&path), CancellationToken::new())
            .await
            .unwrap();

        let second = serve_hub(&unix_config(&path), CancellationToken::new()).await;

        assert!(matches!(second, Err(HubError::AddressInUse(_))));
        first.stop().await;
        assert!(!path.exists(), "stop leaves the socket file behind");
    }

    #[tokio::test]
    async fn stale_unix_socket_file_is_replaced() {
        let path = temp_path("stale.sock");
        drop(std::os::unix::net::UnixListener::bind(&path).unwrap());
        assert!(path.exists());

        let hub = serve_hub(&unix_config(&path), CancellationToken::new())
            .await
            .unwrap();

        let stream = UnixStream::connect(&path).await.unwrap();
        let mut reader = FrameReader::new(stream, max_frame(LIMIT));
        assert!(matches!(
            reader.next().await.unwrap(),
            Some(Frame::Challenge { .. })
        ));
        hub.stop().await;
    }

    #[tokio::test]
    async fn regular_file_at_the_socket_path_is_left_alone() {
        let path = temp_path("regular.sock");
        std::fs::write(&path, b"not a socket").unwrap();

        let refused = serve_hub(&unix_config(&path), CancellationToken::new()).await;

        assert!(matches!(refused, Err(HubError::Bind { .. })));
        assert_eq!(std::fs::read(&path).unwrap(), b"not a socket");
        std::fs::remove_file(path).unwrap();
    }

    #[tokio::test]
    async fn tcp_hub_without_a_secret_fails_to_start() {
        let config = HubConfig {
            address: "tcp:127.0.0.1:0".parse().unwrap(),
            serve: true,
            secret_file: None,
            max_payload_bytes: LIMIT,
        };

        let refused = serve_hub(&config, CancellationToken::new()).await;

        assert!(matches!(refused, Err(HubError::SecretRequired(_))));
    }

    #[tokio::test(start_paused = true)]
    async fn stalled_connection_is_closed_after_ten_seconds() {
        let hub = Hub::new(LIMIT, None);
        let mut stalled = connect(&hub, 64);
        stalled.hello(None, &inbox(1)).await;
        assert!(matches!(stalled.read().await, Some(Frame::HelloOk { .. })));
        stalled
            .send(&Frame::Sub {
                sid: 1,
                subject: "dev.game.a".into(),
                group: None,
            })
            .await;
        let mut publisher = connect(&hub, 64 * 1024);
        publisher.hello(None, &inbox(2)).await;
        assert!(matches!(
            publisher.read().await,
            Some(Frame::HelloOk { .. })
        ));
        let started = Instant::now();

        let payload = Bytes::from_static(&[0; 512]);
        for _ in 0..16 {
            let frame = Frame::Pub {
                target: "dev.game.a".into(),
                reply: None,
                payload: payload.clone(),
            };
            publisher.send(&frame).await;
        }
        tokio::time::sleep(STALL_TIMEOUT + Duration::from_secs(1)).await;
        while stalled.read().await.is_some() {}

        assert!(
            started.elapsed() < IDLE_TIMEOUT,
            "closed by the idle timeout, not the stall"
        );
    }

    #[tokio::test]
    async fn hello_without_a_proof_is_refused_with_unauthorized() {
        let hub = Hub::new(LIMIT, Some(secret(SECRET)));
        let mut peer = connect(&hub, 4096);

        peer.hello(None, &inbox(1)).await;

        let refused = peer.read().await;
        assert!(matches!(
            refused,
            Some(Frame::Err {
                code: HubErrCode::Unauthorized,
                ..
            })
        ));
        assert_eq!(peer.read().await, None);
    }

    #[tokio::test]
    async fn hello_with_a_proof_for_another_secret_is_refused() {
        let hub = Hub::new(LIMIT, Some(secret(SECRET)));
        let mut peer = connect(&hub, 4096);

        peer.hello(
            Some(&secret(b"another secret of at least 32 bytes")),
            &inbox(1),
        )
        .await;

        let refused = peer.read().await;
        assert!(matches!(
            refused,
            Some(Frame::Err {
                code: HubErrCode::Unauthorized,
                ..
            })
        ));
    }

    #[tokio::test]
    async fn a_replayed_hello_fails_against_a_fresh_challenge() {
        let hub = Hub::new(LIMIT, Some(secret(SECRET)));
        let mut first = connect(&hub, 4096);
        let captured = first.hello(Some(&secret(SECRET)), &inbox(1)).await;
        assert!(matches!(first.read().await, Some(Frame::HelloOk { .. })));

        let mut replay = connect(&hub, 4096);
        assert!(matches!(replay.read().await, Some(Frame::Challenge { .. })));
        replay.send(&captured).await;

        let refused = replay.read().await;
        assert!(matches!(
            refused,
            Some(Frame::Err {
                code: HubErrCode::Unauthorized,
                ..
            })
        ));
    }

    #[tokio::test]
    async fn unix_hub_without_a_secret_accepts_a_client_without_one() {
        let path = temp_path("open.sock");
        let handle = serve_hub(&unix_config(&path), CancellationToken::new())
            .await
            .unwrap();
        let (reader, mut writer) = tokio::io::split(UnixStream::connect(&path).await.unwrap());
        let mut reader = FrameReader::new(reader, max_frame(LIMIT));
        assert!(matches!(
            reader.next().await.unwrap(),
            Some(Frame::Challenge { .. })
        ));

        let hello = Frame::Hello {
            version: PROTOCOL_VERSION,
            name: "dev-game-1".into(),
            inbox: inbox(1),
            client_nonce: [5; 32],
            proof: Bytes::new(),
        };
        write_frame(&mut writer, &hello).await.unwrap();

        let Some(Frame::HelloOk {
            proof, max_payload, ..
        }) = reader.next().await.unwrap()
        else {
            panic!("expected HELLO_OK");
        };
        assert!(proof.is_empty());
        assert_eq!(max_payload, 1024);
        handle.stop().await;
    }

    #[tokio::test]
    async fn a_second_client_with_the_same_name_and_secret_is_served_beside_the_first() {
        let hub = Hub::new(LIMIT, Some(secret(SECRET)));
        let mut first = connect(&hub, 4096);
        let mut second = connect(&hub, 4096);

        first.hello(Some(&secret(SECRET)), &inbox(1)).await;
        second.hello(Some(&secret(SECRET)), &inbox(2)).await;

        assert!(matches!(first.read().await, Some(Frame::HelloOk { .. })));
        assert!(matches!(second.read().await, Some(Frame::HelloOk { .. })));
        first.send(&Frame::Ping { nonce: 1 }).await;
        assert_eq!(first.read().await, Some(Frame::Pong { nonce: 1 }));
    }

    #[tokio::test]
    async fn a_hub_with_a_secret_proves_it_in_hello_ok() {
        let hub = Hub::new(LIMIT, Some(secret(SECRET)));
        let mut peer = connect(&hub, 4096);
        let Some(Frame::Challenge { nonce }) = peer.read().await else {
            panic!("expected a challenge");
        };
        let client_nonce = [5; 32];
        let proof = Bytes::copy_from_slice(&client_proof(&secret(SECRET), &nonce, &client_nonce));
        let hello = Frame::Hello {
            version: PROTOCOL_VERSION,
            name: "dev-game-1".into(),
            inbox: inbox(1),
            client_nonce,
            proof,
        };
        peer.send(&hello).await;

        let Some(Frame::HelloOk { proof, .. }) = peer.read().await else {
            panic!("expected HELLO_OK");
        };
        assert_eq!(
            &proof[..],
            hub_proof(&secret(SECRET), &client_nonce, &nonce)
        );
    }

    #[tokio::test]
    async fn bad_frames_after_hello_are_answered_with_err_and_closed() {
        let hub = Hub::new(LIMIT, None);
        let cases = [
            (
                Frame::Sub {
                    sid: 1,
                    subject: "Dev.game.a".into(),
                    group: None,
                },
                HubErrCode::InvalidSubject,
            ),
            (
                Frame::Pub {
                    target: "dev.game.a".into(),
                    reply: None,
                    payload: Bytes::from(vec![0; LIMIT + 1]),
                },
                HubErrCode::PayloadTooLarge,
            ),
            (Frame::Challenge { nonce: [0; 32] }, HubErrCode::BadFrame),
            (
                Frame::Sub {
                    sid: 0,
                    subject: "dev.game.a".into(),
                    group: None,
                },
                HubErrCode::BadFrame,
            ),
            (
                Frame::Pub {
                    target: "dev.game.a".into(),
                    reply: Some("dev.game.b".into()),
                    payload: Bytes::new(),
                },
                HubErrCode::InvalidSubject,
            ),
            (
                Frame::Pub {
                    target: "_INBOX.zz".into(),
                    reply: None,
                    payload: Bytes::new(),
                },
                HubErrCode::InvalidSubject,
            ),
        ];
        for (index, (frame, code)) in cases.into_iter().enumerate() {
            let mut peer = connect(&hub, 64 * 1024);
            peer.hello(None, &inbox(index as u64)).await;
            assert!(matches!(peer.read().await, Some(Frame::HelloOk { .. })));

            peer.send(&frame).await;

            assert!(matches!(peer.read().await, Some(Frame::Err { code: got, .. }) if got == code));
            assert_eq!(peer.read().await, None);
        }
    }

    #[tokio::test]
    async fn two_regions_share_one_hub() {
        use crate::broker::Broker;
        use crate::config::BrokerConfig;
        use crate::envelope::Context;
        use crate::identity::{Identity, Region, Scope, ServerId, ServiceKind};
        use crate::proto::Envelope;
        use crate::subject::Delivery;
        use crate::typed::Rpc;

        const ECHO: Rpc<Envelope, Envelope> = Rpc::new(ServiceKind::Game, "test.echo");
        let path = temp_path("regions.sock");
        let handle = serve_hub(&unix_config(&path), CancellationToken::new())
            .await
            .unwrap();
        let text = format!(
            "kind = \"hub\"\n[hub]\naddress = \"unix:{}\"",
            path.display()
        );
        let config: BrokerConfig = toml::from_str(&text).unwrap();
        let region = |name: &str| Scope::Region(Region::new(name).unwrap());
        let connect = |scope: Scope, kind: ServiceKind| {
            let identity = Identity::new(scope, kind, ServerId::new(1).unwrap()).unwrap();
            Broker::connect(&config, identity)
        };
        let mut games = Vec::new();
        for (name, marker) in [("dev", 1), ("prod", 2)] {
            let game = connect(region(name), ServiceKind::Game).await.unwrap();
            let route = game.route(&ECHO);
            let group = Delivery::Queue(QueueGroup::service(ServiceKind::Game));
            let mut service = game.serve(&route, group).await.unwrap();
            games.push(tokio::spawn(async move {
                let _game = game;
                while let Some(request) = service.next().await {
                    request
                        .reply(&Envelope {
                            uid: marker,
                            ..Envelope::default()
                        })
                        .await
                        .unwrap();
                }
            }));
        }
        let sdk = connect(Scope::Global, ServiceKind::Sdk).await.unwrap();

        for (name, marker) in [("dev", 1), ("prod", 2), ("dev", 1)] {
            let route = ECHO.to(&region(name)).unwrap();
            let reply = sdk
                .request(&route, &Envelope::default(), &Context::default())
                .await;
            assert_eq!(reply.unwrap().uid, marker, "{name}");
        }
        for game in games {
            game.abort();
        }
        handle.stop().await;
    }
}
