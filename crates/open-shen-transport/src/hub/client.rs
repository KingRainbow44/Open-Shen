use std::collections::BTreeMap;
use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use bytes::Bytes;
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt, BufWriter, ReadHalf, WriteHalf};
use tokio::net::TcpStream;
#[cfg(unix)]
use tokio::net::UnixStream;
use tokio::sync::mpsc::error::TrySendError;
use tokio::sync::{mpsc, watch};
use tokio::time::{Instant, timeout, timeout_at};
use tokio_util::sync::CancellationToken;
use tracing::{debug, info, warn};

use crate::address::identity::Identity;
use crate::address::subject::{self, ReplyTo, Subject};
use crate::config::{BrokerConfig, HubAddress, HubConfig};
use crate::error::{BackendError, BrokerError};
use crate::hub::HubError;
use crate::hub::auth::{HELLO_OK_LABEL, HubSecret, client_proof, verify};
use crate::hub::frame::{
    Frame, FrameReader, HANDSHAKE_FRAME, PROTOCOL_VERSION, max_frame, write_frame,
};
use crate::metrics::{self, BackendKind};
use crate::router::client::{ClientCore, RawMessage};
use crate::router::{Delivery, Sid};

/// A publish awaits once this many frames wait for the connection.
const COMMAND_CAPACITY: usize = 2048;
const PING_INTERVAL: Duration = Duration::from_secs(10);
/// Two ping intervals, so one lost PONG is not a dead hub.
const LIVENESS_TIMEOUT: Duration = Duration::from_secs(20);
const BACKOFF_MIN: Duration = Duration::from_millis(50);
const BACKOFF_MAX: Duration = Duration::from_secs(2);
/// Connected this long, the next failure starts the backoff from `BACKOFF_MIN` again.
const BACKOFF_RESET: Duration = Duration::from_secs(10);
const WRITE_BUFFER: usize = 64 * 1024;

#[derive(Clone)]
pub(crate) struct HubClient {
    core: Arc<ClientCore>,
    commands: mpsc::Sender<Frame>,
    state: watch::Receiver<LinkState>,
    reconnects: watch::Receiver<u64>,
    max_payload: Arc<AtomicUsize>,
    task: Arc<TaskGuard>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LinkState {
    Connecting,
    Connected { hub_incarnation: u64 },
    Closed,
}

/// Owns the connection task.
///
/// Dropping the last client clone flushes and stops it.
struct TaskGuard(CancellationToken);

impl Drop for TaskGuard {
    fn drop(&mut self) {
        self.0.cancel();
    }
}

/// What every HELLO of one client carries.
pub(crate) struct Link {
    pub name: String,
    pub secret: Option<HubSecret>,
    pub max_payload: usize,
}

struct Task {
    core: Arc<ClientCore>,
    link: Link,
    commands: mpsc::Receiver<Frame>,
    state: watch::Sender<LinkState>,
    reconnects: watch::Sender<u64>,
    max_payload: Arc<AtomicUsize>,
    cancel: CancellationToken,
    /// Live `SUB` frames by sid, resent in sid order on every connect.
    subs: BTreeMap<Sid, Frame>,
}

enum SessionEnd {
    Closed,
    Lost(HubError),
}

type Reader<S> = FrameReader<ReadHalf<S>>;
type Writer<S> = BufWriter<WriteHalf<S>>;

impl HubClient {
    pub(crate) async fn connect(
        config: &HubConfig,
        common: &BrokerConfig,
        identity: &Identity,
    ) -> Result<Self, BrokerError> {
        let secret = config
            .secret_file
            .as_deref()
            .map(HubSecret::load)
            .transpose();
        let link = Link {
            name: format!(
                "{}-{}-{}",
                identity.scope.as_str(),
                identity.kind.label(),
                identity.id.get()
            ),
            secret: secret.map_err(BackendError::from)?,
            max_payload: config.max_payload_bytes,
        };

        let capacity = common.subscription_capacity;
        let client = match config.address.clone() {
            #[cfg(unix)]
            HubAddress::Unix(path) => {
                Self::start(move || UnixStream::connect(path.clone()), link, capacity)
            }
            HubAddress::Tcp(address) => {
                Self::start(move || TcpStream::connect(address), link, capacity)
            }
        };

        let wait = Duration::from_millis(common.connect_timeout_ms);
        if !client.wait_connected(wait).await {
            client.close().await;
            let address = &config.address;
            return Err(BrokerError::Connect(format!(
                "no hub on {address} after {wait:?}"
            )));
        }

        Ok(client)
    }

