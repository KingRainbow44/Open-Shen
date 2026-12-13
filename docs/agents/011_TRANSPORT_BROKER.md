# Human - Transport Broker

"The message broker abstraction"

"In-process too"

"Protobuf, own schema"

"Custom library for everything"

"Multi-region by design"

- Registering sdk and dispatch with node: "Register so we have a centralized list, but they should
  only be accessible through queue groups (distributed system)."

---

# Agent - Transport Broker

## Scope

Builds the backend-independent half of `crates/open-shen-transport`: server identity types,
the subject grammar, the message envelope, the `Broker` handle with publish, subscribe, queue
groups and request/reply, typed subject constants over `open-shen-protobuf` messages, the error
enum, and the initial subject catalogue for every server pair.

Left to other plans:

- `012_TRANSPORT_BACKENDS`: the NATS, socket hub and in-process backends, `BrokerConfig`, and the
  conformance suite every backend passes.
- `013_TRANSPORT_TUNNEL`: the gate to game tunnel, its negotiation subject and messages.
- `028_NODE`: registration, heartbeat and discovery behaviour, the node messages' fields, and the
  `presence` helper in this crate that every server runs, global ones once per region.
- `010_INTERNAL_MESSAGES`: where the internal `.proto` files live, how they are compiled and how
  they evolve. This plan names the messages; the owning plan of each subject defines its fields.

## Depends on

- `006_PROTOBUF_RUNTIME`: `open_shen_protobuf::Message` (`encode`, `encoded_len`, `merge`, and
  the provided `decode(&[u8]) -> Result<Self, DecodeError>`) and `open_shen_protobuf::DecodeError`.
  Every internal message implements `Message`, which is what the typed helpers bound on.
- `010_INTERNAL_MESSAGES`. Assumed: internal protos compiled by this crate's `build.rs` into a
  module `open_shen_transport::proto`, one file per service (`envelope.proto`, `node.proto`,
  `tunnel.proto`, `sdk.proto`, `gate.proto`, `dbgate.proto`, `game.proto`,
  `multi.proto`), plus 010's shared internal package for shapes several services use
  (`open-shen-common`, `open_shen/common.proto`), which this crate depends on. Field numbers of
  every internal message are pinned by 010's checked-in lock file and its test.
- `003_TYPES`. Assumed: `open_shen_types::Uid` (newtype over `u32`).
- `030_GAME_RUNTIME` and `022_SERVER_FACADE`: the `/metrics` endpoint every server exposes through
  the bootstrap, which exports what this crate records through the `metrics` facade.
- Crates (versions checked on crates.io 2026-11-16): `tokio` 1.54.1, `bytes` 1.12.1,
  `thiserror` 2.0.21, `tracing` 0.1.44, `rand` 0.10.4, `serde` 1.0.229, `metrics` 0.24.6.

## Design

### Module layout

```
crates/open-shen-transport/
  Cargo.toml          features: default = ["nats"]; nats = ["dep:async-nats"] (012)
  build.rs            compiles proto/*.proto (010)
  proto/              internal schemas (010 decides layout)
  src/lib.rs          re-exports; no logic
  src/identity.rs     Region, Scope, ServiceKind, ServerId, Incarnation, Identity
  src/subject.rs      Subject, SubjectError, QueueGroup, Delivery, ReplyTo
  src/envelope.rs     Envelope header codec, Context, TraceId, ReplyStatus
  src/typed.rs        Rpc, InstanceRpc, KindRpc, Topic, InstanceTopic, Route, TopicRoute
  src/broker.rs       Broker, Backend enum, publish/request/subscribe/serve
  src/incoming.rs     Subscription, Service, Request, Message metadata
  src/catalogue.rs    every subject constant, one `pub mod` per service
  src/error.rs        BrokerError
  src/metrics.rs      metric names and the record helpers broker.rs and the backends call
  src/multi.rs        Partition, PartitionMap (036)
  src/presence.rs     registration and heartbeat client (028)
  src/config.rs, router.rs, in_process.rs, hub/, nats.rs   (012)
  src/tunnel/                                              (013)
```

### Identity

```rust
/// Lowercase token naming a region; `global` is reserved for sdk and dispatch.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Region(Arc<str>);

impl Region {
    pub fn new(name: &str) -> Result<Self, SubjectError>;
    pub fn as_str(&self) -> &str;
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Scope {
    Global,
    Region(Region),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum ServiceKind {
    Sdk = 1,
    Dispatch = 2,
    Gate = 3,
    Node = 4,
    Game = 5,
    Dbgate = 6,
    Multi = 7,
    Admin = 8,
}

impl ServiceKind {
    pub const ALL: [Self; 8] = [/* in discriminant order */];
    pub const fn label(self) -> &'static str; // "sdk", "dispatch", ..., "admin"
    pub const fn is_global(self) -> bool;     // true for Sdk and Dispatch only
    pub fn from_label(label: &str) -> Option<Self>;
    pub fn from_u8(value: u8) -> Option<Self>;
}

/// Unique per (scope, kind); taken from config `server.id`, never 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ServerId(NonZeroU32);

/// New per process start, so a restart under the same `ServerId` is told apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Incarnation(NonZeroU64);

impl Incarnation {
    pub fn random() -> Self;                      // start ms << 20 | 20 random bits, never 0
    pub const fn new(value: u64) -> Option<Self>; // None for 0, like ServerId::new
    pub const fn get(self) -> u64;
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Identity {
    pub scope: Scope,
    pub kind: ServiceKind,
    pub id: ServerId,
    pub incarnation: Incarnation,
}

impl Identity {
    /// Fails when `scope` is `Global` for a regional kind or a region for a global kind.
    pub fn new(scope: Scope, kind: ServiceKind, id: ServerId) -> Result<Self, IdentityError>;
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum IdentityError {
    #[error("{0:?} is global and takes no region")]
    GlobalKindInRegion(ServiceKind),
    #[error("{0:?} belongs to a region")]
    RegionalKindWithoutRegion(ServiceKind),
}
```

`Incarnation::new` builds one back from the wire, where 013, 025 and 028 carry it as `fixed64`; 0
is never an incarnation (human). The one exception is `ServerUnreachableNotify`, where 0 stands for
whichever incarnation node has registered (028); it is never turned into an `Incarnation`.

Incarnations are time-ordered (human): the process start time in Unix milliseconds fills the high
44 bits and 20 random bits fill the rest, so a later process has the higher incarnation and node
keeps it (028). 44 bits of milliseconds last until the year 2527; 20 random bits keep two starts
of one id in the same millisecond apart. A clock before 1970 gives start 0, and an all-zero value
becomes 1. The name `random` stays, since node's tests already call it.

`ServerId` comes from configuration (agent, accepted): stable, human-readable in logs, and set per
replica through `OPEN_SHEN__SERVER__ID` in Compose. The official server also used static app ids.
Node treats a second registration under a live id as a restart of that server (see `028_NODE`).

### Subject grammar

```
subject    = scope "." service [ "." server-id | "." partition ] "." operation
scope      = "global" | region
region     = token                      ; any token except "global"
service    = "sdk" | "dispatch" | "gate" | "node" | "game" | "dbgate" | "multi" | "admin"
server-id  = nonzero decimal u32, no leading zeros
partition  = "p" decimal u16, no leading zeros ; "p0", "p12"; multi only
operation  = word *3( "." word )        ; 1 to 4 words
word       = lower *( lower | digit | "_" )
token      = lower *( lower | digit | "_" ), at most 32 bytes
```

Rules:

- `scope` is `global` exactly when the service is `sdk` or `dispatch`.
- Global services have no instance subjects: `sdk` and `dispatch` are reached only through their
  queue groups, so `Subject::instance` and `parse` refuse a server id under `global`.
- An operation word starts with a letter, so the third token decides the form: digits mean an
  instance subject, `p` followed only by digits a partition subject, any other word an
  any-instance subject. No operation's first word may have the partition shape.
- Only `multi` has partition subjects (036 owns the partition rule). The catalogue writes the
  token as `{part}`, rendered `p<n>`: `R.multi.{part}.mail.send` for partition 0 is
  `dev.multi.p0.mail.send`. Partition 0 is valid, unlike server id 0, and a multi instance's
  ping stays the instance form `R.multi.{id}.server.ping`, so the two never collide.
- At most 128 bytes in total. No wildcards (`*`, `>`) anywhere (agent): every subscription is to
  an exact subject, which keeps the hub and in-process routers to one hash lookup.
- Reply inboxes are not subjects. They are opaque `ReplyTo` values owned by the backend
  (`_INBOX.` prefix, rejected by `Subject::parse`).

