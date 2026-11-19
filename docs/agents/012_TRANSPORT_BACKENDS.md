# Human - Transport Backends

"In-process too"

"Yes, `open-shen` binary in the facade crate"

"Protobuf, own schema"

---

# Agent - Transport Backends

## Scope

Builds the three `Backend` variants of `011_TRANSPORT_BROKER` inside `crates/open-shen-transport`:
NATS, the socket hub (its server and its client), and in-process. Also `BrokerConfig`, the shared
routing table used by the hub and in-process backends, and the conformance suite that proves all
three give the delivery rules S1 to S11.

Left to other plans: the `Broker` API, envelope and subjects (`011_TRANSPORT_BROKER`), the tunnel,
including its in-process stream variant (`013_TRANSPORT_TUNNEL`), loading the TOML file, the
all-in-one binary and the bootstrap that serves the hub for node (`022_SERVER_FACADE`), Compose
files and the NATS server image (`038_COMPOSE_DEPLOY`).

## Depends on

- `011_TRANSPORT_BROKER`: `Broker`, `Backend`, `RawMessage`, `RawSubscription`, `Subject`,
  `ReplyTo`, `Delivery`, `QueueGroup`, `Identity`, `BrokerError`.
- Crates (crates.io, 2026-11-16): `async-nats` 0.52.0 (MSRV 1.89, edition 2021; source read for
  this plan), `tokio` 1.54.1 (`net`, `io-util`, `sync`, `time`, `rt`, `macros`), `tokio-util`
  0.7.20 (`CancellationToken`), `futures-util` 0.3.34 (`StreamExt` for the NATS subscriber),
  `bytes` 1.12.1, `rand` 0.10.4, `serde` 1.0.229, `hmac` 0.13.0 and `sha2` 0.11.1 (the hub
  handshake; `sha2` is already a workspace dependency through 004 and 023), `metrics` 0.24.6.

## Design

### Module layout

```
crates/open-shen-transport/src/
  config.rs           BrokerConfig, BackendConfig, HubAddress
  router.rs           Router: subscription table, fan-out, queue round robin, inboxes
  client_core.rs      ClientCore: demux of deliveries to subscriptions and pending requests
  in_process.rs       InProcessBus, InProcessClient
  hub/mod.rs          pub use; HubError
  hub/frame.rs        hub wire frames, encode and decode
  hub/auth.rs         HubSecret, handshake proofs
  hub/server.rs       serve_hub, connection reader and writer tasks
  hub/client.rs       HubClient, reconnect loop
  nats.rs             NatsBackend (feature "nats")
  tests/conformance.rs   S1..S11 against every backend
```

### Configuration

```toml
[broker]
kind = "nats"                    # "nats" | "hub" | "in_process"
request_timeout_ms = 5000
heartbeat_interval_ms = 5000     # read by the presence helper (028)
subscription_capacity = 4096     # per subscription, messages
connect_timeout_ms = 60000       # give up and exit; Compose restarts the process

[broker.nats]
urls = ["nats://nats:4222"]
credentials_file = "/run/secrets/nats.creds"   # optional
token = "..."                                   # optional, exclusive with credentials_file

[broker.hub]
address = "unix:/run/open-shen/hub.sock"       # or "tcp:127.0.0.1:4223"
serve = false                                   # true on the node that hosts the hub
secret_file = "/run/secrets/hub.secret"         # required for tcp, optional for unix
max_payload_bytes = 10485760
```

```rust
#[derive(Clone, Debug, serde::Deserialize)]
pub struct BrokerConfig {
    #[serde(flatten)]
    pub backend: BackendConfig,
    #[serde(default = "defaults::request_timeout_ms")]
    pub request_timeout_ms: u64,
    #[serde(default = "defaults::heartbeat_interval_ms")]
    pub heartbeat_interval_ms: u64,
    #[serde(default = "defaults::subscription_capacity")]
    pub subscription_capacity: usize,
    #[serde(default = "defaults::connect_timeout_ms")]
    pub connect_timeout_ms: u64,
}

#[derive(Clone, Debug, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BackendConfig {
    Nats { nats: NatsConfig },
    Hub { hub: HubConfig },
    InProcess,
}

#[derive(Clone, Debug, serde::Deserialize)]
pub struct NatsConfig {
    pub urls: Vec<String>,
    pub credentials_file: Option<PathBuf>,
    pub token: Option<String>,
}

#[derive(Clone, Debug, serde::Deserialize)]
pub struct HubConfig {
    pub address: HubAddress,              // deserialised from the string form
    #[serde(default)]
    pub serve: bool,
    pub secret_file: Option<PathBuf>,
    #[serde(default = "defaults::max_payload_bytes")]
    pub max_payload_bytes: usize,
}

/// `unix:<path>` or `tcp:<ip>:<port>`; parsed at config load, not on connect.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HubAddress {
    #[cfg(unix)]
    Unix(PathBuf),
    Tcp(SocketAddr),
}
```

`Broker::connect` with `InProcess` fails with `BrokerError::InProcessNeedsBus`; the all-in-one
binary builds one `InProcessBus` and calls `Broker::in_process` for every server it starts.

### Backend errors

```rust
#[derive(Debug, thiserror::Error)]
pub enum BackendError {
    #[error("no responders")]
    NoResponders,
    #[error("timed out")]
    Timeout,
    #[error("payload of {size} bytes exceeds {limit}")]
    PayloadTooLarge { size: usize, limit: usize },
    #[error("connection closed")]
    Closed,
    #[error("hub: {0}")]
    Hub(#[from] HubError),
    #[cfg(feature = "nats")]
    #[error("nats publish: {0}")]
    NatsPublish(#[from] async_nats::PublishError),
    #[cfg(feature = "nats")]
    #[error("nats subscribe: {0}")]
    NatsSubscribe(#[from] async_nats::SubscribeError),
    #[cfg(feature = "nats")]
    #[error("nats request: {0}")]
    NatsRequest(async_nats::RequestError),
    #[cfg(feature = "nats")]
    #[error("nats connect: {0}")]
    NatsConnect(#[from] async_nats::ConnectError),
}
```