    /// Spawns the connection task.
    ///
    /// Tests pass a dialer over `tokio::io::duplex`.
    pub(crate) fn start<D, F, S>(dial: D, link: Link, capacity: usize) -> Self
    where
        D: FnMut() -> F + Send + 'static,
        F: Future<Output = io::Result<S>> + Send + 'static,
        S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        let core = Arc::new(ClientCore::new(
            ClientCore::random_inbox(),
            capacity,
            BackendKind::Hub,
        ));
        let (commands, commands_rx) = mpsc::channel(COMMAND_CAPACITY);
        let (state, state_rx) = watch::channel(LinkState::Connecting);
        let (reconnects, reconnects_rx) = watch::channel(0);
        let max_payload = Arc::new(AtomicUsize::new(link.max_payload));
        let cancel = CancellationToken::new();
        let task = Task {
            core: core.clone(),
            link,
            commands: commands_rx,
            state,
            reconnects,
            max_payload: max_payload.clone(),
            cancel: cancel.clone(),
            subs: BTreeMap::new(),
        };

        tokio::spawn(task.run(dial));

        Self {
            core,
            commands,
            state: state_rx,
            reconnects: reconnects_rx,
            max_payload,
            task: Arc::new(TaskGuard(cancel)),
        }
    }

    async fn wait_connected(&self, wait: Duration) -> bool {
        let mut state = self.state.clone();
        let connected = state.wait_for(|state| matches!(state, LinkState::Connected { .. }));

        matches!(timeout(wait, connected).await, Ok(Ok(_)))
    }

    pub(crate) async fn publish(
        &self,
        subject: &Subject,
        payload: Bytes,
    ) -> Result<(), BackendError> {
        self.send(Frame::Pub { target: subject.to_string(), reply: None, payload })
            .await
    }

    /// The timeout covers the wait for a full command buffer, so a request never outlives it.
    pub(crate) async fn request(
        &self,
        subject: &Subject,
        payload: Bytes,
        timeout: Duration,
    ) -> Result<Bytes, BackendError> {
        let send = |to: ReplyTo| {
            let reply = Some(to.as_str().to_owned());
            self.send(Frame::Pub { target: subject.to_string(), reply, payload })
        };
        self.core.request(timeout, send).await
    }

    pub(crate) async fn subscribe(
        &self,
        subject: &Subject,
        delivery: &subject::Delivery,
    ) -> Result<(Sid, mpsc::Receiver<RawMessage>), BackendError> {
        if self.core.is_closed() {
            return Err(BackendError::Closed);
        }

        let group = match delivery {
            subject::Delivery::Fanout => None,
            subject::Delivery::Queue(group) => Some(group.as_str().to_owned()),
        };

        let (sid, receiver) = self.core.add_sub();
        let sub = Frame::Sub { sid, subject: subject.to_string(), group };
        if let Err(error) = self.send(sub).await {
            self.core.remove_sub(sid);
            return Err(error);
        }

        Ok((sid, receiver))
    }

    /// Behind a full command buffer the UNSUB waits on its own task, or a reconnect resends SUB.
    pub(crate) fn unsubscribe(&self, sid: Sid) {
        self.core.remove_sub(sid);
        let Err(TrySendError::Full(unsub)) = self.commands.try_send(Frame::Unsub { sid }) else {
            return;
        };

        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            debug!("no runtime left to queue the unsubscribe of sid {sid}");
            return;
        };

        let commands = self.commands.clone();
        runtime.spawn(async move {
            let _ = commands.send(unsub).await;
        });
    }

    pub(crate) async fn reply(&self, to: &ReplyTo, payload: Bytes) -> Result<(), BackendError> {
        self.send(Frame::Pub {
            target: to.as_str().to_owned(),
            reply: None,
            payload,
        })
        .await
    }

    pub(crate) fn max_payload(&self) -> usize {
        self.max_payload.load(Ordering::Relaxed)
    }

    pub(crate) fn reconnects(&self) -> watch::Receiver<u64> {
        self.reconnects.clone()
    }

    /// Flushes what is queued, closes the connection, then fails pending requests.
    pub(crate) async fn close(&self) {
        self.task.0.cancel();
        let mut state = self.state.clone();
        let _ = state.wait_for(|state| *state == LinkState::Closed).await;
        self.core.close();
    }

    async fn send(&self, frame: Frame) -> Result<(), BackendError> {
        self.commands
            .send(frame)
            .await
            .map_err(|_| BackendError::Closed)
    }
}