```rust
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Subject(Arc<str>);

impl Subject {
    pub fn any(scope: &Scope, kind: ServiceKind, operation: &str) -> Result<Self, SubjectError>;
    pub fn instance(
        scope: &Scope,
        kind: ServiceKind,
        server: ServerId,
        operation: &str,
    ) -> Result<Self, SubjectError>;
    /// `ServiceKind::Multi` only; any other kind is `SubjectError::NotPartitioned`.
    pub fn partition(
        scope: &Scope,
        kind: ServiceKind,
        partition: u16,
        operation: &str,
    ) -> Result<Self, SubjectError>;
    pub fn parse(text: &str) -> Result<Self, SubjectError>;
    pub fn as_str(&self) -> &str;
    pub fn parts(&self) -> SubjectParts<'_>;
}

pub struct SubjectParts<'a> {
    pub scope: &'a str,
    pub kind: ServiceKind,
    pub server: Option<ServerId>,
    pub partition: Option<u16>,
    pub operation: &'a str,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum SubjectError {
    #[error("subject is empty")]
    Empty,
    #[error("subject is {0} bytes, over the 128 byte limit")]
    TooLong(usize),
    #[error("token {0:?} is not lowercase ascii, digits and underscores")]
    BadToken(String),
    #[error("unknown service {0:?}")]
    UnknownService(String),
    #[error("{kind:?} must use scope {expected}")]
    WrongScope { kind: ServiceKind, expected: &'static str },
    #[error("operation needs 1 to 4 words, got {0}")]
    OperationLength(usize),
    #[error("server id {0:?} is not a nonzero u32")]
    BadServerId(String),
    #[error("region name `global` is reserved")]
    ReservedRegion,
    #[error("{0:?} is global and has no instance subjects")]
    InstanceOfGlobal(ServiceKind),
    #[error("{0:?} has no partition subjects")]
    NotPartitioned(ServiceKind),
    #[error("partition {0:?} is not p followed by a u16")]
    BadPartition(String),
}

/// A token; `QueueGroup::service(kind)` is the default group, named after the service.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct QueueGroup(Arc<str>);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Delivery {
    Fanout,
    Queue(QueueGroup),
}
```

### Envelope

Every payload on every backend is `envelope header + body`, built by `broker.rs` and never by a
backend, so all three transports carry identical bytes (agent).

```
offset  size  field
0       2     header_len      u16 big-endian, length of the Envelope message
2       n     Envelope        protobuf (fields below), at most 4096 bytes
2+n     rest  body            the request, reply or notify message, protobuf
```

The body is not a field of the envelope so a receiver slices it out of the `Bytes` without a copy;
player blobs reach several MiB.

`REPLY_STATUS_OK` keeps value 0, a documented exception to 010's rule that value 0 is
`<ENUM>_NONE` (human): every message that is not a failed reply carries it.

```proto
// envelope.proto
enum ReplyStatus {
  REPLY_STATUS_OK = 0;          // every non-reply message carries it, so 0 is OK, not _NONE
  REPLY_STATUS_BAD_REQUEST = 1; // body failed to decode or failed validation
  REPLY_STATUS_INTERNAL = 2;    // handler error
  REPLY_STATUS_UNAVAILABLE = 3; // handler is shutting down or overloaded
}
message Envelope {
  uint32 sender_kind = 1;          // ServiceKind discriminant
  uint32 sender_id = 2;            // ServerId
  fixed64 sender_incarnation = 3;
  string sender_region = 4;        // empty for global senders
  fixed64 trace_id = 5;            // 0 = none
  uint32 uid = 6;                  // 0 = not about one player
  ReplyStatus status = 7;
  string error = 8;                // set with status != OK, at most 1024 bytes
}
```

```rust
/// Correlates log lines across servers; carried as a span field, never used for routing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TraceId(NonZeroU64);

#[derive(Clone, Debug, Default)]
pub struct Context {
    pub trace: Option<TraceId>,
    pub uid: Option<Uid>,
}

impl Context {
    pub fn new_trace() -> Self;              // fresh random TraceId, no uid
    pub fn for_player(uid: Uid) -> Self;     // fresh TraceId with uid
    pub fn with_uid(&self, uid: Uid) -> Self;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sender {
    pub scope: Scope,
    pub kind: ServiceKind,
    pub id: ServerId,
    pub incarnation: Incarnation,
}

pub(crate) struct Header {
    pub sender: Sender,
    pub context: Context,
    pub status: ReplyStatus,
    pub error: String,
}

pub(crate) fn encode_payload<M: Message>(header: &Header, body: &M) -> Bytes;
pub(crate) fn decode_header(payload: &Bytes) -> Result<(Header, Bytes), EnvelopeError>;
```

`decode_header` refuses a sender whose kind, id, incarnation or region is invalid: an unknown
kind, an id or incarnation of 0 (human), a bad region token, or a region that contradicts the kind.

Trace ids are a bare `u64` for log correlation, not W3C trace context (agent, accepted); adopting
OpenTelemetry later changes the envelope.

A handler that receives a message with a trace id enters `info_span!("rpc", trace = %trace)`
(plus `uid` when set) and passes the same `Context` on every message it sends in response, so one
login reads as one trace across gate, node, dbgate and game. `Context::span` builds that span,
leaving an unset field empty, and each server's handler loop instruments its handling with it
(agent). Gate's `session` span carries the session's trace too, and node's liveness probe and the
`DOWN` it may cause go out on the unreachable report's trace, without its uid (agent). The game
joins the gate's trace (human: "the tunnel frame header carries the gate session's trace id"),
carried by the `SessionOpen` frame's `TRACE_ID` header flag (013, human):
its `login` span, sdk account check, node commit, dbgate load and a failed login's abort carry
the gate session's trace with the player's uid, and a session open without one starts one trace
for the whole login. A kick's leave, status publish and save keep per-player contexts (human:
keep). The offline op list at login (every page) and a failed login's status publish carry the
login's trace too; a list after a push and every other status publish keep a fresh
`Context::for_player`.

### Typed subjects

```rust
pub struct Rpc<Q, R> {
    kind: ServiceKind,
    operation: &'static str,
    _types: PhantomData<fn(Q) -> R>,
}
pub struct InstanceRpc<Q, R> { /* same fields */ }
/// An instance rpc every regional kind serves; the kind is given per call.
pub struct KindRpc<Q, R> { operation: &'static str, _types: PhantomData<fn(Q) -> R> }
pub struct PartitionRpc<Q, R> { /* same fields */ }
pub struct Topic<M> { kind: ServiceKind, operation: &'static str, _types: PhantomData<fn(M)> }
pub struct InstanceTopic<M> { /* same fields */ }
pub struct PartitionTopic<M> { /* same fields */ }

/// A subject bound to its message types; only `Broker` methods consume it.
pub struct Route<Q, R> { subject: Subject, _types: PhantomData<fn(Q) -> R> }
pub struct TopicRoute<M> { subject: Subject, _types: PhantomData<fn(M)> }

impl<Q: Message, R: Message> Rpc<Q, R> {
    pub const fn new(kind: ServiceKind, operation: &'static str) -> Self;
    /// Global kinds ignore the region; a regional kind with `Scope::Global` is an error.
    pub fn to(&self, scope: &Scope) -> Result<Route<Q, R>, SubjectError>;
}
impl<Q: Message, R: Message> InstanceRpc<Q, R> {
    pub fn to(&self, scope: &Scope, server: ServerId) -> Result<Route<Q, R>, SubjectError>;
}
impl<Q: Message, R: Message> KindRpc<Q, R> {
    pub const fn new(operation: &'static str) -> Self;
    pub fn to(&self, scope: &Scope, kind: ServiceKind, server: ServerId)
        -> Result<Route<Q, R>, SubjectError>;
}
impl<Q: Message, R: Message> PartitionRpc<Q, R> {
    pub fn to(&self, scope: &Scope, partition: u16) -> Result<Route<Q, R>, SubjectError>;
}
// Topic, InstanceTopic and PartitionTopic mirror these and produce TopicRoute<M>.
```

`Broker::route` and friends are shorthands that pass the broker's own scope, which is what almost
every call wants:

```rust
impl Broker {
    pub fn route<Q: Message, R: Message>(&self, rpc: &Rpc<Q, R>) -> Route<Q, R>;
    pub fn route_to<Q: Message, R: Message>(&self, rpc: &InstanceRpc<Q, R>, server: ServerId)
        -> Route<Q, R>;
    pub fn topic<M: Message>(&self, topic: &Topic<M>) -> TopicRoute<M>;
    pub fn topic_to<M: Message>(&self, topic: &InstanceTopic<M>, server: ServerId)
        -> TopicRoute<M>;
    pub fn route_part<Q: Message, R: Message>(&self, rpc: &PartitionRpc<Q, R>, partition: u16)
        -> Route<Q, R>;
    pub fn topic_part<M: Message>(&self, topic: &PartitionTopic<M>, partition: u16)
        -> TopicRoute<M>;
}
```

The partition is a plain `u16` here; `open_shen_transport::multi::{Partition, PartitionMap}`
(`src/multi.rs`, specified by 036) chooses it. These six
`expect` on the `SubjectError`, since catalogue operations are validated by a unit test
and the broker's scope is validated by `Identity::new`. Cross-region callers (admin acting on
another region) use `Rpc::to` with an explicit scope.

### Broker

Three transports exist, so a common interface is legal under `rust.md`. It is an enum, not a trait
(agent):

- The set is closed and named by the human; nobody adds a fourth at runtime.
- `async fn` in a trait is not dyn-compatible; a `dyn` broker would box a future on every publish.
- A generic `Broker<T: Transport>` would spread a type parameter into every server type and the
  facade builder for no gain.