`broker.rs` turns `NoResponders`, `Timeout` and `PayloadTooLarge` into the `BrokerError` variants
of the same name, adding the subject; everything else becomes `BrokerError::Backend`.

### Raw subscriptions

```rust
pub(crate) enum RawSubscription {
    #[cfg(feature = "nats")]
    Nats(async_nats::Subscriber),
    Channel(ChannelSubscription),
}

pub(crate) struct ChannelSubscription {
    receiver: mpsc::Receiver<RawMessage>,
    _guard: UnsubscribeGuard,   // Drop removes the sid from ClientCore and queues an unsubscribe
}

impl RawSubscription {
    pub(crate) async fn next(&mut self) -> Option<RawMessage>;
}
```

The NATS variant wraps the library's subscriber directly, so NATS gets no extra task or buffer.
Its own `Drop` unsubscribes (read in `async-nats` 0.52.0 `src/lib.rs`, `impl Drop for Subscriber`).

### NATS backend

```rust
#[derive(Clone)]
pub(crate) struct NatsBackend {
    client: async_nats::Client,
    closed: tokio::sync::watch::Receiver<bool>,
    close_limit: Duration,
}

impl NatsBackend {
    pub(crate) async fn connect(config: &NatsConfig, common: &BrokerConfig, identity: &Identity)
        -> Result<Self, BackendError>;
}
```

Connection, using only APIs read in the 0.52.0 source:

- `ConnectOptions::new()` then `.name(label)` with `label = "<scope>-<kind>-<id>"`,
  `.max_reconnects(None)` (unlimited, also the default), `.retry_on_initial_connect()`,
  `.subscription_capacity(common.subscription_capacity)`, `.request_timeout(None)` (each request
  passes its own), `.event_callback(log_event)`, and `.credentials_file(path).await?` or
  `.token(token)` when configured. `credentials_file` exists only with the `nkeys` feature
  (`src/options.rs` in 0.52.0).
- `retry_on_initial_connect` returns before the first connection, so `connect` waits for the
  first `Event::Connected` seen by the callback (a `tokio::sync::watch`) up to
  `connect_timeout_ms`, then fails with `BrokerError::Connect`.
- `log_event`: `Connected` at `info!`, `Disconnected` and `LameDuckMode` at `warn!`,
  `SlowConsumer(sid)` at `warn!` behind the power-of-two throttle, `ServerError` and
  `ClientError` at `warn!`, `Closed` and `Draining` at `debug!`; `Closed` also sets the `closed`
  watch that `close` waits on.
- Cargo: `async-nats = { version = "0.52.0", default-features = false, features = ["ring", "nuid",
  "nkeys"] }`. JetStream, KV, object store, websockets and service are not used. The first task
  confirms this feature set compiles and that no-responders still works without the `server_2_*`
  features; if it does not, keep the defaults.
- The `nats` Cargo feature of `open-shen-transport` is on by default, so every build compiles
  `async-nats`; the all-in-one build in `022_SERVER_FACADE` may turn it off.

Mapping:

| Broker operation | NATS call |
|---|---|
| `publish` | `client.publish(subject, payload)` |
| `subscribe(Fanout)` | `client.subscribe(subject)` |
| `subscribe(Queue(g))` | `client.queue_subscribe(subject, g.to_string())` |
| `request` | `client.send_request(subject, Request::new().payload(p).timeout(Some(t)))` |
| `reply` | `client.publish(reply_subject, payload)` |
| `max_payload` | `client.max_payload()` |
| `close` | `client.drain()`, then wait for `Event::Closed`, at most `request_timeout_ms` |

Request errors map by `RequestError::kind()`: `NoResponders` to `NoResponders`, `TimedOut` to
`Timeout`, `MaxPayloadExceeded` to `PayloadTooLarge`, the rest to `NatsRequest`. Publish and
reply errors map `MaxPayloadExceeded` to `PayloadTooLarge` too (a reconnect can lower the server's
limit after `Backend::check_size` passed), the rest to `NatsPublish`. No-responders is
reported by the NATS server as a 503 status reply, so the server must be 2.2 or newer;
`038_COMPOSE_DEPLOY` pins a 2.10 or newer image (agent).

Slow consumers: the client drops a message when a subscription's channel is full and raises
`Event::SlowConsumer` (read in `src/lib.rs`, the `TrySendError::Full` arm). That is rule S8, and
the hub and in-process backends copy it. Reconnect resubscribes every live subscription
(`handle_reconnect`), which is rule S11.

Our subjects are valid NATS subjects as they stand; no translation.

### Router (hub and in-process)

One routing table serves both the hub server and the in-process bus, so the two behave the same
by construction (agent).

```rust
pub(crate) type ConnId = u64;
pub(crate) type Sid = u32;              // per connection; 0 is reserved for the inbox

pub(crate) struct Router {
    subjects: HashMap<Subject, SubjectRoutes>,
    inboxes: HashMap<Arc<str>, ConnId>, // inbox prefix -> owner
    conns: HashMap<ConnId, Conn>,
    next_conn: ConnId,
    max_payload: usize,
}

struct SubjectRoutes {
    fanout: Vec<SubKey>,
    groups: Vec<GroupRoutes>,           // few groups per subject, linear scan
}

struct GroupRoutes {
    name: QueueGroup,
    members: Vec<SubKey>,
    next: usize,                        // round robin cursor
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct SubKey { conn: ConnId, sid: Sid }

struct Conn {
    sink: mpsc::Sender<Delivery>,
    inbox: Arc<str>,
    subs: HashMap<Sid, (Subject, Option<QueueGroup>)>,
    dropped: u64,
}

pub(crate) enum Delivery {
    Message { sid: Sid, subject: Subject, reply: Option<ReplyTo>, payload: Bytes },
    Reply { to: ReplyTo, payload: Bytes },
    NoResponders { to: ReplyTo },
}

impl Router {
    pub(crate) fn new(max_payload: usize) -> Self;
    pub(crate) fn attach(&mut self, sink: mpsc::Sender<Delivery>, inbox: Arc<str>)
        -> Result<ConnId, RouterError>;              // DuplicateInbox
    pub(crate) fn detach(&mut self, conn: ConnId);   // drops every sub and the inbox
    pub(crate) fn subscribe(&mut self, conn: ConnId, sid: Sid, subject: Subject,
        group: Option<QueueGroup>) -> Result<(), RouterError>; // DuplicateSid, UnknownConn
    pub(crate) fn unsubscribe(&mut self, conn: ConnId, sid: Sid);
    pub(crate) fn publish(&mut self, target: &str, reply: Option<ReplyTo>, payload: Bytes)
        -> Result<PublishOutcome, RouterError>;      // PayloadTooLarge, InvalidSubject
}

pub(crate) struct PublishOutcome { pub delivered: u32, pub dropped: u32 }
```