impl Task {
    async fn run<D, F, S>(mut self, mut dial: D)
    where
        D: FnMut() -> F,
        F: Future<Output = io::Result<S>>,
        S: AsyncRead + AsyncWrite + Unpin,
    {
        let mut backoff = BACKOFF_MIN;
        let mut failures: u32 = 0;
        let mut connected_before = false;
        loop {
            let attempt = tokio::select! {
                () = self.cancel.cancelled() => break,
                attempt = self.connect(&mut dial) => attempt,
            };

            match attempt {
                Err(error) => {
                    failures += 1;
                    if failures == 1 || failures.is_power_of_two() {
                        warn!("hub connect failed ({failures} in a row): {error}");
                    }
                }
                Ok((reader, writer, hub_incarnation)) => {
                    failures = 0;
                    info!("connected to the hub, incarnation {hub_incarnation}");
                    if connected_before {
                        metrics::reconnected(BackendKind::Hub);
                        self.reconnects.send_modify(|count| *count += 1);
                    }

                    connected_before = true;
                    let (end, lasted) = self.serve_connected(reader, writer, hub_incarnation).await;
                    if lasted >= BACKOFF_RESET {
                        backoff = BACKOFF_MIN;
                    }

                    match end {
                        SessionEnd::Closed => break,
                        SessionEnd::Lost(error) => warn!("lost the hub connection: {error}"),
                    }

                    self.state.send_replace(LinkState::Connecting);
                }
            }

            tokio::select! {
                () = self.cancel.cancelled() => break,
                () = tokio::time::sleep(backoff) => {}
            }

            backoff = (backoff * 2).min(BACKOFF_MAX);
        }

        self.state.send_replace(LinkState::Closed);
    }

    /// Publishes `Connected`, serves the session and returns how long it lasted.
    async fn serve_connected<S: AsyncRead + AsyncWrite + Unpin>(
        &mut self,
        reader: Reader<S>,
        writer: Writer<S>,
        hub_incarnation: u64,
    ) -> (SessionEnd, Duration) {
        self.state
            .send_replace(LinkState::Connected { hub_incarnation });
        let started = Instant::now();
        let end = self.session(reader, writer).await;

        (end, started.elapsed())
    }

    /// Dial, then CHALLENGE, HELLO and a HELLO_OK whose proof checks out.
    async fn connect<D, F, S>(&self, dial: &mut D) -> Result<(Reader<S>, Writer<S>, u64), HubError>
    where
        D: FnMut() -> F,
        F: Future<Output = io::Result<S>>,
        S: AsyncRead + AsyncWrite + Unpin,
    {
        timeout(LIVENESS_TIMEOUT, self.handshake(dial))
            .await
            .unwrap_or_else(|_| Err(io::Error::from(io::ErrorKind::TimedOut).into()))
    }

    async fn handshake<D, F, S>(
        &self,
        dial: &mut D,
    ) -> Result<(Reader<S>, Writer<S>, u64), HubError>
    where
        D: FnMut() -> F,
        F: Future<Output = io::Result<S>>,
        S: AsyncRead + AsyncWrite + Unpin,
    {
        let (reader, writer) = tokio::io::split(dial().await?);
        let mut reader = FrameReader::new(reader, HANDSHAKE_FRAME);
        let mut writer = BufWriter::with_capacity(WRITE_BUFFER, writer);
        let Some(Frame::Challenge { nonce: hub_nonce }) = reader.next().await? else {
            return Err(io::Error::from(io::ErrorKind::InvalidData).into());
        };

        let client_nonce: [u8; 32] = rand::random();
        write_frame(&mut writer, &self.hello(&hub_nonce, client_nonce)).await?;
        writer.flush().await?;
        let (hub_incarnation, max_payload, proof) = match reader.next().await? {
            Some(Frame::HelloOk { hub_incarnation, max_payload, proof, .. }) => {
                (hub_incarnation, max_payload, proof)
            }
            Some(Frame::Err { code, text }) => return Err(HubError::Refused { code, text }),
            _ => return Err(io::Error::from(io::ErrorKind::InvalidData).into()),
        };

        if hub_incarnation == 0 {
            return Err(HubError::ZeroIncarnation);
        }

        if let Some(secret) = &self.link.secret
            && !verify(secret, &[HELLO_OK_LABEL, &client_nonce, &hub_nonce], &proof)
        {
            return Err(HubError::HubUnauthenticated);
        }

        self.max_payload
            .store(max_payload as usize, Ordering::Relaxed);
        reader.set_max_frame(max_frame(max_payload as usize));

        Ok((reader, writer, hub_incarnation))
    }