- An enum is one `match` per call and lets the `nats` Cargo feature remove a variant.

```rust
#[derive(Clone)]
pub struct Broker {
    backend: Backend,                 // each variant is a cheap clone of an Arc'd client
    identity: Arc<Identity>,
    request_timeout: Duration,        // config `broker.request_timeout_ms`, default 5 s
}

#[derive(Clone)]
enum Backend {
    #[cfg(feature = "nats")]
    Nats(nats::NatsBackend),
    Hub(hub::HubClient),
    InProcess(in_process::InProcessClient),
}

impl Broker {
    pub async fn connect(config: &BrokerConfig, identity: Identity) -> Result<Self, BrokerError>;
    pub fn in_process(bus: &InProcessBus, identity: Identity, config: &BrokerConfig) -> Self;
    pub fn identity(&self) -> &Identity;
    pub fn scope(&self) -> &Scope;

    pub async fn publish<M: Message>(
        &self,
        route: &TopicRoute<M>,
        message: &M,
        context: &Context,
    ) -> Result<(), BrokerError>;

    pub async fn request<Q: Message, R: Message>(
        &self,
        route: &Route<Q, R>,
        request: &Q,
        context: &Context,
    ) -> Result<R, BrokerError>;

    pub async fn request_with_timeout<Q: Message, R: Message>(
        &self,
        route: &Route<Q, R>,
        request: &Q,
        context: &Context,
        timeout: Duration,
    ) -> Result<R, BrokerError>;

    pub async fn subscribe<M: Message>(
        &self,
        route: &TopicRoute<M>,
        delivery: Delivery,
    ) -> Result<Subscription<M>, BrokerError>;

    pub async fn serve<Q: Message, R: Message>(
        &self,
        route: &Route<Q, R>,
        delivery: Delivery,
    ) -> Result<Service<Q, R>, BrokerError>;

    /// Answers `<region>.<kind>.<id>.server.ping`; node probes it before declaring a server dead.
    /// Regional servers only: a global kind has no instance subject, so this fails for it.
    pub async fn serve_ping(&self, shutdown: CancellationToken)
        -> Result<JoinHandle<()>, BrokerError>;

    /// Unsubscribes everything, flushes pending publishes, then closes the connection.
    pub async fn close(self) -> Result<(), BrokerError>;
}
```

### Ping

`R.<kind>.{id}.server.ping` is one constant, `server::PING: KindRpc<PingReq, PingRsp>`, that
takes the kind per call (human). Its messages live in 010's common package with the two fields
the human gave, so `PingRsp` carries no `retcode`, an exception noted in 010 (human):

```proto
// open_shen/common.proto
message PingReq {}
message PingRsp {
  fixed64 incarnation = 1;  // the answering server's Incarnation
  uint64 uptime = 2;        // milliseconds since the process started (human)
}
```

`serve_ping` serves `PING` on the broker's own scope, kind and id with `Delivery::Fanout`,
answers every request with its incarnation and `uptime`, and ends when `shutdown` is cancelled.
The start instant is process-wide, fixed by the first `Broker` the process builds, so the
all-in-one's brokers all report one uptime (agent).
A global kind has no instance subject, so `serve_ping` returns `BrokerError::Subject` for it.
Global servers answer no broker ping (human): sdk and dispatch serve HTTP `GET /healthz` instead
(023, 025), and 022's `run` skips `serve_ping` for them.

The hub handshake refuses a `HELLO_OK` whose `hub_incarnation` is 0 with
`HubError::ZeroIncarnation`, like the envelope's sender incarnation (human; the frame is 012's).

Backend contract, implemented by every `Backend` variant in `012_TRANSPORT_BACKENDS`:

```rust
impl Backend {
    async fn publish(&self, subject: &Subject, payload: Bytes) -> Result<(), BackendError>;
    async fn request(&self, subject: &Subject, payload: Bytes, timeout: Duration)
        -> Result<Bytes, BackendError>;
    async fn subscribe(&self, subject: &Subject, delivery: &Delivery)
        -> Result<RawSubscription, BackendError>;
    async fn reply(&self, to: &ReplyTo, payload: Bytes) -> Result<(), BackendError>;
    fn max_payload(&self) -> usize;
    async fn close(&self);
}

pub(crate) struct RawMessage {
    pub subject: Subject,
    pub reply: Option<ReplyTo>,
    pub payload: Bytes,
}
```