`publish(target, reply, payload)`:

1. `payload.len() > max_payload` fails with `PayloadTooLarge`.
2. If `target` starts with `_INBOX.`: split the prefix (`_INBOX.<16 hex>`), find its connection,
   `try_send(Delivery::Reply)`. Unknown prefix: drop silently (the requester is gone).
3. Else parse `target` as a `Subject`. For each fan-out key, then for each group's member at
   `next` (cursor then advances modulo the member count), `try_send(Delivery::Message)`.
4. `try_send` that fails `Full` counts a drop on that connection and logs a throttled `warn!`
   naming the subject; `Closed` marks the connection for `detach` after the loop.
5. If `reply` is set and zero keys were found, `try_send(Delivery::NoResponders { to: reply })` to
   the reply's owner. Keys found but all dropped is not no-responders; the requester times out.

The router is held in a `std::sync::Mutex` and every method is synchronous; no lock is held over
an `.await` because the router only uses `try_send`. One publisher's messages enter every sink in
call order, and sinks are FIFO, which gives S4.

Queue group members are kept in subscription order. Removing a member keeps the cursor pointing at
the same next member, or wraps to 0.

### ClientCore (hub and in-process clients)

```rust
pub(crate) struct ClientCore {
    inbox: Arc<str>,                                     // "_INBOX.<16 hex>", random per Broker
    subs: Mutex<HashMap<Sid, mpsc::Sender<RawMessage>>>,
    pending: Mutex<HashMap<u64, oneshot::Sender<Result<Bytes, BackendError>>>>,
    next_sid: AtomicU32,                                 // starts at 1
    next_token: AtomicU64,
    capacity: usize,
}

impl ClientCore {
    pub(crate) fn handle(&self, delivery: Delivery);    // demux; never awaits
    pub(crate) fn new_request(&self) -> (ReplyTo, oneshot::Receiver<Result<Bytes, BackendError>>);
    pub(crate) fn add_sub(&self) -> (Sid, mpsc::Receiver<RawMessage>);
    pub(crate) fn remove_sub(&self, sid: Sid);
}
```

`handle`: `Message` goes to its sid's channel with `try_send` (full: drop and throttled warn, the
second half of S8); `Reply` resolves the pending token parsed from the inbox suffix;
`NoResponders` resolves it with `Err(NoResponders)`. A request removes its pending entry on
timeout, so a late reply finds nothing and is dropped.

### In-process backend

```rust
#[derive(Clone)]
pub struct InProcessBus {
    router: Arc<Mutex<Router>>,
    tunnels: Arc<Mutex<HashMap<(Region, ServerId), mpsc::Sender<DuplexStream>>>>, // used by 013
}

#[derive(Clone)]
pub(crate) struct InProcessClient {
    bus: InProcessBus,
    conn: ConnId,
    core: Arc<ClientCore>,
    _pump: Arc<PumpGuard>,      // owns the demux task; Drop cancels it
}

impl InProcessBus {
    pub fn new() -> Self;       // max payload 10 MiB, same as the hub default
}
```

Each client gets a router sink (`mpsc::channel(subscription_capacity)`) and one demux task that
feeds `ClientCore::handle`. Publishing locks the router, routes, unlocks; the publisher never
awaits a subscriber's handler, unlike Starlight's direct transport, which awaited each handler in
turn and shared the live object.

It still serialises (agent): payloads are the encoded `Bytes` that `broker.rs` built, so a
receiver decodes its own copy, a message that does not round-trip fails the same way it would on
NATS, and payload limits, slow-consumer drops, no-responders and queue round robin come from the
same router as the hub. Only the socket is missing.

`close` detaches the connection and cancels the demux task; pending requests fail with `Closed`.

### Socket hub

#### Where the hub runs

The hub is a mode of the node binary, not a standalone process (agent, accepted). Reasons:

- Every regional deployment already runs exactly one node, and every other server waits for node
  at startup anyway, so hosting the hub there adds no process and no start-order rule.
- One hub serves every region on a host (agent): subjects carry their region, so one router
  delivers them all. Exactly one node on the host is configured with `broker.hub.serve = true`;
  every other node, and every regional and global server on the host, connects to it as a client.
  A second node configured to serve fails its bind with `AddressInUse` at startup.
- 001 lists the binaries; a standalone hub would be a new one.
- Restarting node restarts the hub. Clients survive that (reconnect below), and the registry is
  rebuilt by re-announce at the same moment, so the two recoveries happen once instead of twice.

The hub itself is library code, `open_shen_transport::hub::serve_hub`, so a test, or a later
decision to split it out, calls the same function. The bootstrap (022) calls it for node before
node connects its own broker, when `broker.kind = "hub"` and `broker.hub.serve = true`; node then
connects to its own socket like any client. Global servers (sdk, dispatch) on a single host
connect to the same hub.

#### Server