    fn hello(&self, hub_nonce: &[u8; 32], client_nonce: [u8; 32]) -> Frame {
        let proof = self.link.secret.as_ref().map_or_else(Bytes::new, |secret| {
            Bytes::copy_from_slice(&client_proof(secret, hub_nonce, &client_nonce))
        });

        Frame::Hello {
            version: PROTOCOL_VERSION,
            name: self.link.name.clone(),
            inbox: self.core.inbox().to_string(),
            client_nonce,
            proof,
        }
    }

    async fn session<S: AsyncRead + AsyncWrite + Unpin>(
        &mut self,
        mut reader: Reader<S>,
        mut writer: Writer<S>,
    ) -> SessionEnd {
        match self.run_session(&mut reader, &mut writer).await {
            Ok(end) => end,
            Err(error) => SessionEnd::Lost(error),
        }
    }

    async fn run_session<S: AsyncRead + AsyncWrite + Unpin>(
        &mut self,
        reader: &mut Reader<S>,
        writer: &mut Writer<S>,
    ) -> Result<SessionEnd, HubError> {
        let mut last_seen = Instant::now();
        let resubscribe = async {
            for sub in self.subs.values() {
                write_frame(writer, sub).await?;
            }
            writer.flush().await
        };

        bounded(last_seen, resubscribe).await?;
        let mut ping = tokio::time::interval_at(Instant::now() + PING_INTERVAL, PING_INTERVAL);
        let mut ping_nonce = 0;
        loop {
            tokio::select! {
                biased;
                () = self.cancel.cancelled() => {
                    self.drain_commands(writer, last_seen).await?;
                    return Ok(SessionEnd::Closed);
                }
                read = timeout_at(last_seen + LIVENESS_TIMEOUT, reader.next()) => {
                    let Ok(read) = read else {
                        let silent = io::Error::new(io::ErrorKind::TimedOut, "hub went silent");
                        return Err(silent.into());
                    };

                    let Some(frame) = read? else {
                        return Err(io::Error::from(io::ErrorKind::UnexpectedEof).into());
                    };

                    last_seen = Instant::now();
                    if let Some(pong) = self.deliver(frame)? {
                        bounded(last_seen, send(writer, &pong)).await?;
                    }
                }
                command = self.commands.recv() => {
                    let Some(frame) = command else {
                        return Ok(SessionEnd::Closed);
                    };

                    self.forward_command(writer, last_seen, frame).await?;
                }
                _ = ping.tick() => {
                    ping_nonce += 1;
                    bounded(last_seen, send(writer, &Frame::Ping { nonce: ping_nonce })).await?;
                }
            }
        }
    }

    /// Writes every queued command, then shuts the writer down.
    async fn drain_commands<S: AsyncRead + AsyncWrite + Unpin>(
        &mut self,
        writer: &mut Writer<S>,
        last_seen: Instant,
    ) -> Result<(), HubError> {
        let drain = async {
            while let Ok(frame) = self.commands.try_recv() {
                write_frame(writer, &frame).await?;
            }
            writer.flush().await?;
            writer.shutdown().await
        };

        bounded(last_seen, drain).await
    }

    /// Writes one command, flushing only when none is queued behind it.
    async fn forward_command<S: AsyncRead + AsyncWrite + Unpin>(
        &mut self,
        writer: &mut Writer<S>,
        last_seen: Instant,
        frame: Frame,
    ) -> Result<(), HubError> {
        match &frame {
            Frame::Sub { sid, .. } => {
                self.subs.insert(*sid, frame.clone());
            }
            Frame::Unsub { sid } => {
                self.subs.remove(sid);
            }
            _ => {}
        }

        let idle = self.commands.is_empty();
        let write = async {
            write_frame(writer, &frame).await?;
            if idle {
                writer.flush().await?;
            }
            Ok(())
        };

        bounded(last_seen, write).await
    }