The 5 s default timeout is Starlight's value (agent, accepted). The payload cap is 10 MiB on every
backend, raised from 8 MiB so a full `LoadPlayerRsp` at 029's largest `block_page` of 30 fits
(human: raise the cap rather than lower the page; 029 has the arithmetic). The NATS server's
`max_payload` is raised to match in Compose (038's `nats.conf` sets `10MB`).
nats-server warns at startup when `max_payload` is above 8 MB; the human's choice accepts that.
Hub and in-process use the same cap, so a save that fits one fits all. It is one cap for every
route, not a per-route limit in the catalogue (agent): NATS enforces `max_payload` per server and the hub per connection, so a per-route limit
could only be stricter than the backend's cap, never looser, and would still need this raise.

`request` algorithm, in `broker.rs`:

1. Build the header from `identity` and `context`, encode `header + body`.
2. If the payload exceeds `backend.max_payload()`, fail with `PayloadTooLarge` without sending.
3. `backend.request(subject, payload, timeout)`. `NoResponders` and `Timeout` map one to one.
4. Decode the reply header. `status != Ok` becomes `BrokerError::Remote` carrying status and text.
5. Decode the body as `R`; failure is `BrokerError::Decode` naming the subject.

### Receiving

```rust
pub struct Subscription<M> { raw: RawSubscription, subject: Subject, _m: PhantomData<fn() -> M> }

impl<M: Message> Subscription<M> {
    /// Skips bodies that fail to decode, with a power-of-two throttled warn naming the subject.
    pub async fn next(&mut self) -> Option<Incoming<M>>;
}

pub struct Incoming<M> {
    pub message: M,
    pub sender: Sender,
    pub context: Context,
}

pub struct Service<Q, R> { raw: RawSubscription, backend: Backend, identity: Arc<Identity>, .. }

impl<Q: Message, R: Message> Service<Q, R> {
    /// Answers undecodable requests with BAD_REQUEST itself and keeps waiting.
    pub async fn next(&mut self) -> Option<Request<Q, R>>;
}

pub struct Request<Q, R> {
    pub message: Q,
    pub sender: Sender,
    pub context: Context,
    responder: Responder<R>,
}

impl<Q, R: Message> Request<Q, R> {
    pub fn into_parts(self) -> (Q, Sender, Context, Responder<R>);
    pub async fn reply(self, response: &R) -> Result<(), BrokerError>;
    pub async fn fail(self, status: FailStatus, error: &str) -> Result<(), BrokerError>;
}

/// Replies at most once; dropping it unanswered logs a warn and the caller times out.
pub struct Responder<R> {
    backend: Backend,
    to: Option<ReplyTo>,
    header: Header,
    _r: PhantomData<fn(R)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailStatus {
    BadRequest,
    Internal,
    Unavailable,
    Unknown(i32),   // a reply status this build does not know (human)
}
```

`FailStatus::from_reply` maps every status this build does not name to `Unknown` with its raw
value, and `fail(Unknown(n))` sends status `n` unchanged, except 0, which would read as OK and
goes out as `INTERNAL` (agent).

`fail` is for the broker-level statuses above. A handler's business failure is an OK reply whose
body carries the retcode (010's `retcode = 1`); a response message that needs text carries it in
a `string reason` field, never in the envelope's error text (human).

A request published without a reply inbox (a plain `publish` onto an rpc subject) is answered by
nobody; `Service::next` hands it out with a `Responder` whose `to` is `None`, and `reply` on it is
a no-op logged at `debug!`.

Dropping a `Subscription` or `Service` unsubscribes. After drop, no further message is delivered
to it; the backend may still route to it briefly, and those messages are discarded.

### Delivery semantics

Every backend gives these, proven by the conformance suite in `012_TRANSPORT_BACKENDS`:

| Id | Rule |
|----|------|
| S1 | Publishing to a subject nobody subscribes to succeeds and the message is gone. |
| S2 | Every `Fanout` subscription on the exact subject receives one copy. |
| S3 | Each distinct queue group on the subject receives one copy, given to one member. |
| S4 | Messages one `Broker` publishes on one subject reach each subscription in publish order. |
| S5 | A request resolves with the first reply; later replies are discarded. |
| S6 | A request to a subject with no subscription fails with `NoResponders` before its timeout. |
| S7 | A request with a silent responder fails with `Timeout` once the timeout elapses. |
| S8 | A full subscription buffer drops the message for that subscription only, with a warn. |
| S9 | A payload over the backend limit fails at the sender with `PayloadTooLarge`. |
| S10 | A `Broker` receives its own publications when it is subscribed (no echo suppression). |
| S11 | After a backend reconnect every live subscription receives again without caller action. |

No ordering exists across subjects or across publishers. A server that needs ordering between two
operations sends them on one subject, or awaits the first reply before sending the second.

### Errors

```rust
#[derive(Debug, thiserror::Error)]
pub enum BrokerError {
    #[error("no responders on {subject}")]
    NoResponders { subject: Subject },
    #[error("request on {subject} timed out after {timeout:?}")]
    Timeout { subject: Subject, timeout: Duration },
    #[error("{subject} answered {status:?}: {error}")]
    Remote { subject: Subject, status: FailStatus, error: String },
    #[error("decode on {subject}: {source}")]
    Decode { subject: Subject, #[source] source: DecodeError },
    #[error("envelope on {subject}: {source}")]
    Envelope { subject: Subject, #[source] source: EnvelopeError },
    #[error("payload of {size} bytes on {subject} exceeds the {limit} byte limit")]
    PayloadTooLarge { subject: Subject, size: usize, limit: usize },
    #[error("subject: {0}")]
    Subject(#[from] SubjectError),
    #[error("broker is closed")]
    Closed,
    #[error("in-process broker requested without a bus")]
    InProcessNeedsBus,
    #[error("connect: {0}")]
    Connect(String),
    #[error("backend: {0}")]
    Backend(#[from] BackendError),
}

#[derive(Debug, thiserror::Error)]
pub enum EnvelopeError {
    #[error("payload shorter than its header length")]
    Truncated,
    #[error("header of {0} bytes exceeds 4096")]
    HeaderTooLarge(usize),
    #[error("header: {0}")]
    Decode(#[from] DecodeError),
    #[error("unknown sender kind {0}")]
    UnknownKind(u32),
    #[error("sender id is 0")]
    ZeroSender,
    #[error("sender incarnation is 0")]
    ZeroIncarnation,
}
```

`BackendError` is one enum defined in `012_TRANSPORT_BACKENDS`; its NATS variants sit behind
`#[cfg(feature = "nats")]`.

### Metrics

Recorded in `broker.rs` and `incoming.rs` through the `metrics` facade; the bootstrap's
`/metrics` endpoint exports them (030, 022). Labels are the subject's `service` and `operation`,
never the server id, so the label set stays bounded.

| Name | Kind | Labels | Counts |
|---|---|---|---|
| `broker_sent_total` | counter | service, operation | publishes and requests sent |
| `broker_received_total` | counter | service, operation | messages and requests handed to a handler |
| `broker_request_failures_total` | counter | service, operation, reason | `no_responders`, `timeout`, `remote`, `decode`, `too_large` |
| `broker_undecodable_total` | counter | service, operation | bodies skipped or answered `BAD_REQUEST` |
| `broker_request_seconds` | histogram | service, operation | request to reply, successful requests only |

### Discovery and heartbeat

Every regional server (gate, game, dbgate, multi, admin) registers with its region's
node at start and heartbeats every `broker.heartbeat_interval_ms` (5000), through the
`presence` helper specified in `028_NODE`.

`sdk` and `dispatch` register too, so node's list is the one place an operator sees every
server, but only for listing. Each global server runs one presence client per region it serves
(dispatch: its configured regions; sdk: `sdk.regions`), sending
`R.node.server.register` and `R.node.server.heartbeat` with its `Scope::Global` identity in the
envelope. Nothing ever addresses a global server by instance: there is no `G.<kind>.{id}`
subject, every global subject is served by the queue group named after the service, and node
never probes a global server with `server.ping`; its entry goes down on a missed heartbeat or on
`server.unregister` only.

Discovery is a request: `<region>.node.server.list`. Liveness changes are a fan-out topic node
publishes: `<region>.node.server.changed`.

### Subject catalogue

`R` is `<region>`, `G` is `global`, `{id}` an instance, `{part}` a multi partition (rendered
`p<n>`; `(0)` after a message marks rows always sent to partition 0). Delivery `Q` is the queue
group named after the serving service, `F` fan-out. For an rpc the message column names the
request; the reply is the same name with `Rsp` in place of `Req`. Fields belong to the plan in
the last column. A plan that adds, renames or removes an entry updates this table and
`catalogue.rs` in the same change.

```
subject                        kind   del  caller -> server       message                  plan
G.sdk.token.verify             rpc    Q    gate -> sdk            VerifyTokenReq           023
G.sdk.account.get              rpc    Q    game,admin -> sdk      GetAccountReq            023
G.sdk.account.get_many         rpc    Q    game -> sdk            GetAccountsReq           095
G.sdk.account.create           rpc    Q    admin -> sdk           CreateAccountReq         035
G.sdk.account.set_permissions  rpc    Q    game,admin -> sdk      SetPermissionsReq        035
G.sdk.account.replace_permissions rpc Q    game,admin -> sdk      ReplacePermissionsReq    023
G.sdk.account.ban              rpc    Q    admin -> sdk           BanAccountReq            023
G.sdk.account.unban            rpc    Q    admin -> sdk           AccountIdReq             023
G.sdk.account.delete           rpc    Q    admin -> sdk           AccountIdReq             023
G.sdk.account.reactivate       rpc    Q    admin -> sdk           AccountIdReq             023
G.sdk.account.changed          topic  F    sdk -> gate,game       AccountChangedNotify     023
G.sdk.authkey.issue            rpc    Q    game -> sdk            IssueAuthkeyReq          023
G.sdk.authkey.verify           rpc    Q    game,sdk -> sdk        VerifyAuthkeyReq         023
G.sdk.setting.list             rpc    Q    dispatch,game,admin -> sdk ListSettingsReq      023
G.sdk.setting.put              rpc    Q    game,admin -> sdk      PutSettingReq            023
G.sdk.setting.changed          topic  F    sdk -> dispatch,game   SettingChangedNotify     023
G.sdk.audit.append             rpc    Q    admin,game -> sdk      AppendAuditReq           023
G.sdk.audit.list               rpc    Q    admin -> sdk           ListAuditReq             023
G.dispatch.gate.heartbeat      topic  F    retired                none (removed)           025

R.node.server.register         rpc    Q    any -> node            RegisterServerReq        028
R.node.server.heartbeat        rpc    Q    any -> node            ServerHeartbeatReq       028
R.node.server.unregister       topic  Q    any -> node            UnregisterServerNotify   028
R.node.server.list             rpc    Q    any -> node            ListServersReq           028
R.node.server.unreachable      topic  Q    gate,game -> node      ServerUnreachableNotify  028
R.node.server.changed          topic  F    node -> any            ServerChangedNotify      028
R.node.started                 topic  F    node -> any            NodeStartedNotify        028
R.node.resync                  topic  F    node -> game           NodeResyncNotify         095
R.node.sdk.back                topic  F    node -> game           SdkBackNotify            095
R.node.login.begin             rpc    Q    gate -> node           LoginBeginReq            028
R.node.login.commit            rpc    Q    game -> node           LoginCommitReq           028
R.node.login.abort             topic  Q    gate,game -> node      LoginAbortNotify         028
R.node.player.status           topic  Q    game -> node           PlayerStatusNotify       028
R.node.player.reannounce       rpc    Q    game -> node           ReannounceReq            028
R.node.player.locate           rpc    Q    any -> node            LocatePlayersReq         028
R.node.player.kick             rpc    Q    admin,game -> node     KickPlayerReq            028
R.node.player.count            rpc    Q    admin -> node          OnlineCountReq           028
R.node.player.hold             rpc    Q    admin,dbgate -> node   HoldLoginsReq            028
R.node.home.claim              rpc    Q    game -> node           ClaimHomeReq             028
R.node.home.release            topic  Q    game -> node           ReleaseHomeNotify        028
R.node.home.locate             rpc    Q    game -> node           LocateHomeReq            028
R.node.commands.list           rpc    Q    game -> node           ListCommandsReq          028
R.node.command.servers         rpc    Q    admin -> node          CommandServersReq        028

R.<kind>.{id}.server.ping      rpc    F    node -> regional       PingReq                  011
R.gate.{id}.proto.remap        rpc    F    admin -> gate          ProtoRemapReq            026
R.gate.{id}.proto.clear_remaps rpc    F    admin -> gate          ProtoClearRemapsReq      026
R.gate.{id}.proto.load_schema  rpc    F    admin -> gate          ProtoLoadSchemaReq       026
R.game.{id}.tunnel.open        rpc    F    gate -> game           TunnelOpenReq            013
R.game.{id}.home.drop          topic  F    node -> game           DropHomeNotify           028
R.game.{id}.player.kick        topic  F    node -> game           KickPlayerNotify         028
R.game.{id}.mp.apply           rpc    F    game -> game           MpApplyReq               033
R.game.{id}.mp.apply_result    topic  F    game -> game           MpApplyResultNotify      033
R.game.{id}.mp.match_join      rpc    F    game -> game           MpMatchJoinReq           033
R.game.{id}.home.enter         rpc    F    game -> game           HomeEnterReq             033
R.game.{id}.home.owner_facts   rpc    F    game -> game           HomeOwnerFactsReq        033
R.game.{id}.push.mail          topic  F    multi -> game          NewMailNotify            036
R.game.{id}.push.social        topic  F    multi -> game          SocialPushNotify         036
R.game.{id}.push.offline_op    topic  F    multi -> game          OfflineOpNotify          036
R.game.{id}.push.gcg           topic  F    multi -> game          GcgPushNotify            037
R.game.{id}.match.result       topic  F    multi -> game          MatchResultNotify        037
R.game.{id}.admin.command      rpc    F    admin -> game          AdminCommandReq          035
R.game.{id}.admin.run          rpc    F    admin -> game          RunCommandReq            035
R.game.server.announce         topic  F    admin -> game          ServerAnnounce           035
R.game.mail.global             topic  F    multi -> game          GlobalMailNotify         036
R.game.activity.changed        topic  F    multi -> game          ActivityChangedNotify    036

R.dbgate.player.uid            rpc    Q    gate -> dbgate         GetPlayerUidReq          029
R.dbgate.player.load           rpc    Q    game,admin -> dbgate   LoadPlayerReq            029
R.dbgate.player.save           rpc    Q    game -> dbgate         SavePlayerReq            029
R.dbgate.player.find           rpc    Q    admin -> dbgate        FindPlayerReq            029
R.dbgate.player.exists         rpc    Q    multi -> dbgate        UidReq                   029
R.dbgate.player.import.begin   rpc    Q    admin -> dbgate        ImportPlayerReq          029
R.dbgate.player.import.blocks  rpc    Q    admin -> dbgate        ImportBlocksReq          029
R.dbgate.player.import.commit  rpc    Q    admin -> dbgate        ImportPlayerReq          029
R.dbgate.player.ban            rpc    Q    admin -> dbgate        BanUidReq                029
R.dbgate.player.unban          rpc    Q    admin -> dbgate        UidReq                   029
R.dbgate.player.delete         rpc    Q    admin -> dbgate        UidReq                   029
R.dbgate.player.reactivate     rpc    Q    admin -> dbgate        UidReq                   029
R.dbgate.block.load            rpc    Q    game,admin -> dbgate   LoadBlocksReq            029
R.dbgate.block.save            rpc    Q    game -> dbgate         SaveBlocksReq            029
R.dbgate.home.load             rpc    Q    game -> dbgate         LoadHomeReq              029
R.dbgate.home.save             rpc    Q    game -> dbgate         SaveHomeReq              029
R.dbgate.offline_op.append     rpc    Q    multi,game -> dbgate   AppendOfflineOpReq       029
R.dbgate.offline_op.list       rpc    Q    game -> dbgate         ListOfflineOpsReq        029
R.dbgate.offline_op.trim       rpc    Q    game -> dbgate         TrimOfflineOpsReq        029
R.dbgate.offline_op.park       rpc    Q    game -> dbgate         ParkOfflineOpReq         015
R.dbgate.offline_op.dead.list  rpc    Q    admin -> dbgate        ListDeadOfflineOpsReq    015
R.dbgate.offline_op.dead.delete rpc   Q    admin -> dbgate        DeleteDeadOfflineOpReq   015
R.dbgate.multi.load            rpc    Q    multi -> dbgate        LoadMultiBlobsReq        036
R.dbgate.multi.save            rpc    Q    multi -> dbgate        SaveMultiBlobReq         036
R.dbgate.multi.create          rpc    Q    multi -> dbgate        SaveMultiBlobReq         095
R.dbgate.multi.delete          rpc    Q    multi -> dbgate        DeleteMultiBlobReq       036
R.dbgate.gacha.append          rpc    Q    game -> dbgate         AppendGachaRecordsReq    029
R.dbgate.gacha.list            rpc    Q    sdk -> dbgate          ListGachaRecordsReq      029

R.multi.{part}.<svc>.alive              rpc    Q  multi -> multi       ServiceAliveReq          036
R.multi.{part}.mail.list                rpc    Q  game -> multi        GetMailsReq              036
R.multi.{part}.mail.send                rpc    Q  game,admin -> multi  SendMailReq              036
R.multi.{part}.mail.update              rpc    Q  game -> multi        UpdateMailsReq           036
R.multi.{part}.mail.claim               rpc    Q  game -> multi        ClaimMailsReq            036
R.multi.{part}.mail.global.send         rpc    Q  admin -> multi       SendGlobalMailReq (0)    036
R.multi.{part}.mail.global.revoke       rpc    Q  admin -> multi       RevokeGlobalMailReq (0)  036
R.multi.mail.global.changed             topic  F  multi -> multi       GlobalMailChangedNotify  036
R.multi.{part}.social.friend.list       rpc    Q  game -> multi        GetFriendsReq            036
R.multi.{part}.social.friend.ask        rpc    Q  game -> multi        AskFriendReq             036
R.multi.{part}.social.friend.deal       rpc    Q  game -> multi        DealFriendReq            036
R.multi.{part}.social.friend.delete     rpc    Q  game,admin -> multi  DeleteFriendReq          036
R.multi.{part}.social.friend.remark     rpc    Q  game -> multi        SetFriendRemarkReq       036
R.multi.{part}.social.block.add         rpc    Q  game -> multi        AddBlacklistReq          036
R.multi.{part}.social.block.remove      rpc    Q  game -> multi        RemoveBlacklistReq       036
R.multi.{part}.social.peer.apply        rpc    Q  multi -> multi       PeerEditReq              036
R.multi.{part}.social.brief.get         rpc    Q  game -> multi        GetPlayerBriefsReq       036
R.multi.{part}.social.brief.peek        rpc    Q  multi,game -> multi  PeekBriefsReq            036
R.multi.{part}.social.brief.avatars     rpc    Q  game -> multi        GetShowAvatarsReq        036
R.multi.{part}.social.brief.update      topic  Q  game -> multi        UpdatePlayerBriefNotify  036
R.multi.{part}.social.chat.send         rpc    Q  game -> multi        SendPrivateChatReq       036
R.multi.{part}.social.chat.pull         rpc    Q  game -> multi        PullPrivateChatReq       036
R.multi.{part}.social.chat.recent       rpc    Q  game -> multi        PullRecentChatReq        036
R.multi.{part}.social.chat.read         topic  Q  game -> multi        ReadPrivateChatNotify    036
R.multi.{part}.offline_op.add           rpc    Q  game,admin -> multi  AddOfflineOpReq          036
R.multi.{part}.activity.global.get      rpc    Q  game -> multi        GetGlobalActivityReq (0) 036
R.multi.{part}.activity.calendar.set    rpc    Q  admin -> multi       SetCalendarEntriesReq (0) 036
R.multi.{part}.activity.calendar.remove rpc    Q  admin -> multi       RemoveCalendarEntriesReq (0) 036
R.multi.{part}.activity.data.get        rpc    Q  game -> multi        GetActivityDataReq (0)   036
R.multi.{part}.activity.data.update     rpc    Q  game -> multi        UpdateActivityDataReq (0) 036
R.multi.{part}.blueprint.publish        rpc    Q  game -> multi        PublishBlueprintReq (0)  036
R.multi.{part}.blueprint.lookup         rpc    Q  game -> multi        LookupBlueprintReq (0)   036
R.multi.{part}.blueprint.delete         rpc    Q  game -> multi        DeleteBlueprintReq (0)   036
R.multi.{part}.blueprint.update         rpc    Q  game -> multi        UpdateBlueprintReq (0)   036
R.multi.{part}.mp.status.update         topic  Q  game -> multi        UpdateMpStatusNotify (0) 037
R.multi.{part}.mp.status.remove         topic  Q  game -> multi        RemoveMpStatusNotify (0) 037
R.multi.{part}.mp.status.list           rpc    Q  game -> multi        GetMpStatusListReq (0)   037
R.multi.{part}.mp.status.get            rpc    Q  game -> multi        GetMpStatusReq (0)       037
R.multi.{part}.match.unit.add           rpc    Q  game -> multi        AddMatchUnitReq (0)      037
R.multi.{part}.match.unit.remove        rpc    Q  game -> multi        RemoveMatchUnitReq (0)   037
R.multi.{part}.match.unit.confirm       rpc    Q  game -> multi        ConfirmMatchReq (0)      037
R.multi.{part}.match.unit.member        topic  Q  game -> multi        MatchMemberNotify (0)    037
R.multi.{part}.match.unit.sync          rpc    Q  game -> multi        SyncMatchUnitReq (0)     037
R.multi.{part}.gcg.duel.create          rpc    Q  game -> multi        CreateGcgDuelReq         037
R.multi.{part}.gcg.duel.init            topic  Q  game -> multi        GcgInitFinishNotify      037
R.multi.{part}.gcg.duel.operate         topic  Q  game -> multi        GcgOperateNotify         037
R.multi.{part}.gcg.duel.ask             rpc    Q  game -> multi        GcgAskDuelReq            037
R.multi.{part}.gcg.duel.back            rpc    Q  game -> multi        GcgBackToDuelReq         037
R.multi.{part}.gcg.duel.give_up         rpc    Q  game -> multi        GcgGiveUpReq             037
R.multi.{part}.gcg.duel.gm              rpc    Q  game -> multi        GcgGmReq                 037
R.multi.{part}.gcg.duel.preview         topic  Q  game -> multi        GcgPreviewAskNotify      037
R.multi.{part}.gcg.pick.call            rpc    Q  game -> multi        GcgPickCallReq           037
```

Notes on the catalogue:

- `admin` serves only `ping` and its Presence registration (022, 035); everything else it calls
  (agent).
- `sdk` and `dispatch` appear in node's server list (see Discovery) but serve only `G.*`
  any-instance subjects.
- `AccountChangedNotify` carries `sdk_instance` and `sequence`: each sdk numbers its changes
  from 1 and every 5 s repeats the last number with no account, so a game that sees a gap
  rechecks its online accounts through `G.sdk.account.get_many` (095 phase 16).
- `R.multi.{part}.offline_op.add` and `R.dbgate.offline_op.append` are two hops of one path:
  senders ask multi, which appends through dbgate and pushes to the game (015).
- Pushes to one player (mail, social, match results) are sent by locating the player through
  `R.node.player.locate` and publishing to that game's instance subject. Node routes nothing.
- `dbgate` is a queue group, so two saves for one uid can land on different instances out of
  order; `029_DBGATE` rejects stale `data_version` saves, which makes that safe.
- `multi` services are partitioned, never a plain queue group over in-memory state, which a
  group of two would split. `{part}` is the partition (`open_shen_transport::multi::PartitionMap`,
  036): `of_uid` of the record's owner for player-keyed rows, the lower uid for friend
  operations and chat, 0 for the rows marked `(0)` (global mail, activity, blueprints, mp
  status, matching), `of_key(duel_id)` for a card game duel and `of_uid` of the first player for
  its create (037). Each partition is served by one multi instance, through the multi queue group
  on that partition's subjects.
- Kicks travel on the tunnel as a session close (013); the gate learns of account bans and
  deletes from `G.sdk.account.changed` (027). No subject addresses a gate's sessions directly.
- `catalogue.rs` declares each line as a constant in `pub mod sdk`, `dispatch`, `node`,
  `gate`, `game`, `dbgate`, `multi`, `server` (ping): for example
  `pub const LOGIN_BEGIN: Rpc<LoginBeginReq, LoginBeginRsp>` built with
  `Rpc::new(ServiceKind::Node, "login.begin")`. `server::PING` is the one `KindRpc`.
  A constant is added when its owning plan lands, not before; this table is the plan.

## Persistence

None.

## Events and intents

None. This crate is below the logic crates and is used only by `src/` servers.

## Packets

None. Client packets never travel on the broker.

## Data

None.

## Tests

Unit tests (`subject.rs`, `identity.rs`, `envelope.rs`, `typed.rs`, `catalogue.rs`):

- `any_instance_subject_formats_as_scope_service_operation`
- `instance_subject_formats_with_the_server_id_as_third_token`
- `parse_tells_instance_and_any_forms_apart_by_the_third_token`
- `partition_subjects_format_as_p_and_the_number_and_allow_partition_zero`
- `only_multi_has_partition_subjects`
- `an_operation_never_starts_with_a_partition_shaped_word` (the grammar refuses one before any
  catalogue constant can render it)
- `parse_rejects_wildcards_uppercase_and_empty_tokens`
- `parse_rejects_an_operation_word_that_starts_with_a_digit`
- `parse_rejects_subjects_longer_than_128_bytes`
- `parse_rejects_reply_inboxes`
- `sdk_and_dispatch_subjects_always_use_the_global_scope`
- `regional_service_with_the_global_scope_is_rejected`
- `region_named_global_is_reserved`
- `server_id_zero_is_rejected`
- `incarnation_zero_is_rejected`
- `service_kind_labels_and_discriminants_round_trip`
- `global_services_have_no_instance_subjects`
- `identity_rejects_a_scope_that_does_not_match_its_kind`
- `envelope_round_trips_with_every_field_set_and_with_none`
- `envelope_golden_bytes_match_the_documented_layout`
- `envelope_body_is_sliced_without_copying`
- `envelope_with_a_header_length_past_the_payload_is_truncated`
- `envelope_rejects_a_zero_sender_incarnation`
- `ping_routes_take_the_kind_per_call`
- `every_catalogue_subject_is_valid_and_unique`

Behaviour tests run against every backend through the conformance suite of
`012_TRANSPORT_BACKENDS` (S1 to S11), plus these broker-level ones on the in-process backend:

- `reply_with_an_error_status_surfaces_as_a_remote_error`
- `reply_with_an_unknown_status_surfaces_as_unknown_with_its_value`
- `undecodable_request_is_answered_with_bad_request`
- `subscription_skips_a_message_whose_body_fails_to_decode`
- `request_over_the_payload_limit_fails_before_sending`
- `request_carries_the_callers_trace_and_uid_to_the_handler`
- `dropping_a_responder_unanswered_makes_the_caller_time_out` (paused time)
- `serve_ping_answers_on_the_instance_ping_subject` (paused time; two pings past an unread
  member of the kind's queue group, so a serve that is not `Fanout` fails it)
- `serve_ping_fails_for_a_global_kind`
- `serve_ping_reports_the_milliseconds_since_the_process_start` (paused time)
- `failed_requests_are_counted_by_reason` (a local `metrics` recorder)

In-game checks: none of its own. The broker is exercised by the login checks recorded under
`012_TRANSPORT_BACKENDS` and `028_NODE`.

## References

- Starlight: `Libraries/Starlight.Rpc/RpcTransport.cs` (publish, subscribe, request with reply
  subject, `HasResponders` fail-fast, `NoRespondersException`, `RequestTimeoutException`, 5 s
  default timeout).
- Starlight: `Libraries/Starlight.Rpc/RpcMessage.cs` (reply handle bound to the message).
- Starlight: `Libraries/Starlight.Rpc/RpcSubjects.cs` (flat subject constants; the naming drift
  there is why this plan pins a grammar and a test).
- Starlight: `Source/Starlight/Rpc/DirectRpcTransport.cs` (exact-subject matching; its zero-copy
  shortcut is what the in-process backend must not copy).
- Starlight: `Tests/Starlight.Tests/DirectRpcTransportTests.cs` (fan-out, no responder, timeout).
- hk4e-sources (paths under `data/jenkins/jenkins_hk4e/workspace/hk4e_3.4_dev/`):
  `framework/common/minet/net_tools/src/packet.cpp` (server-to-server frame and `PacketHead`:
  sender app id, target service, user id, span context); `hk4e_proto/src/define.pb.cc`
  (`ServiceType`); `nodeserver/src/network/network_mgr.cpp` (target app id 0 picks one, -1
  broadcasts, which map to queue group and fan-out here).

## Tasks

- [x] Add workspace dependencies (`tokio`, `bytes`, `thiserror`, `tracing`, `rand`, `serde`) in
  sorted position and wire `open-shen-transport`'s `Cargo.toml` to them and to `open-shen-common`.
- [x] `identity.rs`: write the identity tests with `todo!()` bodies, watch them fail, implement.
- [x] `subject.rs`: write the grammar tests, watch them fail, implement `Subject`, `QueueGroup`,
  `Delivery`.
- [x] `envelope.proto` and `envelope.rs` per `010_INTERNAL_MESSAGES`: golden and round-trip tests
  first, then the header codec and `Context`.
- [x] `typed.rs`: `Rpc`, `InstanceRpc`, `Topic`, `InstanceTopic`, `Route`, `TopicRoute`, with the
  scope tests.
- [x] `error.rs` and `broker.rs` skeleton: the `Backend` enum with the in-process variant only,
  methods returning `todo!()`; land once `012_TRANSPORT_BACKENDS` task "in-process backend" is in.
- [x] Broker-level behaviour tests listed above against the in-process backend; implement
  `publish`, `request`, `subscribe`, `serve`, `Responder`, `serve_ping` until green.
- [x] `catalogue.rs`: add `server::PING` and the uniqueness test; every other constant arrives
  with the plan that owns it.
- [x] `metrics.rs`: the names above, recorded from `broker.rs` and `incoming.rs`, with the
  counting test.
- [x] Run the full gate from `rust.md`.
- [x] `GET /healthz` for dispatch: served by its router (025).
- [x] `GET /healthz` for sdk: `health()` is built, but nothing serves it until sdk's `run` merges
  it (023's task).
- [x] `FailStatus::Unknown(i32)` for a reply status this build does not know, test first.
- [x] `serve_ping` fills `uptime` with the milliseconds since process start, test first.
- [x] With 012's owner: the hub client refuses a `HELLO_OK` whose `hub_incarnation` is 0.
- [x] `Context::span` entered by every server's handler loop, and the received `Context` passed
  on node's kicks and server changes and on gate's login after the token check.
- [x] The game's login, its sdk account check, node commit, dbgate load and abort carry the gate
  session's trace from the `SessionOpen` frame's `TRACE_ID` flag; a kick's leave, status publish and save keep
  per-player contexts (human).
- [x] `offline::list` at login and a failed login's `publish_status` take the login's `Context`
  (`save/offline.rs` belongs to the offline op trim work).
- [x] With 022's and 038's owners: `run` skips `serve_ping` for global kinds, and the sdk and
  dispatch health checks probe `/healthz` instead of `--health`. Built: no `serve_ping` in
  `src/open-shen-sdk/src/lib.rs` or dispatch, and `resources/deploy-compose.yml` probes `/healthz`.
- [x] `SettingStamp` in `settings.rs`, and `follow_clock` drops a clock change older than the
  stamp it last applied while a list applies whatever its stamp (023's setting stamps). The two
  drop tests came after the code and were checked by breaking `SettingStamp::advance`, which
  fails both; the list test was written first, against a `todo!()` `apply_listed`.

## Open questions

None open. Answered (human): "the tunnel frame header carries the gate session's trace id" (013,
the `TRACE_ID` header flag on `SessionOpen`); a kick's leave keeps its per-player context.

## Progress

- [11-16-2026] (10:39:53) M1 slice, backend-independent part. Built `identity.rs`, `subject.rs`
  (`Subject`, `SubjectParts`, `SubjectError`, `QueueGroup::service`, `Delivery`), `envelope.proto`
  with its blessed lock and `schema_matches_the_lock_file`, `envelope.rs` (payload codec,
  `Context`, `TraceId`, `Sender`, `EnvelopeError`) and `typed.rs`. Every listed unit test for
  those files was seen failing on `todo!()` first, plus extra tests for region tokens, partition
  shaped words, the 4096-byte header cap, sender validation and the 1024-byte error cut.
- Deviations: `EnvelopeError::BadRegion(SubjectError)` added, since a sender region from the wire
  must be validated before it can become a `Region`; `Subject::any` refuses an operation whose
  first word is partition shaped with `SubjectError::BadToken`. `EnvelopeError` lives in
  `envelope.rs`. `Header`, `encode_payload`, `decode_header` and `Route::subject` carry
  `#[expect(dead_code)]` outside tests until `broker.rs` reads them.
- Not built: `broker.rs`, `incoming.rs`, `error.rs` (`BrokerError` wraps 012's `BackendError`),
  `ReplyTo`, the broker-level behaviour tests and `metrics.rs`, all waiting on 012's in-process
  backend. `catalogue.rs` waits on two answers: where `PingReq`/`PingRsp` live and their fields,
  and how `server::PING` names a per-kind subject when `InstanceRpc` fixes one kind.
- Workspace task left open: `bytes` added; `tokio`, `tracing`, `serde` and `open-shen-common`
  are not wired, since nothing built yet uses them and cargo warns on unused dependencies.
- Gate passed for this slice; the gate task stays open until the broker tasks land.
- [11-16-2026] (10:49:46) Review fixes. `decode_header` now refuses a sender whose region
  contradicts its kind with `EnvelopeError::SenderScope(IdentityError)`, through the
  `check_kind_scope` that `Identity::new` also uses (deviation: one more `EnvelopeError` variant).
  A test pins that a 4096-byte header still decodes. `Region`'s field is private. `Subject` and
  `TraceId` implement `Display` (the subject text, the decimal id) for `BrokerError` and the
  `rpc` span. The golden bytes lost their trailing comments.
- Still open: whether a wire `sender_incarnation` of 0 is refused (`Incarnation` holds a `u64`, so
  the decoder accepts it); `REPLY_STATUS_OK = 0` here against 010's `<ENUM>_NONE` rule, already
  in the lock, which can be regenerated before this branch merges.
- [11-16-2026] (10:55:11) Cross-branch critique verdicts. No code changed.
  - `Incarnation` has no wire constructor, and the decoder accepts a zero `sender_incarnation`:
    confirmed, not built. The plan defines neither the constructor nor a zero-incarnation error,
    and the decoder matches it as written; both are open question 1. Nothing built yet needs it.
  - `server::PING` cannot be one `InstanceRpc`: confirmed, already open, now open question 2.
  - `REPLY_STATUS_OK = 0` against 010's `<ENUM>_NONE` rule: confirmed, a conflict between two
    plans, now open question 3.
  - `Delivery` and `EnvelopeError` colliding with 012 and 015 names: rejected. Both are the names
    this plan prescribes; 012's crate-private `Delivery` lives in its router module, whose API
    takes `Option<QueueGroup>`, and 015's `EnvelopeError` sits under `save::envelope` in the game
    binary, so module paths keep them apart and neither needs an alias.
- [11-16-2026] (11:31:11) Built with 012's backends on `feat/transport-backends`: `broker.rs`
  (`Backend` with the hub and in-process variants), `incoming.rs`, `error.rs`, `ReplyTo` and
  `metrics.rs`. Broker-level tests green on the in-process backend, each seen failing first:
  remote error, `BAD_REQUEST` for an undecodable request, skipped undecodable message, payload
  limit before sending, trace and uid carried, dropped responder times out, failures counted by
  reason. `Responder` also holds the request subject, which `BrokerError` needs; an unknown reply
  status reads as `FailStatus::Internal`.
- Still blocked by the open questions, not built: `serve_ping` and its test,
  `catalogue.rs` with `server::PING` (question 2); a wire constructor for `Incarnation` and
  refusing a zero incarnation (question 1); renaming `REPLY_STATUS_OK` (question 3). The workspace
  task stays open: `open-shen-common` is still not wired, since nothing uses it yet.

- [11-16-2026] (11:58:58) Review fixes. `failed_requests_are_counted_by_reason` also pins
  `broker_sent_total`, so dropping the pre-send size check now fails it. Mapping an unknown reply
  status to `FailStatus::Internal` is open question 4.
- [11-16-2026] (12:29:01) Built the answers to the old open questions 1 to 3 and the 011/023
  reply-error conflict. `Incarnation` holds a `NonZeroU64` with `Incarnation::new`; `decode_header`
  refuses a zero incarnation with `EnvelopeError::ZeroIncarnation`. `KindRpc` in `typed.rs`,
  `catalogue.rs` with `server::PING`, `PingReq` and `PingRsp` in `open-shen-common` (lock
  reblessed), which `open-shen-transport` now depends on, and `Broker::serve_ping`, its uptime
  counted from the `Broker`'s construction. Seen failing on `todo!()` first:
  `incarnation_zero_is_rejected`, `envelope_rejects_a_zero_sender_incarnation`,
  `ping_routes_take_the_kind_per_call`, `every_catalogue_subject_is_valid_and_unique`,
  `serve_ping_answers_on_the_instance_ping_subject`, `serve_ping_fails_for_a_global_kind`; the
  common lock test failed before the rebless. Full gate passed on the whole workspace.
- Deviations: `uptime` is `uptime_ms` by 010's duration rule, and `PingRsp` has no retcode (open
  question 2). `catalogue.rs` holds only `server::PING`; every other line arrives with its owning
  plan, the `G.sdk.*` ones with 023's `proto/sdk.proto` task.
  `no_catalogue_operation_starts_with_a_partition_shaped_word` is
  `an_operation_never_starts_with_a_partition_shaped_word` in `subject.rs`, since the grammar
  refuses such an operation before any constant can render one.
- [11-16-2026] (12:39:58) Review fixes. `PingRsp`'s field is `uptime`, as the human named it, and
  `serve_ping` no longer fills it: its unit and start point were never decided (open question 2),
  so the `Broker`'s `started` field is gone. `PingRsp` carrying no `retcode` is recorded as an
  exception in 010, and the old retcode question deleted, since the human gave the message's
  fields. `serve_ping_answers_on_the_instance_ping_subject` now fails when `serve_ping` joins the
  kind's queue group instead of `Fanout`. The Tests list names the partition-word test that exists,
  and the `envelope.proto` block's comment matches the file. Rewording commits 1799e55 and 971911d
  needs a rebase of a branch this agent did not create, so it is left for the merge.
- [11-16-2026] (13:27:11) Cross-branch critique verdicts. No code changed.
  - `serve_ping` refusing global kinds while 022 and 038 ping sdk and dispatch: confirmed, a
    conflict between plans; the code follows this plan, the conflict is open question 3.
  - `PingRsp.uptime` locked while its unit is open: rejected. The human gave the field's name and
    type, and the lock pins only those, so answering question 2 changes a comment, not the shape.
    The question no longer suggests renaming it `uptime_ms`.
  - The hub's incarnation is a bare `u64` with no zero check: rejected for this branch. It is 012's
    `HELLO_OK` field, a log label 012 specifies as `u64`, in files this branch does not touch;
    switching it to `Incarnation` is a 012 wire rule change, left for 012 or the merge.
- [11-17-2026] (16:13:09) Human answers on the old open questions 1 to 3 written into the design:
  `FailStatus::Unknown(i32)`, `uptime` in milliseconds since process start, no broker ping for
  global kinds (sdk and dispatch serve `/healthz`), and a zero hub incarnation refused. Only the
  `/healthz` part is built (sdk's `health()`; dispatch already had it); the rest is in Tasks.
- [11-17-2026] (19:30:52) From 023's branch: the `/healthz` task is split, since sdk serves its
  `health()` nowhere yet; `PingRsp.uptime` in `common.proto` now carries its unit as a field
  comment (the lock pins no comments, so no rebless).
- [11-17-2026] (20:15:37) Human answers built: `Incarnation::random` is time-ordered (start
  milliseconds above 20 random bits) and `Incarnation` is `Ord`; the payload cap default is
  10 MiB for 029's `block_page = 30`; `R.game.{id}.home.drop` joins the catalogue (028). Plans
  012, 015 and 038 and the `open-shen-data` blob comment still say 8 MiB; their owners update them.
- [11-17-2026] (20:41:33) Presence (028) now emits `NodeRestarted` after every re-register that
  follows a heartbeat answered `Unknown`, so a server node expired re-announces even under the
  same node incarnation (human).
- [11-17-2026] (21:24:45) Review fixes: the transport crate no longer dev-depends on
  `open-shen-data` (001's layering), so the full player load fit test is gone from `config.rs`;
  dbgate's `paging.rs` test pins the fit (029 raises it to 30 blocks). Plans 012 and 015 now say
  10 MiB; 038 and the `open-shen-data` blob comment still say 8 MiB. The Compose raise is written
  as a required change, with the nats-server warning above 8 MB the human's choice accepts.
- [11-17-2026] (21:33:46) From 025's fix round: `G.dispatch.gate.heartbeat` is marked retired
  (human answer 025#6: dispatch reads `R.node.server.list`). Its constant and message in
  `open-shen-transport` are left for the transport owner to remove.
- [11-17-2026] (21:59:05) Post-merge cleanup: 038's `nats.conf` sets `max_payload: 10MB` and the
  `open-shen-data` blob comment says 10 MiB, so nothing still names the old 8 MiB cap.
- [11-17-2026] (22:04:32) Post-merge cleanup: `GateHeartbeatNotify`, `GateState`,
  `proto/dispatch.proto` and `catalogue::dispatch::GATE_HEARTBEAT` are removed and the lock
  reblessed; the subject table above keeps `G.dispatch.gate.heartbeat` as a retired line with no
  message.
- [11-18-2026] (01:23:43) From 023's branch: `catalogue::sdk` holds every `G.sdk.*` line of the
  table with `proto/sdk.proto` and its lock entries, and sdk's `run` merges `health()`, so the sdk
  `/healthz` task is done.
- [11-18-2026] (01:46:01) From 023's branch: `G.sdk.account.ban`, `.unban`, `.delete` and
  `.reactivate` all reply `AccountRsp`, not a reply named after their request, so the catalogue
  table's "`Req` becomes `Rsp`" rule does not hold for them; the table text is this plan's to
  change.
- [11-18-2026] (17:42:21) From 023's branch: `G.sdk.account.set_permissions` and
  `.replace_permissions` take game as well as admin (assumed, recommended,
  023#permissions-from-game), since 034's `permission` command and 035's `R.game.{id}.admin.run`
  send them from the game; the caller column says so.
- [11-18-2026] (19:51:45) Built the M1 gaps the human named: `FailStatus::Unknown(i32)`
  (`fail(Unknown(0))` sends `INTERNAL`, never OK), `PingRsp.uptime` from a process-wide start taken
  by the first `Broker`, the hub client's `HubError::ZeroIncarnation` and `Context::span`. Seen
  failing first: `reply_with_an_unknown_status_surfaces_as_unknown_with_its_value`,
  `serve_ping_reports_the_milliseconds_since_the_process_start` and
  `client_refuses_a_hello_ok_whose_hub_incarnation_is_zero`. The `rpc` span wraps node's select
  loop, sdk's request tasks, dbgate's jobs (its own span helper replaced), game's kick and account
  change handling and gate's change watchers. Node's kicks, home drops and server change notifies
  carry the context of the message that caused them, and gate sends a session's token check, uid
  lookup, login begin and abort on one trace (`Routing::context`); node's
  `kick_is_published_to_the_game_holding_the_player` and gate's
  `the_token_check_and_the_login_go_out_on_one_trace` pin both, each seen failing with the old fresh
  trace. Full gate passed on the whole workspace.
- Not built: the game's login never sees gate's trace, since the tunnel header carries none; a
  kick's leave, status publish and save run on the world task and the save queue under their own
  per-player contexts, and carrying the kick's context there needs a home for a `Context` on a
  player that no plan gives. The uptime test pins the value against the start instant, not that the
  start is process-wide.
- [11-18-2026] (20:05:05) Review fixes. Node's liveness probe and its `DOWN` change carry the
  unreachable report's context (`the_probe_and_its_down_change_carry_the_reports_trace`, seen
  failing on the empty context), and gate's report of a failed login tunnel goes out on the
  session's trace (`failed_tunnel_aborts_the_login_at_node`, seen failing on a fresh trace). Gate's
  `session` span gains `trace`. The gate's trace in-game check now names lines that are logged. The
  game's side of the trace is an open task under open questions 1 and 2. Not built: sdk's
  `G.sdk.setting.changed` still goes out on an empty context, since sdk's handlers get the message,
  not its `Context`.
- [11-18-2026] (20:09:13) Review fix. Node's probe and its `DOWN` change keep the unreachable
  report's trace but drop its uid, since a failed login's report carries that player's uid; the
  probe trace test now publishes with a uid and was seen failing on `Some(Uid(7))`.
- [11-18-2026] (19:37:54) From 029's branch: dbgate now serves `R.dbgate.block.delete` (admin)
  and sends `R.node.player.hold` before it deletes, as the catalogue table's rows say, and
  registers with node through the presence helper, so the discovery list names dbgate too. No
  catalogue or proto change.
- [11-18-2026] (19:30:21) From 025's branch: dispatch runs one presence client per configured
  region with its `Scope::Global` identity, as Discovery describes, and consumes
  `G.sdk.setting.list` and `G.sdk.setting.changed` per the subject table. Nothing in transport
  changed.
- [11-18-2026] (23:10:12) Built the human answers on open questions 1 and 2. Gate's open batch
  sets `TunnelSessionOpen.trace_id = 7` (013) to the session's trace; the game's
  `on_session_open` builds the login's `Context` from it (`TraceId::new`, a fresh trace when it
  is 0) and the `login` span carries `trace`; the driver sends sdk's `account.get`, node's
  `login.commit`, dbgate's `player.load` and a failed login's `login.abort` on it. Tests seen
  failing first: gate's `the_session_open_carries_the_sessions_trace`, game's
  `the_commit_and_load_carry_the_gate_sessions_trace` and
  `a_login_without_a_gate_trace_keeps_one_trace_of_its_own`. No dbgate change: its jobs already
  enter `Context::span`. Kept per player (human): a kick's leave, status publish and save. Not
  carried: the offline op list at login (`save/offline.rs`, another branch's file) and a failed
  login's status publish, both still on `Context::for_player`. Log check, not run: one fresh
  login's gate `session` lines, the game's `login` span and dbgate's `rpc` span show one `trace`.
- [11-18-2026] (23:29:26) Review fixes, docs only: the trace's placement in the
  `TunnelSessionOpen` body is marked as the agent's pick against the human's "frame header" and
  asked in 013; the offline op list at login and a failed login's status publish are named as not
  yet carried, with an unticked task, instead of as a human answer.
- [11-18-2026] (23:56:20) From 013's answered open question 2: the gate session's trace moved from
  `TunnelSessionOpen.trace_id` to the `SessionOpen` frame's `TRACE_ID` header flag, read on the
  game as `TunnelEvent::Opened.trace`. The login's `Context` is built from it as before; gate's
  `the_session_open_carries_the_sessions_trace` and game's
  `the_commit_and_load_carry_the_gate_sessions_trace` now check the header trace.
- [11-20-2026] (16:35:59) `feat/player-core-level-reward-and-charge-back`: `offline::list` takes
  a `&Context` for every page; the login passes its own, the push path a fresh
  `Context::for_player`. A failed login's status goes out through the new
  `node::publish_status_on` with the login's context; `publish_status` keeps its fresh per-player
  context for every other caller. Test, seen failing first:
  `every_list_page_carries_the_context_it_was_given` (save/offline.rs). The failed login's status
  has no test: the runtime harness drops a published status's context, and that harness is
  outside this branch. Log check, not run: a failed login's game `login` span and node's status
  line show one `trace`.
- [11-22-2026] (11:04:15) Task boxes synced with main: the `/healthz` probe task ticked
  (`resources/deploy-compose.yml` curls `/healthz` on sdk and dispatch, neither serves a ping). Docs
  only.
- [11-23-2026] (12:37:42) From `feat/game-admin-clock-and-gm-commands`: games list, put and follow
  sdk settings for the region's admin clock (`clock/<region>`, 023, 030, 034, 035).
- [11-23-2026] (16:12:55) on `fix/game-integration-r-review`: the region clock follower moves from the game into
  `region_clock.rs` (`ClockOffset`, `follow_clock`) so multi follows the same setting (036); the
  admin `Clock` op still sets or resets over a stored value that does not read (035).
- [12-06-2026] (02:05:08) From 029's `fix/dbgate-player-import-blocks`: `R.dbgate.player.import`
  becomes `R.dbgate.player.import.{begin,blocks,commit}` (`ImportBlocksReq` new) so no import
  request nears the payload cap, and `R.dbgate.block.delete` with `DeleteBlocksReq/Rsp` is gone.