```rust
pub struct HubHandle {
    shutdown: CancellationToken,
    accept: JoinHandle<()>,     // owns every connection task through a JoinSet
}

pub async fn serve_hub(config: &HubConfig, shutdown: CancellationToken)
    -> Result<HubHandle, HubError>;

#[derive(Debug, thiserror::Error)]
pub enum HubError {
    #[error("bind {address}: {source}")]
    Bind { address: String, #[source] source: io::Error },
    #[error("another hub is listening on {0}")]
    AddressInUse(String),
    #[error("hub on tcp {0} needs broker.hub.secret_file")]
    SecretRequired(SocketAddr),
    #[error("hub secret {path}: {source}")]
    Secret { path: PathBuf, #[source] source: io::Error },
    #[error("hub secret is {0} bytes, under the 32 byte minimum")]
    WeakSecret(usize),
    #[error("hub could not prove it holds the shared secret")]
    HubUnauthenticated,
    #[error("frame: {0}")]
    Frame(#[from] FrameError),
    #[error("hub refused the connection: {code:?}: {text}")]
    Refused { code: HubErrCode, text: String },
    #[error("io: {0}")]
    Io(#[from] io::Error),
}
```

- Unix: if the socket path exists, try to connect to it. Success means a live hub: fail with
  `AddressInUse`. Failure means a stale file from a crash: remove it and bind. Set the socket
  file mode to `0o660`.
- TCP: a hub without `secret_file` fails to start with `SecretRequired`, loopback included, since
  any local user can reach a loopback port. A non-loopback address logs one `warn!` at start: the
  handshake authenticates, but hub traffic is not encrypted, so a deployment across an untrusted
  network uses NATS with TLS (the wiki says so).
- Per accepted connection: a reader task and a writer task, both in the accept task's `JoinSet`.
  The reader parses frames and calls the router under the lock; the writer drains the
  connection's `mpsc::Receiver<Delivery>` (capacity 65536) into a 64 KiB `BufWriter`, flushing
  whenever the receiver is momentarily empty.
- The hub sends `CHALLENGE` the moment it accepts. The connection must answer with `HELLO`
  within 5 s, or it is closed. A second `HELLO`, an unknown op, a frame over the limit or an
  invalid subject is answered with `ERR` and the connection is closed; so is a `HELLO` that fails
  the handshake below.
- Stall: if the writer has deliveries queued and no write has completed for 10 s, the connection
  is closed; the client reconnects. Drops before that point are rule S8.
- Idle: a connection that sends nothing for 30 s (a client pings every 10 s) is closed.
- On close, `Router::detach`. On `shutdown`, stop accepting, close every connection, remove the
  Unix socket file.

#### Handshake

A shared secret authenticates both ends; the secret never crosses the socket.

```rust
/// Raw bytes of `secret_file`, trailing newline trimmed; Debug prints nothing of it.
pub struct HubSecret(Box<[u8]>);

impl HubSecret {
    pub fn load(path: &Path) -> Result<Self, HubError>;   // Secret, WeakSecret (< 32 bytes)
}

pub(crate) fn client_proof(secret: &HubSecret, hub_nonce: &[u8; 32], client_nonce: &[u8; 32])
    -> [u8; 32];
pub(crate) fn hub_proof(secret: &HubSecret, client_nonce: &[u8; 32], hub_nonce: &[u8; 32])
    -> [u8; 32];
pub(crate) fn verify(secret: &HubSecret, message: &[&[u8]], received: &[u8]) -> bool;
```

- `client_proof` is HMAC-SHA256 keyed by the secret over `b"open-shen hub hello"`, the hub nonce
  and the client nonce; `hub_proof` over `b"open-shen hub ok"`, the client nonce and the hub nonce.
  Both nonces are 32 fresh random bytes per connection, so a captured `HELLO` fails against the
  next challenge. `verify` recomputes the MAC and compares through `hmac`'s constant-time
  `verify_slice`.
- Hub with a secret: a `HELLO` whose proof is empty or wrong gets `ERR Unauthorized` and the
  connection closes, with a throttled `warn!` naming the peer address.
- Hub without a secret (Unix socket only): proofs are not checked, and `HELLO_OK` carries an empty
  proof. Access rests on the socket's `0o660` file mode.
- Client with a secret: a `HELLO_OK` whose proof is empty or wrong closes the connection with
  `HubError::HubUnauthenticated`, then reconnects with backoff like any failed dial. A client
  without a secret sends an empty proof and checks nothing.
- So a secret configured on one side only fails on the first connect, whichever side lacks it.
  Every process sharing a hub reads the same file, `broker.hub.secret_file` (env
  `OPEN_SHEN__BROKER__HUB__SECRET_FILE`, 022's override form); Compose mounts it as a secret
  (038). The secret itself is never a config value, so it stays out of TOML files and `ps`.
- The hub keys a connection by its inbox prefix only; `HELLO`'s `name` (`<scope>-<kind>-<id>`)
  is a log label. A second connection under a live identity that differs only by incarnation,
  authenticated with the same shared secret, is accepted and served beside the first: 022's
  `--health` probe relies on it. Refusing a duplicate server id is node's job (028), not the
  hub's.

#### Frames

All integers big-endian. A frame is `len: u32` (bytes after this field, at most
`max_payload_bytes + 1024`), then `op: u8`, then the op's fields. `string` is `u16` length then
UTF-8; `bytes` is `u32` length then raw bytes; an empty string means "none" where noted.

```
op    name        direction  fields
0x0B  CHALLENGE   h -> c     nonce:bytes (32)
0x01  HELLO       c -> h     version:u16 (=1)  name:string  inbox:string  client_nonce:bytes (32)
                             proof:bytes (32, or empty without a secret)
0x02  HELLO_OK    h -> c     version:u16  hub_incarnation:u64 (never 0)  max_payload:u32
                             proof:bytes (32, or empty without a secret)
0x03  SUB         c -> h     sid:u32  subject:string  group:string (empty = fan-out)
0x04  UNSUB       c -> h     sid:u32
0x05  PUB         c -> h     target:string (subject or inbox)  reply:string (empty = none)
                             payload:bytes
0x06  MSG         h -> c     sid:u32 (0 = inbox reply)  target:string  reply:string  payload:bytes
0x07  NO_RESP     h -> c     reply:string
0x08  PING        both       nonce:u64
0x09  PONG        both       nonce:u64
0x0A  ERR         h -> c     code:u16  text:string; the hub closes after sending it
```

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u16)]
pub enum HubErrCode {
    BadFrame = 1,
    Version = 2,
    InvalidSubject = 3,
    PayloadTooLarge = 4,
    DuplicateInbox = 5,
    DuplicateSid = 6,
    HelloRequired = 7,
    Unauthorized = 8,
}