    /// Hands a hub frame to the core.
    ///
    /// A `PING` returns the `PONG` to send back.
    fn deliver(&self, frame: Frame) -> Result<Option<Frame>, HubError> {
        let delivery = match frame {
            Frame::Msg { sid: 0, target, payload, .. } => {
                Delivery::Reply { to: ReplyTo::new(target), payload }
            }
            Frame::Msg { sid, target, reply, payload } => Delivery::Message {
                sid,
                subject: Subject::parse(&target).map_err(|error| {
                    io::Error::new(
                        io::ErrorKind::InvalidData,
                        format!("hub sent {target:?}: {error}"),
                    )
                })?,
                reply: reply.map(ReplyTo::new),
                payload,
            },
            Frame::NoResponders { reply } => Delivery::NoResponders { to: ReplyTo::new(reply) },
            Frame::Ping { nonce } => return Ok(Some(Frame::Pong { nonce })),
            Frame::Pong { .. } => return Ok(None),
            Frame::Err { code, text } => return Err(HubError::Refused { code, text }),
            other => {
                let text = format!("unexpected {other:?} from the hub");
                return Err(io::Error::new(io::ErrorKind::InvalidData, text).into());
            }
        };
        self.core.handle(delivery);

        Ok(None)
    }
}

/// Writes share the read deadline: a hub that stops reading is as dead as a silent one.
async fn bounded<T>(
    last_seen: Instant,
    write: impl Future<Output = io::Result<T>>,
) -> Result<T, HubError> {
    match timeout_at(last_seen + LIVENESS_TIMEOUT, write).await {
        Ok(written) => Ok(written?),
        Err(_) => Err(io::Error::new(io::ErrorKind::TimedOut, "hub stopped reading").into()),
    }
}

async fn send<W: AsyncWrite + Unpin>(writer: &mut W, frame: &Frame) -> io::Result<()> {
    write_frame(writer, frame).await?;
    writer.flush().await
}

#[cfg(test)]
mod tests {
    use std::future::{Ready, ready};
    use std::sync::{Mutex, PoisonError};

    use tokio::io::DuplexStream;
    use tokio::task::AbortHandle;

    use super::*;
    use crate::address::identity::ServiceKind;
    use crate::address::subject::QueueGroup;
    use crate::hub::server::{Hub, serve_connection};

    const LIMIT: usize = 1024 * 1024;
    const SECRET: &[u8] = b"0123456789abcdef0123456789abcdef";

    type Dials = Arc<Mutex<Vec<Instant>>>;

    /// A hub reached over `tokio::io::duplex`, which a test can stop and restart.
    #[derive(Clone, Default)]
    struct TestHub {
        current: Arc<Mutex<Option<Arc<Hub>>>>,
        connections: Arc<Mutex<Vec<AbortHandle>>>,
    }

    impl TestHub {
        fn up(hub: Arc<Hub>) -> Self {
            let test_hub = Self::default();
            test_hub.replace(Some(hub));

            test_hub
        }

        /// Drops every live connection, then serves new ones from `hub`, or refuses them.
        fn replace(&self, hub: Option<Arc<Hub>>) {
            for connection in lock(&self.connections).drain(..) {
                connection.abort();
            }
            *lock(&self.current) = hub;
        }