pub(crate) enum Frame {
    Challenge { nonce: [u8; 32] },
    Hello { version: u16, name: String, inbox: String, client_nonce: [u8; 32], proof: Bytes },
    HelloOk { version: u16, hub_incarnation: u64, max_payload: u32, proof: Bytes },
    Sub { sid: Sid, subject: String, group: Option<String> },
    Unsub { sid: Sid },
    Pub { target: String, reply: Option<String>, payload: Bytes },
    Msg { sid: Sid, target: String, reply: Option<String>, payload: Bytes },
    NoResponders { reply: String },
    Ping { nonce: u64 },
    Pong { nonce: u64 },
    Err { code: HubErrCode, text: String },
}

pub(crate) fn encode(frame: &Frame, out: &mut BytesMut);
/// Ok(None) when `buf` holds less than one frame; payload is a zero-copy slice of `buf`.
pub(crate) fn decode(buf: &mut BytesMut, max_frame: u32) -> Result<Option<Frame>, FrameError>;
```

A `PUB` whose `reply` is set is a request. A `MSG` for sid 0 carries a reply to this client's
inbox. `NO_RESP` names the reply inbox of the request nobody could take.

#### Client

```rust
#[derive(Clone)]
pub(crate) struct HubClient {
    core: Arc<ClientCore>,
    commands: mpsc::Sender<Frame>,  // capacity 2048; a publish awaits when full
    state: watch::Receiver<LinkState>,
    max_payload: Arc<AtomicUsize>,
    _task: Arc<TaskGuard>,          // owns the connection task; Drop cancels it
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LinkState {
    Connecting,
    Connected { hub_incarnation: u64 },
    Closed,
}
```

Connection task, as a state machine:

```
Connecting --dial ok, CHALLENGE, HELLO, HELLO_OK with a valid proof--> Connected
Connecting --dial, hello or proof fails--> wait backoff --> Connecting
Connected  --EOF, io error, ERR, 20 s without any frame--> wait backoff --> Connecting
any        --close()--> Closed
backoff: 50 ms, doubled per failure, capped at 2 s, reset after 10 s connected
```

- The inbox prefix is chosen once per `HubClient` and sent in every `HELLO`, so a reply sent
  while the client was reconnecting still finds it after the hub restarts.
- On every `Connected`: send `SUB` for every live sid in sid order, then resume draining
  `commands`. Publishes made while disconnected wait in `commands` (S11, and the same behaviour
  as the NATS client's command buffer); a full buffer makes `publish` await.
- Pending requests are not failed on disconnect; they keep their own timeout (NATS behaviour).
- `PING` every 10 s while connected. Any received frame counts as liveness.
- Logs: first failure of a connect attempt at `warn!` with the reason, later ones on the
  power-of-two throttle, `Connected` at `info!` with the hub incarnation, so an operator sees
  "hub restarted" as a new incarnation.
- `Broker::connect` returns once the first `Connected` is seen, or fails after
  `connect_timeout_ms`.
- `HubClient` connection code is generic over `AsyncRead + AsyncWrite + Unpin + Send` so tests run
  it over `tokio::io::duplex` with paused time; the dialer is a `pub(crate)` constructor argument
  used only by tests and by `HubClient::connect`.

### Metrics

Recorded through the `metrics` facade and exported by the bootstrap's `/metrics` endpoint (030,
022), next to the broker metrics of `011_TRANSPORT_BROKER`.

| Name | Kind | Labels | Counts |
|---|---|---|---|
| `broker_dropped_total` | counter | backend | S8 drops: router sinks, `ClientCore` channels, NATS `SlowConsumer` events |
| `broker_reconnects_total` | counter | backend | connections re-established after a loss (hub client, NATS `Connected` after the first) |
| `hub_connections` | gauge | none | live connections on a serving hub |
| `hub_auth_failures_total` | counter | none | `HELLO`s refused with `Unauthorized` |

NATS drops and reconnects are counted best-effort: async-nats hands events over a 128-slot channel
with `try_send`, so a storm of `SlowConsumer` events can lose some, and a `Connected` with them.

### Conformance suite

`crates/open-shen-transport/tests/conformance.rs` runs one async test function per rule S1 to
S11 against a backend factory. Every rule is instantiated for `in_process` and `hub` (hub over a
temporary Unix socket on Unix, TCP loopback elsewhere). The NATS instances run only when
`OPEN_SHEN_TEST_NATS_URL` is set, and print a skip line otherwise, so `cargo test --workspace`
never needs a NATS server. A rule that needs time (S7) runs with paused time on in-process and
hub-over-duplex, and with a 200 ms timeout on NATS.

## Persistence

None.

## Events and intents

None.

## Packets

None.

## Data

None.

## Tests

Unit tests:

- `config.rs`: `broker_config_parses_each_backend_kind_from_toml`,
  `hub_address_parses_unix_and_tcp_forms`, `hub_address_rejects_an_unknown_scheme`,
  `missing_numeric_settings_fall_back_to_their_defaults`.
- `hub/frame.rs`: `each_hub_frame_round_trips_through_the_codec` (`CHALLENGE` included),
  `pub_frame_golden_bytes_match_the_documented_layout`,
  `decode_waits_for_a_whole_frame_before_returning_one`,
  `decode_rejects_a_length_over_the_frame_limit`,
  `decode_rejects_an_unknown_op`, `msg_payload_is_sliced_without_copying`.
- `router.rs`: `fanout_delivers_one_copy_to_every_subscriber`,
  `queue_group_rotates_through_its_members_in_order`,
  `each_queue_group_and_each_fanout_subscriber_get_a_copy`,
  `removing_a_queue_member_keeps_the_rotation_going`,
  `request_with_no_subscriber_gets_no_responders_back`,
  `request_whose_only_target_is_full_is_not_no_responders`,
  `full_sink_drops_for_that_connection_only`,
  `reply_to_an_inbox_reaches_its_owner`, `reply_to_an_unknown_inbox_is_dropped`,
  `detach_removes_every_subscription_and_the_inbox`,
  `duplicate_inbox_prefix_is_refused`, `payload_over_the_limit_is_refused`.
- `client_core.rs`: `late_reply_after_timeout_is_dropped`,
  `message_for_a_removed_sid_is_discarded`.
- `hub/client.rs` (paused time, duplex streams):
  `client_resubscribes_every_sid_after_the_hub_restarts`,
  `publishes_made_while_disconnected_are_sent_after_reconnect`,
  `reply_sent_during_a_reconnect_reaches_the_pending_request`,
  `client_reconnects_after_twenty_seconds_of_silence`,
  `reconnect_backoff_doubles_and_caps_at_two_seconds`.
- `hub/server.rs`: `connection_that_does_not_hello_within_five_seconds_is_closed`,
  `second_hub_on_a_live_unix_socket_fails_with_address_in_use`,
  `stale_unix_socket_file_is_replaced`, `tcp_hub_without_a_secret_fails_to_start`,
  `stalled_connection_is_closed_after_ten_seconds`,
  `hello_without_a_proof_is_refused_with_unauthorized`,
  `hello_with_a_proof_for_another_secret_is_refused`,
  `a_replayed_hello_fails_against_a_fresh_challenge`,
  `unix_hub_without_a_secret_accepts_a_client_without_one`,
  `a_second_client_with_the_same_name_and_secret_is_served_beside_the_first`.
- `hub/auth.rs`: `proofs_match_the_golden_hmac_sha256_values`,
  `a_secret_shorter_than_32_bytes_is_refused`, `a_trailing_newline_is_not_part_of_the_secret`.
- `hub/client.rs`: `client_refuses_a_hello_ok_whose_proof_does_not_match`,
  `client_with_a_secret_refuses_a_hub_without_one`,
  `client_refuses_a_hello_ok_whose_hub_incarnation_is_zero`.
- `conformance.rs`: `s1_publish_without_subscribers_succeeds` through
  `s11_subscriptions_survive_a_reconnect`, one per rule, each for every backend.
- `hub/server.rs`: `two_regions_share_one_hub` (servers of two regions and a global one on one
  hub; each region's queue group answers only its own subjects).

In-game checks, recorded on the `nats.rs` and `in_process.rs` entries of
`crates/open-shen-transport/src/INDEX.md` and the `server.rs` entry of
`crates/open-shen-transport/src/hub/INDEX.md`:

- [ ] **In-game:** start the Compose stack with `broker.kind = "nats"`, log in with a fresh
  account; the loading screen clears and the avatar spawns.
- [ ] **In-game:** on one host without Docker, start node with `broker.hub.serve = true` and every
  other server with `broker.kind = "hub"` on the same Unix socket, log in; the avatar spawns.
- [ ] **In-game:** run the all-in-one `open-shen` binary, log in; the avatar spawns.
- [ ] **In-game:** in hub mode, walk around, restart node, keep walking for 30 s, then log in a
  second client; the first client was never disconnected and the second avatar spawns.
- [ ] **In-game:** serve the hub on `tcp:127.0.0.1:4223` with one `secret_file` shared by every
  server, log in; the avatar spawns. Restart one game server with a different secret; its log
  shows the hub refusing it with `Unauthorized`, and logging in still works on the others.

## References

- Starlight: `Source/Starlight/Rpc/DirectRpcTransport.cs` (exact-subject table; awaits handlers
  on the publisher and shares the live object, the two things the in-process backend avoids).
- Starlight: `Source/Starlight/Rpc/DirectRpcMessage.cs` (the zero-copy wrapper not copied here).
- Starlight: `Tests/Starlight.Tests/DirectRpcTransportTests.cs` (the rule-per-test shape the
  conformance suite follows).
- hk4e-sources (under `data/jenkins/jenkins_hk4e/workspace/hk4e_3.4_dev/`):
  `nodeserver/src/network/service_session_mgr.cpp` (sessions by type, broadcast by type, pick by
  consistent hash: the official star router the hub replaces);
  `nodeserver/src/network/service_session.cpp` (register first, refuse packets before
  registration, keepalive); `framework/common/minet/net_tools/src/packet.cpp` (length-prefixed
  frame with magic, the shape the hub frame simplifies).
- async-nats 0.52.0 source, read for this plan: `src/client.rs` (`publish`, `queue_subscribe`,
  `send_request`, `RequestErrorKind`), `src/options.rs` (defaults: 64k subscription capacity,
  unlimited reconnects, 10 s request timeout), `src/lib.rs` (slow-consumer drop, resubscribe on
  reconnect, `Subscriber` drop unsubscribes).

## Tasks

- [x] Add `async-nats`, `tokio-util`, `futures-util` to workspace dependencies in sorted position;
  confirm the reduced `async-nats` feature set compiles, or fall back to its defaults.
- [x] `config.rs`: TOML tests first, then `BrokerConfig`, `BackendConfig`, `HubAddress`.
- [x] `router.rs`: router tests with `todo!()` bodies, watch them fail, implement.
- [x] `client_core.rs`: demux tests, then implementation.
- [x] In-process backend (`in_process.rs`) and the `Backend::InProcess` arms in `broker.rs`; this
  unblocks the broker-level tests of `011_TRANSPORT_BROKER`.
- [x] `tests/conformance.rs` skeleton with the in-process factory; all eleven rules green.
- [x] Add `hmac` to workspace dependencies in sorted position; confirm `Hmac<Sha256>`,
  `KeyInit::new_from_slice` and `Mac::verify_slice` in `hmac` 0.13.0 with `sha2` 0.11.1.
- [x] `hub/auth.rs`: golden proof tests and secret loading tests, then `HubSecret` and the proofs.
- [x] `hub/frame.rs`: golden and round-trip tests, then the codec.
- [x] `hub/server.rs`: server tests, then `serve_hub`.
- [x] `hub/client.rs`: reconnect tests on paused time, then the client; add the hub factory to the
  conformance suite.
- [x] `nats.rs` behind the `nats` feature; add the NATS factory gated on
  `OPEN_SHEN_TEST_NATS_URL`; run the suite once against a local NATS server and note the result
  in the progress log.
- [x] Record the in-game checks above in `crates/open-shen-transport/src/INDEX.md` and
  `crates/open-shen-transport/src/hub/INDEX.md`.
- [x] Metrics above, recorded where the drops, reconnects and refusals happen.
- [x] Run the full gate from `rust.md`.

## Open questions

None.

## Progress

- [11-16-2026] (11:31:11) M1 slice: in-process backend and socket hub, NATS left for M6 per
  `002_ROADMAP`. Built `config.rs`, `router.rs`, `client_core.rs`, `in_process.rs`, `hub/`
  (`auth.rs`, `frame.rs`, `server.rs`, `client.rs`), `metrics.rs` and `tests/conformance.rs`,
  together with the rest of 011 (`broker.rs`, `incoming.rs`, `error.rs`, `ReplyTo`). Every listed
  unit test exists; config, router, client core, auth, frame and the broker-level tests were seen
  failing on `todo!()` first. The server and client tests were written after their code and checked
  by mutating it instead (stall timeout, resubscribe loop, proof check, liveness).
- Not built, M6: `nats.rs`, the `nats` Cargo feature, `async-nats` and `futures-util`, the
  `Nats` variants of `BackendConfig`, `BackendError` and `RawSubscription`, the NATS conformance
  factory and the NATS in-game check. `kind = "nats"` fails to parse until then.
- Deviations:
  - `InProcessBus` has no `tunnels` map; 013 adds it with its first user.
  - `RawSubscription` is a struct until NATS makes it an enum.
  - `ClientCore::request(timeout, send)` replaces `new_request`: it registers the pending reply,
    sends, waits and removes the entry on every exit, so the timeout also covers a full buffer.
    `ClientCore` also carries its backend kind (metrics label) and a closed flag.
  - Router drops are counted by the caller from `PublishOutcome.dropped`, so one router serves
    both metric labels.
  - `HubHandle::stop` (cancel, then await the accept task) is the handle's only method.
  - Each hub connection is one task that runs its reader and writer with `join!`, both owned by
    the accept task's `JoinSet`; an RAII lease detaches it from the router even on abort.
  - Error codes not named by the plan: a second `HELLO` or a hub-only frame from a client is
    `BadFrame`, a frame over the limit is `PayloadTooLarge`.
  - `QueueGroup::new` (crate-private, token check) builds a group named on the wire.
  - S7 on the hub runs over a real Unix socket with a 200 ms timeout in `conformance.rs`, which
    only sees the public API; the paused-time case is `request_to_a_silent_subscriber_times_out`
    over a duplex in `hub/client.rs`. S11 runs on the hub only: in-process has no connection to
    lose.
  - In-game checks: the in-process one sits on the `src/in_process.rs` entry of the crate's
    `INDEX.md`, which already lists every `src/` file, instead of a new `src/INDEX.md`; the hub
    ones are in the new `src/hub/INDEX.md`.
- Blocked by 011's open questions: nothing in this plan.
- Gate passed on the whole workspace (`fmt --check`, `clippy -D warnings`, `test`). The gate
  task stays open until the NATS tasks land; so does the in-game task, which lacks the NATS check.
- [11-16-2026] (11:58:58) Review fixes, each with a test seen failing first.
  - Hub client: every write shares the 20 s liveness deadline, so a hub that stops reading is
    dropped and `close` cannot hang; the frame limit switches to `HELLO_OK`'s `max_payload`; an
    `UNSUB` that a full command buffer refuses waits on its own task instead of being lost, so a
    reconnect no longer resends a dropped queue member.
  - Hub server: the stall close detaches at 10 s (the shutdown flush had pushed it to 20 s); a
    connection task that panics is logged; accept errors pause 100 ms.
  - Deviations:
    - Both ends read with a 1024-byte frame limit until the handshake is done, so a peer
      without the secret cannot make the hub buffer a full payload.
    - `ERR` text is cut to 256 bytes and no longer echoes the client's frame.
    - The hub refuses a `HELLO` inbox that is not `_INBOX.<16 hex>` and `SUB` sid 0 with
      `BadFrame`, and a `PUB` target or reply that starts like an inbox but is malformed or over
      128 bytes, or a reply that is not an inbox, with `InvalidSubject`.
    - A stale Unix socket is removed only when connecting is refused and the path is a socket;
      any other failure is `HubError::Bind`, so a live hub this process cannot open survives.
    - `subscription_capacity = 0` fails at config load.
    - A queue group named on the wire is capped at 32 bytes, 011's token limit.
    - Hub conformance runs over a real Unix socket, so its quiet windows (S1, S3, S8: 50 ms),
      S11's retry loop and S7 (200 ms) wait in real time; the in-process rules run on paused
      time. S3 checks one copy per group across its members, not the round robin, and every
      wait for a message times out after 5 s instead of hanging.
  - Rejected: sid wrap after 2^32 subscriptions on one client (`Sid` is `u32` on the wire); the
    bind-to-chmod window (under any umask that clears the others' write bit, the fresh socket
    is never more open than `0o660`); rewriting history so the router-only commit passes clippy
    alone.
- [11-16-2026] (12:06:40) Cross-branch critique fixes.
  - `HubConfig` denies unknown keys, so a misspelled `secret_file` fails at load instead of
    starting a Unix hub with no secret (022's rule for config structs without `flatten`).
    `BrokerConfig` keeps accepting them: it flattens `BackendConfig`, which serde cannot combine
    with `deny_unknown_fields`.
  - The hub logs a client's `HELLO` name quoted and escaped, so an unauthenticated peer cannot
    write its own log lines.
  - Hub conformance now runs on paused time too, S7 with the same 5 s timeout as in-process: a
    Unix socket write is readable at once, so the clock only advances once the hub and both
    clients are idle and the quiet windows of S1, S3 and S8 prove absence instead of lateness.
    Checked by breaking each of the three rules (all fail) and by 400 parallel runs (all pass).
    This replaces the real-time note in the previous entry.
  - Rejected: a reply with retcode `FAIL` and the reason in the envelope error text (023). 011
    sets `error` only with a non-OK status and `request` returns only the body, so carrying it on
    an OK reply changes both plans' contract; left as an open question for whoever owns 011 and
    023. The server and client tests written after their code stay as recorded above.
- [11-17-2026] (21:24:45) From 011: the broker payload cap is 10 MiB (human, for 029's
  `block_page` of 30); the figures above that meant the 8 MiB cap now say 10 MiB.
- [11-18-2026] (19:51:45) From 011: the hub client refuses a `HELLO_OK` whose `hub_incarnation` is 0
  with `HubError::ZeroIncarnation` and retries, before checking the proof;
  `client_refuses_a_hello_ok_whose_hub_incarnation_is_zero` was seen failing first.
- [11-19-2026] (16:19:36) M6 slice: the NATS backend. Built `nats.rs` (`NatsBackend`, its event
  log and the request error mapping), the `nats` Cargo feature (on by default), `async-nats` 0.52.0
  and `futures-util` in the workspace (`tokio-util` was already there), the `Nats` variants of
  `BackendConfig`, `BackendError`, `RawSubscription` and `Backend`, `NatsConfig`, the `nats`
  metrics label and the NATS conformance factory. The config and error mapping tests and the
  NATS rules were seen failing on `todo!()` first; `a_misspelled_nats_key_is_refused_at_load`
  passed from the start, since `deny_unknown_fields` came with the stub's struct.
  - The reduced `async-nats` feature set (`ring`, `nuid`, `nkeys`) compiles, and no-responders
    works without the `server_2_*` features (S6 green).
  - Run against `nats:2.15` (server 2.15.3) in Docker with `OPEN_SHEN_TEST_NATS_URL`: S1 to S10
    in `conformance.rs` and S11 in `nats.rs` all green, then 60 more runs of the NATS rules, four
    processes at a time on one server, all green.
  - Deviations:
    - `NatsBackend::connect` returns `BrokerError`, like `HubClient::connect`; a credentials file
      that fails to load is `BrokerError::Connect`, since `BackendError` has no io variant.
    - `NatsConfig` refuses at load an empty `urls`, `token` together with `credentials_file`, and
      unknown keys; its `Debug` prints `token`, and the user info of each URL, as `<redacted>`.
    - `RawSubscription` is `Nats(Subscriber)` or `Channel(ChannelSubscription)`. A NATS message
      whose subject does not parse as a `Subject` is skipped with a `warn!`.
    - S11 on NATS is `s11_subscriptions_survive_a_reconnect` in `nats.rs`, which forces a
      reconnect with `Client::force_reconnect`; `conformance.rs` sees only the public API and
      cannot restart the server. The NATS rules there run in real time, each harness in a region
      of its own so parallel rules on one server never cross.
    - The rules follow each `subscribe` and `serve` with a request to an unserved subject
      (`settle`): NATS and the hub return from subscribe before the server holds the
      subscription, so another connection's publish could overtake it. Seen as flakes of S2, S3
      and S8 on NATS before it.
    - `close` is `drain`, then a wait for `Event::Closed` bounded by `request_timeout_ms`, since
      the library sends that event with `try_send` and a drain stalls while it reconnects. A
      connect that times out leaves the library's own retry task running; the bootstrap exits on
      that error.
    - A NATS request that gets no reply (a stuck responder, a request a full service subscription
      dropped, a `Responder` dropped unanswered) leaves one entry in async-nats's shared reply
      inbox for the life of the connection; the library removes an entry only when its reply
      arrives. The hub's `ClientCore` removes its pending entry on every exit. A per-request
      inbox would close this at a SUB and UNSUB per request; not built.
    - The bootstrap's standalone check refuses only `in_process`, so a `nats` config passes it.
  - Not built: the facade's `nats` feature (022 lists `nats = ["open-shen-transport/nats"]` in
    `full`). Every binary already gets NATS through the workspace dependency's default features;
    turning it off is 022's.
  - Gate passed on the whole workspace (`fmt --check`, `clippy -D warnings`, `test` with the 7.2
    pack and the NATS server), and `clippy -D warnings` on this crate without default features.
- [11-19-2026] (16:40:18) NATS review fixes: `close` waits for `Event::Closed` up to
  `request_timeout_ms` (`close_sends_what_was_published_before_it`, run against `nats:2.15`, was
  seen failing first); publish and reply map the library's `MaxPayloadExceeded` to
  `PayloadTooLarge`; printed URLs hide their credentials; the bootstrap's log filter starts with
  `async_nats=warn`; the reply inbox leak and the best-effort NATS event counts are recorded above.
- [11-19-2026] (16:51:31) Second review fixes: the `async_nats=warn` cap is left off a filter
  already at `warn` or quieter; `close_sends_what_was_published_before_it` also fails when `close`
  sits out its limit (seen failing with the `Closed` watch disconnected); the best-effort note sits
  below the Metrics table.