        fn dialer(&self) -> impl FnMut() -> Ready<io::Result<DuplexStream>> + Send + 'static {
            let test_hub = self.clone();
            move || {
                let Some(hub) = lock(&test_hub.current).clone() else {
                    return ready(Err(io::ErrorKind::ConnectionRefused.into()));
                };

                let (client, server) = tokio::io::duplex(64 * 1024);
                let connection =
                    serve_connection(server, "test".into(), hub, CancellationToken::new());
                lock(&test_hub.connections).push(tokio::spawn(connection).abort_handle());

                ready(Ok(client))
            }
        }
    }

    fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
        mutex.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn secret() -> HubSecret {
        let path = std::env::temp_dir().join(format!(
            "open-shen-hub-client-{}-{:x}",
            std::process::id(),
            rand::random::<u64>()
        ));
        std::fs::write(&path, SECRET).unwrap();
        let secret = HubSecret::load(&path).unwrap();
        std::fs::remove_file(path).unwrap();

        secret
    }

    fn link(secret: Option<HubSecret>) -> Link {
        Link {
            name: "dev-game-1".into(),
            secret,
            max_payload: LIMIT,
        }
    }

    fn subject(operation: &str) -> Subject {
        Subject::parse(&format!("dev.game.{operation}")).unwrap()
    }

    /// Subscribes a connection attached straight to `hub`'s router, so no client races it.
    fn listen(hub: &Hub, operation: &str) -> mpsc::Receiver<Delivery> {
        let (sink, receiver) = mpsc::channel(2 * COMMAND_CAPACITY);
        let mut router = hub.router();
        let conn = router
            .attach(sink, "_INBOX.ffffffffffffffff".into())
            .unwrap();
        router.subscribe(conn, 1, subject(operation), None).unwrap();

        receiver
    }

    /// Publishes into `hub` until the client's resent `SUB` has landed and one copy is delivered.
    async fn publish_until_delivered(hub: &Hub, target: &str) {
        for _ in 0..100 {
            let outcome = hub
                .router()
                .publish(target, None, Bytes::from_static(b"x"))
                .unwrap();
            if outcome.delivered == 1 {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }

        panic!("nothing ever subscribed to {target}");
    }

    async fn reconnected(client: &HubClient, before: LinkState) {
        let mut state = client.state.clone();
        let changed = state
            .wait_for(|state| matches!(state, LinkState::Connected { .. }) && *state != before);
        changed.await.unwrap();
    }

    /// Sends CHALLENGE, reads the HELLO and answers it with a HELLO_OK carrying `proof`.
    async fn answer_hello(
        server: DuplexStream,
        proof: Bytes,
        hub_incarnation: u64,
    ) -> (Reader<DuplexStream>, WriteHalf<DuplexStream>) {
        let (reader, mut writer) = tokio::io::split(server);
        let mut reader = FrameReader::new(reader, max_frame(LIMIT));
        write_frame(&mut writer, &Frame::Challenge { nonce: [1; 32] })
            .await
            .unwrap();
        let _hello = reader.next().await;
        let hello_ok = Frame::HelloOk {
            version: 1,
            hub_incarnation,
            max_payload: 1024,
            proof,
        };

        write_frame(&mut writer, &hello_ok).await.unwrap();

        (reader, writer)
    }

    /// A hub that answers HELLO with `proof`, then never sends another frame.
    fn silent_hub(
        proof: Bytes,
        hub_incarnation: u64,
        dials: Dials,
    ) -> impl FnMut() -> Ready<io::Result<DuplexStream>> + Send + 'static {
        move || {
            lock(&dials).push(Instant::now());
            let (client, server) = tokio::io::duplex(64 * 1024);
            let proof = proof.clone();
            tokio::spawn(async move {
                let (mut reader, _writer) = answer_hello(server, proof, hub_incarnation).await;
                while let Ok(Some(_)) = reader.next().await {}
            });

            ready(Ok(client))
        }
    }

    /// A hub that answers HELLO, then neither reads nor writes again.
    fn frozen_hub(
        dials: Dials,
    ) -> impl FnMut() -> Ready<io::Result<DuplexStream>> + Send + 'static {
        move || {
            lock(&dials).push(Instant::now());
            let (client, server) = tokio::io::duplex(4096);
            tokio::spawn(async move {
                let _held = answer_hello(server, Bytes::new(), 7).await;
                std::future::pending::<()>().await;
            });

            ready(Ok(client))
        }
    }

    #[tokio::test(start_paused = true)]
    async fn client_resubscribes_every_sid_after_the_hub_restarts() {
        let test_hub = TestHub::up(Hub::new(LIMIT, None));
        let client = HubClient::start(test_hub.dialer(), link(None), 16);
        assert!(client.wait_connected(Duration::from_secs(5)).await);
        let (_, mut fanout) = client
            .subscribe(&subject("a"), &subject::Delivery::Fanout)
            .await
            .unwrap();
        let queue = subject::Delivery::Queue(QueueGroup::service(ServiceKind::Game));
        let (_, mut grouped) = client.subscribe(&subject("b"), &queue).await.unwrap();
        let before = *client.state.borrow();

        let restarted = Hub::new(LIMIT, None);
        test_hub.replace(Some(restarted.clone()));
        reconnected(&client, before).await;

        publish_until_delivered(&restarted, "dev.game.a").await;
        publish_until_delivered(&restarted, "dev.game.b").await;
        assert_eq!(fanout.recv().await.unwrap().subject, subject("a"));
        assert_eq!(grouped.recv().await.unwrap().subject, subject("b"));
    }

    #[tokio::test(start_paused = true)]
    async fn the_reconnect_count_rises_on_a_reconnect_and_not_on_the_first_connect() {
        let test_hub = TestHub::up(Hub::new(LIMIT, None));
        let client = HubClient::start(test_hub.dialer(), link(None), 16);
        assert!(client.wait_connected(Duration::from_secs(5)).await);
        assert_eq!(*client.reconnects().borrow(), 0);
        let before = *client.state.borrow();

        test_hub.replace(Some(Hub::new(LIMIT, None)));
        reconnected(&client, before).await;

        assert_eq!(*client.reconnects().borrow(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn publishes_made_while_disconnected_are_sent_after_reconnect() {
        let test_hub = TestHub::up(Hub::new(LIMIT, None));
        let client = HubClient::start(test_hub.dialer(), link(None), 16);
        assert!(client.wait_connected(Duration::from_secs(5)).await);
        test_hub.replace(None);
        let mut state = client.state.clone();
        state
            .wait_for(|state| *state == LinkState::Connecting)
            .await
            .unwrap();

        client
            .publish(&subject("a"), Bytes::from_static(b"queued"))
            .await
            .unwrap();
        let restarted = Hub::new(LIMIT, None);
        let mut listener = listen(&restarted, "a");
        test_hub.replace(Some(restarted));

        let Some(Delivery::Message { payload, .. }) = listener.recv().await else {
            panic!("expected the queued publish");
        };

        assert_eq!(&payload[..], b"queued");
    }

    #[tokio::test(start_paused = true)]
    async fn reply_sent_during_a_reconnect_reaches_the_pending_request() {
        let hub = Hub::new(LIMIT, None);
        let mut listener = listen(&hub, "a");
        let test_hub = TestHub::up(hub);
        let client = HubClient::start(test_hub.dialer(), link(None), 16);
        assert!(client.wait_connected(Duration::from_secs(5)).await);
        let requester = client.clone();
        let request = tokio::spawn(async move {
            requester
                .request(&subject("a"), Bytes::new(), Duration::from_secs(60))
                .await
        });

        let Some(Delivery::Message { reply: Some(to), .. }) = listener.recv().await else {
            panic!("expected the request");
        };

        let restarted = Hub::new(LIMIT, None);
        test_hub.replace(Some(restarted.clone()));
        for _ in 0..100 {
            let reply = Bytes::from_static(b"answer");
            if restarted
                .router()
                .publish(to.as_str(), None, reply)
                .unwrap()
                .delivered
                == 1
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }

        assert_eq!(&request.await.unwrap().unwrap()[..], b"answer");
    }

    #[tokio::test(start_paused = true)]
    async fn request_to_a_silent_subscriber_times_out() {
        let hub = Hub::new(LIMIT, None);
        let _listener = listen(&hub, "a");
        let test_hub = TestHub::up(hub);
        let client = HubClient::start(test_hub.dialer(), link(None), 16);
        assert!(client.wait_connected(Duration::from_secs(5)).await);
        let started = Instant::now();

        let result = client
            .request(&subject("a"), Bytes::new(), Duration::from_secs(5))
            .await;

        assert!(matches!(result, Err(BackendError::Timeout)));
        assert_eq!(started.elapsed(), Duration::from_secs(5));
    }

    #[tokio::test(start_paused = true)]
    async fn client_reconnects_after_twenty_seconds_of_silence() {
        let dials = Dials::default();
        let client = HubClient::start(silent_hub(Bytes::new(), 7, dials.clone()), link(None), 16);
        assert!(client.wait_connected(Duration::from_secs(5)).await);

        while lock(&dials).len() < 2 {
            tokio::time::sleep(Duration::from_secs(1)).await;
        }

        let dials = lock(&dials);
        let gap = dials[1] - dials[0];
        let twenty = Duration::from_secs(20);
        assert!(
            gap >= twenty && gap < twenty + Duration::from_secs(1),
            "{gap:?}"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn client_reconnects_within_twenty_seconds_when_the_hub_stops_reading() {
        let dials = Dials::default();
        let client = HubClient::start(frozen_hub(dials.clone()), link(None), 16);
        assert!(client.wait_connected(Duration::from_secs(5)).await);

        let payload = Bytes::from(vec![0; 1024]);
        for _ in 0..300 {
            client
                .publish(&subject("a"), payload.clone())
                .await
                .unwrap();
        }

        let redialled = async {
            while lock(&dials).len() < 2 {
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
        };

        timeout(Duration::from_secs(60), redialled)
            .await
            .expect("the client never noticed the hub stopped reading");

        let gap = {
            let dials = lock(&dials);
            dials[1] - dials[0]
        };

        assert!(gap < Duration::from_secs(21), "{gap:?}");
        timeout(Duration::from_secs(21), client.close())
            .await
            .expect("close hung on a hub that stopped reading");
    }

    #[tokio::test(start_paused = true)]
    async fn client_receives_payloads_up_to_the_hubs_limit_over_its_own() {
        let hub = Hub::new(2 * LIMIT, None);
        let test_hub = TestHub::up(hub.clone());
        let sender = HubClient::start(test_hub.dialer(), link(None), 16);
        let receiver = HubClient::start(test_hub.dialer(), link(None), 16);
        assert!(sender.wait_connected(Duration::from_secs(5)).await);
        assert!(receiver.wait_connected(Duration::from_secs(5)).await);
        let (_, mut messages) = receiver
            .subscribe(&subject("a"), &subject::Delivery::Fanout)
            .await
            .unwrap();
        publish_until_delivered(&hub, "dev.game.a").await;
        messages.recv().await.unwrap();

        let size = LIMIT + LIMIT / 2;
        sender
            .publish(&subject("a"), Bytes::from(vec![0; size]))
            .await
            .unwrap();

        let received = timeout(Duration::from_secs(5), messages.recv()).await;
        let message = received.expect("the receiver dropped the message").unwrap();
        assert_eq!(message.payload.len(), size);
    }

    #[tokio::test(start_paused = true)]
    async fn unsubscribe_behind_a_full_command_buffer_still_reaches_the_hub() {
        let test_hub = TestHub::up(Hub::new(LIMIT, None));
        let client = HubClient::start(test_hub.dialer(), link(None), 16);
        assert!(client.wait_connected(Duration::from_secs(5)).await);
        let queue = subject::Delivery::Queue(QueueGroup::service(ServiceKind::Game));
        let (sid, _grouped) = client.subscribe(&subject("b"), &queue).await.unwrap();
        test_hub.replace(None);
        let mut state = client.state.clone();
        state
            .wait_for(|state| *state == LinkState::Connecting)
            .await
            .unwrap();
        for _ in 0..COMMAND_CAPACITY {
            client
                .publish(&subject("a"), Bytes::from_static(b"queued"))
                .await
                .unwrap();
        }

        client.unsubscribe(sid);
        let restarted = Hub::new(LIMIT, None);
        let mut queued = listen(&restarted, "a");
        test_hub.replace(Some(restarted.clone()));
        for _ in 0..COMMAND_CAPACITY {
            queued.recv().await.unwrap();
        }

        tokio::time::sleep(Duration::from_millis(100)).await;

        let outcome = restarted
            .router()
            .publish("dev.game.b", None, Bytes::from_static(b"x"))
            .unwrap();
        assert_eq!(
            outcome.delivered, 0,
            "the hub still routes to the dropped sid"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn reconnect_backoff_doubles_and_caps_at_two_seconds() {
        let dials = Dials::default();
        let recorded = dials.clone();
        let dial = move || {
            lock(&recorded).push(Instant::now());
            ready(Err::<DuplexStream, _>(io::Error::from(
                io::ErrorKind::ConnectionRefused,
            )))
        };

        let _client = HubClient::start(dial, link(None), 16);

        tokio::time::sleep(Duration::from_secs(10)).await;

        let dials = lock(&dials);
        let gaps: Vec<u128> = dials
            .windows(2)
            .take(8)
            .map(|pair| (pair[1] - pair[0]).as_millis())
            .collect();
        assert_eq!(gaps, [50, 100, 200, 400, 800, 1600, 2000, 2000]);
    }

    #[tokio::test(start_paused = true)]
    async fn client_refuses_a_hello_ok_whose_proof_does_not_match() {
        let dials = Dials::default();
        let wrong = Bytes::from_static(&[0; 32]);
        let client = HubClient::start(
            silent_hub(wrong, 7, dials.clone()),
            link(Some(secret())),
            16,
        );

        assert!(!client.wait_connected(Duration::from_secs(5)).await);
        assert!(lock(&dials).len() >= 2, "the client did not retry");
    }

    #[tokio::test(start_paused = true)]
    async fn client_with_a_secret_refuses_a_hub_without_one() {
        let dials = Dials::default();
        let client = HubClient::start(
            silent_hub(Bytes::new(), 7, dials.clone()),
            link(Some(secret())),
            16,
        );

        assert!(!client.wait_connected(Duration::from_secs(5)).await);
        assert!(lock(&dials).len() >= 2, "the client did not retry");
    }

    #[tokio::test(start_paused = true)]
    async fn client_refuses_a_hello_ok_whose_hub_incarnation_is_zero() {
        let dials = Dials::default();
        let client = HubClient::start(silent_hub(Bytes::new(), 0, dials.clone()), link(None), 16);

        assert!(!client.wait_connected(Duration::from_secs(5)).await);
        assert!(lock(&dials).len() >= 2, "the client did not retry");
    }

    #[tokio::test(start_paused = true)]
    async fn client_with_the_hubs_secret_connects() {
        let test_hub = TestHub::up(Hub::new(LIMIT, Some(secret())));

        let client = HubClient::start(test_hub.dialer(), link(Some(secret())), 16);

        assert!(client.wait_connected(Duration::from_secs(5)).await);
    }
}
