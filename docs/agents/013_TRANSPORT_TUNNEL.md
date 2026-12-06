# Human - Transport Tunnel

"Tunnel negotiated over broker"

"Gate decodes"

"Ticket + first-packet fallback, mixed worlds allowed"

"Official transfer"

---

# Agent - Transport Tunnel

## Scope

Builds `open_shen_transport::tunnel`: the stream between one gate and one game server that carries
every client message of every session the gate routes to that game. Covers negotiation over a
broker request, the dial, TLS and handshake, the frame layout, multiplexing by session, session
open, close and transfer frames, ordering, backpressure and the slow-consumer policy, liveness,
what happens to sessions when either end dies, the gate's tunnel pool, and the in-process variant.

Left to other plans: KCP, version detection and the version to base transcoding at the gate
(`026_GATE_SESSION`); deciding which game a session goes to, calling node, and acting on transfer
and close frames at the gate (`027_GATE_ROUTING`, `028_NODE`); routing tunnel events into world
tasks and flushing outboxes as batches (`030_GAME_RUNTIME`); the login and logout reactions to
session open and close (`031_GAME_LOGIN_SAVE`); transfer targets (`033_GAME_COOP_TRANSFER`).

## Depends on

- `011_TRANSPORT_BROKER`: `Broker`, `Identity`, `ServerId`, `Incarnation`, `InstanceRpc`,
  `BrokerError`, and the catalogue entry `R.game.{id}.tunnel.open`.
- `012_TRANSPORT_BACKENDS`: `InProcessBus` (its `tunnels` map backs the in-process variant).
- `007_PROTOBUF_COMPILER` and `008_PROTO_REPO`: `open_shen_proto::MessageKind`
  (`#[repr(u16)]`, `to_u16`, `from_u16`), whose numbers are 008's hand-maintained stable command
  ids, equal in every build of the protocol repository; `open_shen_proto::Packet` with
  `Packet::encode_base(&self, &mut Vec<u8>)` and
  `Packet::decode_base(MessageKind, &[u8]) -> Result<Packet, DecodeError>`.
- `003_TYPES`: the version-neutral entity id that base messages carry (below).
- `006_PROTOBUF_RUNTIME`: `open_shen_protobuf::DecodeError`.
- `030_GAME_RUNTIME`: consumer of `TunnelRx` on the game side.
- `010_INTERNAL_MESSAGES`: compiles `tunnel.proto`.
- `003_TYPES`: `Uid`, `AccountId`, `Retcode`, `ClientSeq`, `CloseReason`.
- `030_GAME_RUNTIME` and `022_SERVER_FACADE`: the bootstrap's `/metrics` endpoint.
- Crates (crates.io, 2026-11-16): `rustls` 0.23.46 and `tokio-rustls` 0.26.6, both with
  `default-features = false` and the `ring` provider (the provider `sqlx` already pulls in through
  014's `tls-rustls-ring-webpki`); `rcgen` 0.14.10 on its `ring` backend instead of its default
  one; `sha2` 0.11.1 (workspace, 004 and 023); `metrics` 0.24.6.

## Design

### Module layout

```
crates/open-shen-transport/src/tunnel/
  mod.rs          Tunnel, TunnelTx, TunnelRx, TunnelEvent, OutFrame, OutboundBatch, Role
  ids.rs          SessionId, SessionKey, and the re-exports of ClientSeq and CloseReason
  frame.rs        frame header and bodies, encode and decode
  connection.rs   reader and writer tasks, liveness, byte budget; generic over the stream
  listener.rs     TunnelListener (game side): serves tunnel.open, binds, handshakes
  connector.rs    TunnelConnector (gate side): pool, negotiation, dial, backoff
  endpoint.rs     TunnelEndpoint parse and dial (tcp, unix, mem)
  tls.rs          TunnelIdentity (per-process certificate), PinnedVerifier, the TLS configs
proto/tunnel.proto
```

### Identifiers

```rust
/// Allocated by the gate, unique per gate incarnation, never 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SessionId(NonZeroU32);

/// What a game server keys a session by: two gates can both have session 7.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SessionKey {
    pub gate: ServerId,
    pub session: SessionId,
}

pub use open_shen_types::{ClientSeq, CloseReason};
```

`ClientSeq` and `CloseReason` (all 22 official `ENET_*` codes) are 003's; 005 needs the enum and
cannot depend on transport.

### Negotiation

```proto
// tunnel.proto
enum TunnelOpenRefusal {
  TUNNEL_OPEN_REFUSAL_NONE = 0;
  TUNNEL_OPEN_REFUSAL_PROTOCOL_MISMATCH = 1;   // tunnel protocol version differs
  TUNNEL_OPEN_REFUSAL_DRAINING = 2;            // game is shutting down, take no new tunnel
}
message TunnelOpenReq {
  uint32 protocol_version = 1;         // 2 since `SENT_MS`, 3 since `TRACE_ID`, 4 since `RTT`
}
message TunnelOpenRsp {
  int32 retcode = 1;                   // Retcode: SUCC, or FAIL with refusal set
  string endpoint = 2;                 // "tcp:10.0.0.5:22301" | "unix:/run/x.sock" | "mem:<key>"
  bytes token = 3;                     // 16 random bytes, single use
  fixed64 game_incarnation = 4;
  TunnelOpenRefusal refusal = 5;
  bytes cert_sha256 = 6;               // SHA-256 of the game's TLS certificate; empty unless tcp
}
message TunnelHello {
  bytes token = 1;
  uint32 gate_id = 2;
  fixed64 gate_incarnation = 3;
}
message TunnelHelloOk {
  uint32 max_frame = 1;
}
```

Sequence (gate G opening to game X):

1. G requests `R.game.{X}.tunnel.open` with `TunnelOpenReq`, timeout 5 s. Sender identity comes
   from the envelope.
2. X checks the tunnel protocol version. On success it issues a token bound to
   `(G.id, G.incarnation)` with a 10 s TTL and replies with its advertised endpoint and, for a
   `tcp:` endpoint, its certificate fingerprint.
3. G dials the endpoint, runs the TLS handshake on a `tcp:` endpoint, and sends a `Hello` frame,
   all within 5 s of the reply.
4. X looks the token up: it must exist, be unexpired, match the gate id and incarnation, and is
   removed whatever the outcome. Any mismatch closes the stream without a reply.
5. X replies `HelloOk`. If X already holds a tunnel from gate id G, the older one is closed now
   with `LostReason::Replaced` (agent: newest wins, since a gate only opens a second tunnel when
   it believes the first is gone).
6. Both ends start liveness pings. The `Tunnel` is handed to the consumer.

Token, not address, is what authenticates the gate (agent): the endpoint is reachable by anything
on the deployment network, and the token proves the dialer was the gate that asked over the
broker. TLS keeps the token and every client message after it unreadable on that network, and the
pinned fingerprint proves to the gate that it reached the game that answered `tunnel.open`.

No protocol revision check happens here. Message kinds are 008's stable command ids, so a gate and
a game built from different revisions of the protocol repository share a tunnel and a region
upgrades one server at a time.

### TLS

Every `tcp:` tunnel runs inside TLS 1.3; there is no plaintext TCP mode. `unix:` and `mem:`
endpoints stay plaintext, since both ends are on one host (socket file mode) or in one process.

```rust
/// Generated once per game process; the private key never leaves memory.
pub struct TunnelIdentity {
    server_config: Arc<rustls::ServerConfig>,
    cert_sha256: [u8; 32],
}

impl TunnelIdentity {
    pub fn generate() -> Result<Self, TunnelError>;    // rcgen, ECDSA P-256
    pub fn cert_sha256(&self) -> [u8; 32];
}

/// Gate side: accepts exactly the certificate whose SHA-256 `tunnel.open` returned.
#[derive(Debug)]
pub(crate) struct PinnedVerifier {
    cert_sha256: [u8; 32],
    provider: Arc<rustls::crypto::CryptoProvider>,
}

pub(crate) fn client_config(cert_sha256: [u8; 32]) -> Arc<rustls::ClientConfig>;
```

- The game's certificate is self-signed for the fixed name `open-shen-tunnel`, made fresh at every
  start, so there are no key files, no expiry and no CA for an operator to run. It is published only
  through `TunnelOpenRsp.cert_sha256`, so trust in it is trust in the broker, which already decides
  where tunnels go. No config key names a certificate or key path, and a deployment mounts nothing
  for the tunnel (038).
- `PinnedVerifier` implements `rustls::client::danger::ServerCertVerifier`:
  `verify_server_cert` compares the SHA-256 of the end-entity certificate with the pin in constant
  time and ignores name and validity period; `verify_tls13_signature` calls
  `rustls::crypto::verify_tls13_signature` with the provider's algorithms, so the peer still has
  to prove it holds the key; `verify_tls12_signature` refuses, since both configs are TLS 1.3
  only.
- The gate does not present a certificate; the token inside the encrypted stream authenticates it.
- `TunnelOpenRsp` with a `tcp:` endpoint and an empty or wrong-length `cert_sha256` fails
  negotiation with `TunnelError::BadPin`; the pool backs off as for any failure.
- A fingerprint mismatch or handshake failure fails negotiation with `TunnelError::Tls` and backs
  off; the handshake counts toward `hello_timeout`.

Game config (`022_SERVER_FACADE` loads it):

```toml
[game.tunnel]
listen = "tcp:0.0.0.0:22301"     # or "unix:/run/open-shen/game-1.sock", or "mem"
advertise = "tcp:10.0.0.5:22301" # or a host name, "tcp:eu-game-1:22301"; defaults to listen,
                                 # required when listen is a wildcard
max_handshakes = 64              # handshakes in flight until HelloOk; at least 1
```

```rust
#[derive(Clone, Debug, serde::Deserialize)]
pub struct TunnelListenConfig {
    pub listen: String,                 // parsed into TunnelEndpoint, "mem" for in-process
    pub advertise: Option<String>,      // a tcp: port of 0 is refused at load
    pub max_handshakes: usize,          // DEFAULT_MAX_HANDSHAKES (64); 0 is refused at load
}

/// Gate side; defaults are the values named in this plan.
#[derive(Clone, Debug)]
pub struct TunnelDialConfig {
    pub open_timeout: Duration,         // 5 s, the tunnel.open request
    pub hello_timeout: Duration,        // 5 s, dial, TLS handshake and HelloOk
    pub max_queued_bytes: usize,        // 32 MiB
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TunnelEndpoint {
    Tcp(SocketAddr),
    /// `tcp:<host>:<port>`, resolved at every dial; advertise only, never bound.
    TcpHost { host: String, port: u16 },
    #[cfg(unix)]
    Unix(PathBuf),
    /// Key in `InProcessBus::tunnels`; written `mem:<region>/<game id>`.
    Memory { region: Region, game: ServerId },
}
```

Host names (human): `advertise` and the endpoint a gate dials take `tcp:<host>:<port>` as well
as an IP and port, so a game behind a container name (038's `tcp:${REGION}-game-1:22301`) needs
no fixed address.

- Parsing tries `SocketAddr` first, so every IP form keeps its meaning. Otherwise the text after
  the last `:` is the port and the rest the host: dot-separated labels of ASCII letters, digits,
  `-` and `_`, none empty, the last not all digits (so `10.0.0.256` is refused, not looked up).
- The gate resolves the name when it dials, on every negotiation: `TcpStream::connect((host,
  port))` tries each address the resolver returns in turn. A failed lookup is a
  `TunnelError::Dial` and backs off like a refused connection, so a restarted container with a
  new address is found on the next negotiation.
- A `TcpHost` runs TLS and carries the pin exactly as `Tcp` does; the certificate name stays
  `open-shen-tunnel` whatever host was dialed.
- `listen` stays an IP and port, a socket path or `mem`: binding a `TcpHost` fails with
  `BadEndpoint`. `advertise` must name the same transport as `listen` (`Tcp` and `TcpHost` both
  count as TCP), and a `TcpHost` on port 0 is refused at load like an IP one.

### Frames

All integers big-endian. Every frame starts with the same 16 bytes:

```
offset  size  field
0       4     frame_len      bytes after this field; 12 ..= max_frame (8 MiB)
4       1     frame_type
5       1     flags
6       2     message_kind   MessageKind for Data and DataFanout, else 0
8       4     session_id     Data, SessionOpen, SessionClose, SessionTransfer; else 0
12      4     client_seq     Data only, else 0
16      ...   body
```

```
type  name             direction     body
1     Hello            gate -> game  TunnelHello
2     HelloOk          game -> gate  TunnelHelloOk
3     Ping             both          nonce: u64
4     Pong             both          nonce: u64 (echoed)
5     Data             both          base-encoded message
6     DataFanout       game -> gate  count: u16, count x session_id: u32, base-encoded message
7     SessionOpen      gate -> game  TunnelSessionOpen
8     SessionClose     both          TunnelSessionClose
9     SessionTransfer  game -> gate  TunnelSessionTransfer
10    GoAway           both          TunnelGoAway
```

Flags:

```rust
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FrameFlags(u8);

impl FrameFlags {
    /// Last frame of one outbox batch for these sessions; the gate flushes KCP on it.
    pub const BATCH_END: Self = Self(0x01);
    /// Gate to game `Data` only: the body opens with the client head's `sent_ms`, a `u64`.
    pub(crate) const SENT_MS: Self = Self(0x02);
    /// Gate to game `SessionOpen` only: the body opens with the gate session's trace, a `u64`.
    pub(crate) const TRACE_ID: Self = Self(0x04);
    pub const KNOWN: u8 = 0x07;
    pub const fn is_batch_end(self) -> bool;
}
```

A gate `Data` frame carries the client packet head's `sent_ms` when the head's value is not 0
(human, 031's ping checks): `SENT_MS` set, then 8 bytes of `sent_ms` ahead of the base-encoded
message, counted in `frame_len`. `SENT_MS` on any other frame type, or on a `Data` body shorter
than 8 bytes, is a protocol error. Received frames hand it on as `sent_ms` and never show the bit
in `flags`. The flag raised the tunnel protocol version to 2, so a build from before it is refused
at `tunnel.open` with `PROTOCOL_MISMATCH` instead of losing the tunnel on its first client packet.

A gate `SessionOpen` frame carries the gate session's trace (human, 011's trace across the
tunnel): `TRACE_ID` set, then the trace as 8 big-endian bytes ahead of the `TunnelSessionOpen`
body, counted in `frame_len`; no trace, no flag. `TRACE_ID` on any other frame type, or on a
body shorter than 8 bytes, is a protocol error; a flagged trace of 0 is read as none. The game
gets it as `TunnelEvent::Opened.trace`. The flag raised the tunnel protocol version to 3, so a
version 2 gate is refused at `tunnel.open` with `PROTOCOL_MISMATCH`.

A gate `Data` frame of `PingReq` or `SceneInitFinishReq` carries the session's KCP round trip in
ms when it is not 0 (041's route start, official gate's `setExt(1, rtt)` on those two): `RTT`
(0x08) set, then 4 big-endian bytes after `SENT_MS`'s 8 when both are set, counted in
`frame_len`. `RTT` on any other frame type, or on a body too short for its stamps, is a protocol
error. Received frames hand it on as `rtt_ms`. The flag raised the tunnel protocol version to 4.

Any unknown flag bit, unknown frame type, a frame in the wrong direction, a zero session id where
one is required, a `DataFanout` with `count = 0`, or a length outside the bounds is a protocol
error: the receiver closes the tunnel with `LostReason::Protocol`.

A `Data` or `DataFanout` frame whose message kind this build does not know is not a protocol
error: the two ends may be built from different protocol revisions, and the peer's build has a
command this one lacks. The frame is dropped with a throttled `warn!` naming the kind and counted
in `tunnel_unknown_kind_total`; the session and the tunnel stay open. A game drops a client command
it has no handler for anyway (030), and a gate cannot encode an unknown command for its client.

Frames are capped at 8 MiB (agent, accepted), exported as `tunnel::MAX_FRAME`, the largest
`frame_len`. `OutFrame::fits(receivers)` says whether a body fits the frame `OutboundBatch` builds
for that many sessions on one tunnel: a `Data` frame from `frames` for one, a `DataFanout` frame
from `fanout` listing up to 65535 for more. A one-session `fanout` carries a 6-byte list `fits(1)`
does not count, so a single receiver goes through `frames`. The game checks it before batching
and drops a message that does not fit, kicking only its receivers on that tunnel (030, human); the
tunnel stays open. Anything that still writes a frame past the cap loses the tunnel at the peer
with `LostReason::Protocol`. `026_GATE_SESSION` logs the largest message seen so the cap can be
checked.

Session control bodies (fields beyond these belong to `027_GATE_ROUTING` and
`031_GAME_LOGIN_SAVE`, who add them in `tunnel.proto`):

```proto
message TunnelSessionOpen {
  uint32 uid = 1;
  uint32 account_id = 2;             // AccountId, typed at the edge
  fixed64 login_epoch = 3;           // from node.login.begin (028)
  bytes client_ip = 4;               // 4 or 16 bytes
  TransferTarget transfer = 5;       // unset for a fresh login
  string client_version = 6;         // the gate ticket's "OSRELWin7.2.0"; empty without one (031)
  reserved 7;                        // was the trace, now the `TRACE_ID` header flag
  string protocol_version = 8;       // the gate session's `Version::name`, "v72"; empty undetected
}
message TransferTarget {
  oneof target {
    uint32 player_uid = 1;           // co-op: join this host's world
    uint32 home_owner_uid = 2;       // enter this owner's home
  }
  uint32 enter_reason = 3;           // own player_uid only: the EnterReason a return began with
  bool from_own_home = 4;            // that return leaves the player's own home (033)
}
message TunnelSessionClose {
  uint32 reason = 1;                 // CloseReason
}
message TunnelSessionTransfer {
  TransferTarget target = 1;         // gate re-points the session (033)
}
message TunnelGoAway {
  enum Reason { REASON_NONE = 0; REASON_SHUTDOWN = 1; }
  Reason reason = 1;
}
```

The client message body is the base encoding (`Packet::encode_base`). The gate already
decoded the client's version format into a `Packet`; it re-encodes in base numbering for the
tunnel and decodes the base form coming back, then encodes per receiver version. Fan-out frames
are decoded once at the gate and re-encoded once per distinct client version among the targets.

Base bodies carry entity ids in 003's version-neutral form (category and index). The per-version
entity id shift is applied only in the gate's version codecs (003, 007), on the way in and on the
way out, so one world on one game server holds clients of several versions, and a fan-out frame is
shifted separately for each version among its targets. Base field numbers only grow (008), so a
body from a newer revision decodes in an older build with the added fields kept as unknown fields
(006).

### API

Names follow the assumptions `030_GAME_RUNTIME` made where they were a free choice (`TunnelTx`,
`TunnelRx`, `Opened`, `Frame`, `Closed`, `OutFrame`).

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Gate,
    Game,
}

pub struct Tunnel {
    pub peer: Identity,
    pub tx: TunnelTx,
    pub rx: TunnelRx,
}

/// Ends after `TunnelEvent::Lost`.
pub struct TunnelRx(mpsc::Receiver<TunnelEvent>);

impl TunnelRx {
    pub async fn recv(&mut self) -> Option<TunnelEvent>;
}

#[derive(Clone)]
pub struct TunnelTx { inner: Arc<TxInner> }

impl TunnelTx {
    pub fn peer(&self) -> &Identity;
    /// Never awaits; fails with Stalled once the queued bytes pass the budget.
    pub fn send(&self, batch: OutboundBatch) -> Result<(), TunnelError>;
    pub fn go_away(&self) -> Result<(), TunnelError>;
    pub fn close(&self);
    pub fn is_closed(&self) -> bool;
}

/// One client message, already base-encoded; `body` is shared between receivers.
#[derive(Clone)]
pub struct OutFrame {
    pub kind: MessageKind,
    pub client_seq: ClientSeq,
    pub body: Bytes,
    /// Gate side; `encode` leaves it `None`.
    pub sent_ms: Option<UnixMillis>,
}

pub const MAX_FRAME: u32 = 8 * 1024 * 1024;

impl OutFrame {
    pub fn encode(packet: &Packet, client_seq: ClientSeq) -> Self; // Packet::encode_base
    /// Whether `frames` (one receiver) or `fanout` (two or more) stays within `MAX_FRAME`.
    pub fn fits(&self, receivers: usize) -> bool;
}

#[derive(Default)]
pub struct OutboundBatch { frames: Vec<WireFrame>, bytes: usize }

impl OutboundBatch {
    pub fn frames(&mut self, session: SessionId, frames: &[OutFrame]);
    pub fn fanout(&mut self, sessions: &[SessionId], frame: &OutFrame);
    pub fn session_open(&mut self, session: SessionId, open: &TunnelSessionOpen,
        trace: Option<TraceId>);
    pub fn session_close(&mut self, session: SessionId, reason: CloseReason);
    pub fn session_transfer(&mut self, session: SessionId, transfer: &TunnelSessionTransfer);
    pub fn is_empty(&self) -> bool;
}

pub enum TunnelEvent {
    Opened { session: SessionId, open: TunnelSessionOpen, trace: Option<TraceId> }, // game side
    Frame { session: SessionId, kind: MessageKind, client_seq: ClientSeq, flags: FrameFlags,
        body: Bytes, sent_ms: Option<UnixMillis> },
    /// Gate side.
    Fanout { sessions: Arc<[SessionId]>, kind: MessageKind, flags: FrameFlags, body: Bytes },
    Closed { session: SessionId, reason: CloseReason },
    Transfer { session: SessionId, transfer: TunnelSessionTransfer },    // gate side
    GoAway,
    Lost(LostReason),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LostReason {
    PeerClosed,       // EOF after GoAway, or a clean close
    Io,               // read or write error, or EOF without GoAway
    PingTimeout,      // nothing received for 15 s
    Stalled,          // outbound byte budget exceeded
    Protocol,         // malformed or out-of-direction frame
    Replaced,         // game side: a newer tunnel from the same gate id
    LocalClose,       // TunnelTx::close
}
```

Bodies are decoded by the consumer with `Packet::decode_base(kind, &body)`, on whichever task
handles the session, so one tunnel reader does not decode for every world (agent). Encoding
happens before `send`, on the caller's task, and one encoded body can be shared by many
receivers; the writer task only copies bytes. `send` checks every frame's type against the
tunnel's `Role` and returns `TunnelError::WrongDirection` for a misuse.

There is no per-session "full" result: a batch is either queued, or the tunnel is stalled and lost
as a whole (see backpressure). `030_GAME_RUNTIME` builds one `OutboundBatch` per outbox flush,
calling `frames` once per receiver, which keeps the whole flush in one contiguous write (O4).

`send` marks `BATCH_END` on the last `Data` or `DataFanout` frame of each session in the batch.
The gate side never sets it: KCP sends from gate to client are flushed per frame anyway. Received
`Frame` and `Fanout` events carry the frame's flags, so the gate sees `BATCH_END` (026).

Game side:

```rust
pub struct TunnelListener {
    accepted: mpsc::Receiver<Tunnel>,
    task: JoinHandle<()>,
    endpoint: TunnelEndpoint,
}

impl TunnelListener {
    /// Binds the listen endpoint and serves `R.game.{own id}.tunnel.open`.
    pub async fn start(
        broker: &Broker,
        config: &TunnelListenConfig,
        identity: TunnelIdentity,           // used for tcp; ignored for unix and mem
        shutdown: CancellationToken,
    ) -> Result<Self, TunnelError>;
    pub async fn accept(&mut self) -> Option<Tunnel>;
    /// What `tunnel.open` hands gates, with the real port when `listen` asked for port 0.
    pub fn endpoint(&self) -> &TunnelEndpoint;
    /// Answers tunnel.open with DRAINING and sends GoAway on every open tunnel.
    pub fn drain(&self);
}
```

`endpoint` is the advertised endpoint (human): `advertise` when set, else the bound address, so a
`tcp:host:0` listen reports its real port and `mem` its `mem:<region>/<game id>` key. The game
registers it with node as its `tunnel` endpoint (028).

Handshakes before `Hello` are capped at `max_handshakes` (64) per listener (human). Past the cap
the listener still accepts, then closes the connection at once and counts it in
`tunnel_handshakes_refused_total` (agent, open question 1): the gate's handshake fails fast and it
backs off and renegotiates, instead of waiting in a backlog behind idle dialers until its own
`hello_timeout` runs out. A slot is held from accept until the handshake ends (`HelloOk`
written, `Hello` refused, or an error), never longer than `HELLO_TIMEOUT` (5 s), and is released
before the `Tunnel` waits for the game to take it, so tunnels the game has not yet accepted hold
no slot. The cap applies to every endpoint kind, since `unix:` and `mem:` dialers are local and
never come near it. An `advertise` naming port 0 is refused at load, so `endpoint` never hands gates port 0.

Gate side:

```rust
pub struct TunnelConnector { inner: Arc<ConnectorInner> }

impl TunnelConnector {
    pub fn new(broker: Broker, config: TunnelDialConfig)
        -> (Self, mpsc::Receiver<(ServerId, TunnelEvent)>);
    /// Returns the open tunnel to `game`, negotiating one if none is open.
    pub async fn get(&self, game: ServerId) -> Result<TunnelTx, TunnelError>;
    pub fn open_tunnels(&self) -> Vec<ServerId>;
}
```

The connector merges the events of every tunnel it holds into one receiver tagged by game id, so
gate routing reads one stream.

Pool entry state machine, one per game id, behind a `tokio::sync::Mutex` held across negotiation
so concurrent `get` calls for one game wait for a single negotiation:

```
Absent      --get--> Negotiating
Negotiating --HelloOk--> Open
Negotiating --any failure--> Backoff(until = now + delay)
Backoff     --get before until--> error TunnelError::Backoff { until }
Backoff     --get after until--> Negotiating
Open        --GoAway--> Draining          (get returns TunnelError::Draining)
Open        --Lost--> Backoff(250 ms)
Draining    --Lost--> Absent
delay: 250 ms, doubled per consecutive failure, capped at 5 s, reset on Open
```

A gate whose `get` fails with `BrokerError::NoResponders` on `tunnel.open`, or whose open tunnel
is lost without a `GoAway`, publishes `R.node.server.unreachable` for that game so node probes it
(`028_NODE`). On `NoResponders` the gate has no reply to learn the game's incarnation from, so it
sends incarnation 0, which node reads as whichever incarnation it has registered for that id
(human); a lost tunnel carries the incarnation its `tunnel.open` reply gave.

### Ordering

- O1. A tunnel is one byte stream: frames arrive in the order they were written.
- O2. Gate to game, per session: `SessionOpen`, then `Data` frames, then at most one
  `SessionClose`. The gate sends nothing for a session after its close.
- O3. Game to gate, per session: `Data` and `DataFanout` frames, then at most one
  `SessionClose` or `SessionTransfer`. Nothing follows either on this tunnel.
- O4. One `OutboundBatch` is written contiguously: no other batch's frames interleave with it.
  This keeps one handler's outbox, which `030_GAME_RUNTIME` flushes as one batch, in the order the
  client depends on.
- O5. A `Data` frame for a session the receiver does not have open is dropped with a throttled
  `debug!`: the two ends can cross a close in flight. A `SessionOpen` for an open session is a
  protocol error.
- O6. Nothing is ordered across tunnels. On transfer the old game's `SessionTransfer` is its last
  frame for the session, and the gate opens the session on the new tunnel only after reading it.

### Backpressure and slow consumers

The rule (agent): no end ever blocks one session on another session's slowness. Each slow party
is cut off at the narrowest point.

- Client too slow to drain KCP: the gate closes that session with `CloseReason::WaitSndMax` once
  its KCP wait-send count passes the gate's limit (`026_GATE_SESSION`), then sends
  `SessionClose` to the game. The gate's tunnel reader only appends to KCP buffers and never
  waits on a client.
- World task too slow to drain its inbox: the game's inbound router uses `try_send` into world
  inboxes (`030_GAME_RUNTIME`); a full inbox closes that session with `CloseReason::ServerKick`
  and sends `SessionClose` to the gate. A dropped client message would desync the client, so the
  session is closed instead of losing one message silently.
- Peer process not reading the tunnel: the writer queue is unbounded but byte-counted. When
  queued bytes would pass `max_queued_bytes` (32 MiB), `send` fails with `Stalled` and the tunnel
  is closed with `LostReason::Stalled`. Since the two rules above keep both readers moving, a
  full tunnel means the peer is hung, and every session on it is lost anyway.
- Reader side: frames go into the `TunnelRx` channel (capacity 4096) with an awaited send. A slow
  consumer of `TunnelRx` slows the socket read, TCP pushes back, and the peer eventually hits its
  byte budget. Consumers must therefore never await anything slow while handling events.

The writer drains its queue into a 64 KiB `BufWriter` and flushes when the queue is momentarily
empty, so a batch of many frames becomes few syscalls.

### Liveness

Each end sends `Ping` every 5 s; the peer answers `Pong`. Any frame received resets the timer. 15 s
without a received frame is `LostReason::PingTimeout`, checked once a second. A check over 3 s
after the last one means this process stalled, and in the all-in-one (`mem:`) the peer's pings
stalled with it, so the gap less the 1 s period is left out of the silence (agent). At most
twice the ping timeout is forgiven between two received frames, so repeated stalls still lose a
dead peer within 45 s (agent).

### When an end dies

Sessions do not survive the loss of their tunnel (agent, accepted). A resumed session would need
every in-flight message replayed and the game to keep a logged-out player in place, and the official
gate does not do it either.

- Gate sees `Lost` for game X: every session routed to X gets `CloseReason::ServerShutdown` (6)
  and its client is disconnected (`027_GATE_ROUTING`). The prompt the 7.2 client shows for it is
  confirmed by the in-game check below. The client re-logs in; node routes it by its
  online map, which node purges once X is declared down.
- Game sees `Lost` for gate G: every session with `SessionKey.gate == G` is treated as a client
  disconnect (`031_GAME_LOGIN_SAVE`): logout, save, save-wait.
- Gate restart: the new incarnation opens a new tunnel; step 5 of negotiation closes the old one
  at the game if it is still open, which logs its sessions out.
- Game restart: the gate's old tunnel is lost; node sees the new incarnation register and purges
  the old one's players (`028_NODE`); the gate negotiates anew on the next login routed there.
- Graceful game shutdown: `TunnelListener::drain` answers new opens with `DRAINING` and sends
  `GoAway`; the game logs players out and closes their sessions (reason `ServerShutdown`), then
  the stream. Graceful gate shutdown: `GoAway`, then `SessionClose` for each session.

### In-process variant

When `listen = "mem"`, the listener registers `(region, game id)` in
`InProcessBus::tunnels` with an `mpsc::Sender<DuplexStream>` and advertises `mem:<key>`. Dialing a
`mem:` endpoint creates `tokio::io::duplex(256 * 1024)`, sends one half to the listener, and runs
the same handshake and the same `connection.rs` code on the other half. Every frame is encoded and
decoded exactly as over TCP, without TLS, so the all-in-one binary exercises the real tunnel
(agent).

`connection.rs` is generic over `S: AsyncRead + AsyncWrite + Unpin + Send + 'static`; the
`tokio-rustls` client and server streams over TCP, Unix streams and duplex streams are the types
it is used with. The game binary calls `TunnelIdentity::generate` once at start and passes it to
`TunnelListener::start`.

### Errors

```rust
#[derive(Debug, thiserror::Error)]
pub enum TunnelError {
    #[error("negotiate: {0}")]
    Negotiate(#[from] BrokerError),
    #[error("game refused the tunnel: {0:?}")]
    Refused(TunnelOpenRefusal),
    #[error("bad endpoint {0:?}")]
    BadEndpoint(String),
    #[error("dial {endpoint}: {source}")]
    Dial { endpoint: String, #[source] source: io::Error },
    #[error("handshake timed out")]
    HandshakeTimeout,
    #[error("tls: {0}")]
    Tls(#[from] rustls::Error),
    #[error("tunnel.open returned no usable certificate fingerprint for a tcp endpoint")]
    BadPin,
    #[error("certificate generation: {0}")]
    Certificate(#[from] rcgen::Error),
    #[error("in backoff until {until:?}")]
    Backoff { until: Instant },
    #[error("game is draining")]
    Draining,
    #[error("tunnel stalled")]
    Stalled,
    #[error("tunnel closed")]
    Closed,
    #[error("{0:?} frame sent from the wrong end")]
    WrongDirection(FrameType),
    #[error("protocol: {0}")]
    Protocol(#[from] ProtocolError),
    #[error("io: {0}")]
    Io(#[from] io::Error),
}

#[derive(Debug, thiserror::Error)]
pub enum ProtocolError {
    #[error("frame length {0} out of bounds")]
    Length(u32),
    #[error("unknown frame type {0}")]
    UnknownType(u8),
    #[error("unknown flags {0:#04x}")]
    UnknownFlags(u8),
    #[error("session id 0 on a session frame")]
    ZeroSession,
    #[error("fan-out with no targets")]
    EmptyFanout,
    #[error("session {0:?} opened twice")]
    DuplicateOpen(SessionId),
    #[error("{0:?} frame received from the wrong end")]
    WrongDirection(FrameType),
    #[error("unknown close reason {0}")]
    UnknownCloseReason(u32),           // a SessionClose naming no CloseReason this build has
    #[error("control body: {0}")]
    Body(#[from] DecodeError),
}
```

### Metrics

Recorded through the `metrics` facade and exported by the bootstrap's `/metrics` endpoint (030,
022). Labels never carry a session or uid.

| Name | Kind | Labels | Counts |
|---|---|---|---|
| `tunnels_open` | gauge | role | open tunnels on this process |
| `tunnel_bytes_sent_total` | counter | role | frame bytes written, before TLS |
| `tunnel_bytes_received_total` | counter | role | frame bytes read, after TLS |
| `tunnel_handshakes_refused_total` | counter | | dialers closed at accept, past `max_handshakes` |
| `tunnel_lost_total` | counter | role, reason | `LostReason`, snake case |
| `tunnel_negotiation_failures_total` | counter | reason | refusal, timeout, tls, bad pin, dial |
| `tunnel_unknown_kind_total` | counter | role | frames dropped for a message kind this build lacks |

## Persistence

None. Tunnel and session state live only in memory.

## Events and intents

None. The tunnel is below the logic crates; `030_GAME_RUNTIME` turns tunnel events into world
inputs.

## Packets

The tunnel carries every base client message both ways without inspecting it. It handles none.
Ordering the client depends on is kept by O1 to O4: within one session, messages reach the gate in
the order the game wrote them, and one outbox batch is never split by another.

## Data

None.

## Tests

Unit tests:

- `frame.rs`: `each_frame_type_round_trips_through_the_codec`,
  `data_frame_golden_bytes_match_the_documented_header`,
  `fanout_body_lists_its_sessions_before_the_message`,
  `decode_rejects_unknown_flag_bits`, `decode_rejects_a_length_below_the_header_size`,
  `decode_rejects_a_length_over_max_frame`,
  `decode_rejects_session_frames_with_session_zero`, `decode_rejects_an_empty_fanout`,
  `a_sent_ms_data_frame_golden_bytes_put_sent_ms_ahead_of_the_body`,
  `decode_rejects_sent_ms_on_a_frame_other_than_data`,
  `decode_rejects_a_sent_ms_data_frame_too_short_for_its_sent_ms`,
  `a_traced_session_open_golden_bytes_put_the_trace_ahead_of_the_body`,
  `an_untraced_session_open_golden_bytes_carry_no_flag_and_no_trace`,
  `decode_rejects_a_trace_id_on_a_frame_other_than_session_open`,
  `decode_rejects_sent_ms_on_a_session_open`,
  `decode_rejects_a_traced_session_open_too_short_for_its_trace`.
- `endpoint.rs`: `endpoints_parse_and_print_back` (with `tcp:eu-game-1:22301`),
  `host_name_endpoints_keep_their_host_and_port`, `malformed_endpoints_are_refused` (with an empty
  host, a numeric last label, an unbracketed IPv6 address and a port past 65535),
  `a_host_name_endpoint_is_never_bound`, `a_host_name_endpoint_resolves_when_dialed`.
- `tls.rs`: `pinned_verifier_accepts_the_pinned_certificate`,
  `pinned_verifier_refuses_any_other_certificate`,
  `pinned_verifier_refuses_tls12_signatures`, `each_identity_has_a_fresh_fingerprint`.
- `mod.rs`: `batch_end_is_set_on_the_last_data_frame_of_each_session`,
  `received_frames_expose_batch_end`,
  `gate_role_cannot_send_session_transfer`, `game_role_cannot_send_session_open`,
  `a_body_fits_up_to_the_frame_cap_less_its_header`,
  `a_fanout_body_fits_less_its_session_list`, `a_body_with_sent_ms_fits_less_its_eight_bytes`,
  `received_frames_carry_the_gates_sent_ms`, `received_session_opens_carry_the_gates_trace`,
  `send_past_the_byte_budget_fails_with_stalled_and_loses_the_tunnel`.
- `connection.rs` (paused time, duplex streams):
  `frames_arrive_in_write_order`, `one_batch_is_never_interleaved_with_another`,
  `silence_for_fifteen_seconds_loses_the_tunnel_with_ping_timeout`,
  `pings_keep_an_idle_tunnel_alive`,
  `a_stall_of_the_whole_process_past_the_ping_timeout_keeps_both_ends`,
  `a_peer_still_silent_after_a_local_stall_is_lost_with_ping_timeout`,
  `repeated_local_stalls_forgive_at_most_twice_the_ping_timeout`,
  `data_for_an_unopened_session_is_dropped`,
  `a_frame_with_an_unknown_message_kind_is_dropped_and_the_tunnel_stays_open`,
  `second_open_for_one_session_is_a_protocol_error`,
  `out_of_direction_frame_loses_the_tunnel_with_protocol`.
- `listener.rs` (in-process broker, paused time):
  `token_is_single_use`, `token_expires_after_ten_seconds`,
  `hello_with_another_gates_token_is_refused`, `protocol_version_mismatch_is_refused`,
  `a_gate_built_before_sent_ms_is_refused`, `a_gate_built_before_the_trace_header_is_refused`,
  `newer_tunnel_from_the_same_gate_replaces_the_older_one`,
  `draining_listener_refuses_new_tunnels_and_sends_go_away`,
  `max_handshakes_defaults_to_sixty_four_and_refuses_zero`,
  `the_listener_reports_the_port_it_bound_for_port_zero`,
  `an_advertise_on_port_zero_is_refused_at_load` (an IP and a host name),
  `an_advertised_host_name_is_handed_to_gates_with_the_pin`,
  `a_dialer_past_the_handshake_cap_is_closed_at_once`,
  `a_finished_handshake_frees_its_slot_before_the_game_takes_the_tunnel`.
- `connector.rs` (in-process broker, paused time):
  `concurrent_gets_share_one_negotiation`, `failed_negotiation_backs_off_and_doubles`,
  `backoff_resets_after_a_tunnel_opens`, `lost_tunnel_is_renegotiated_on_the_next_get`,
  `go_away_makes_get_fail_with_draining`,
  `no_responders_on_tunnel_open_reports_the_game_unreachable`,
  `a_tcp_open_reply_without_a_fingerprint_fails_with_bad_pin`.
- `tests/tunnel_end_to_end.rs`: `session_messages_flow_both_ways_over_a_memory_endpoint`, and
  the same over a TCP loopback endpoint (inside TLS), a TCP endpoint advertised as `localhost`
  and a Unix socket endpoint;
  `a_gate_pinned_to_another_certificate_never_sends_its_token` (a TCP listener with a foreign
  identity sees the handshake fail before any frame).

In-game checks live in `docs/CATALOGUE.md` (14.13) under the feature each proves:

- `connection.rs`, two clients over one tunnel: PLT-140.
- `endpoint.rs`, a `tcp:` tunnel, the all-in-one's `mem` and an advertised host name: PLT-141.
- `listener.rs`, a port 0 listen: PLT-142.
- `connector.rs`, a killed game and a killed gate: PLT-143.

## References

- Starlight: `Libraries/Starlight.Rpc.Tunnel/TunnelClient.cs` (gate opens over a broker request,
  first reply or a sorter over replies).
- Starlight: `Libraries/Starlight.Rpc.Tunnel/TunnelHost.cs` (handlers attached before replying).
- Starlight: `Libraries/Starlight.Rpc.Tunnel/RpcTunnel.cs` (close propagates to the peer, publish
  after close fails).
- Starlight: `Libraries/Starlight.Rpc.Tunnel/Connection/ITunnelAcceptor.cs` and
  `ITunnelConnector.cs` (the network seam left unimplemented, filled here by endpoint plus token).
- Starlight: `Libraries/Starlight.Rpc/Protobuf/starlight.tunnel.proto` (`NewTunnelReq`,
  `NewTunnelRsp` with an error).
- Starlight: `Source/Starlight/Rpc/DirectTunnelBroker.cs` (single-use handle with a TTL, claim
  versus expiry), `Source/Starlight/Rpc/DirectTunnel.cs` (in-memory pair).
- Starlight: `Tests/Starlight.Tests/RpcTunnelTests.cs` (close propagation, claim once, TTL
  expiry, end-to-end open).
- hk4e-sources, paths under `data/jenkins/jenkins_hk4e/workspace/hk4e_3.4_dev/`:
  - `gateserver/src/network/gameserver_connect.cpp` (one outbound link per game server,
    keepalive cmd 72, game removed from the balancer on disconnect).
  - `gameserver/src/network/gateserver_session.cpp` (game side of that link).
  - `gameserver/src/network/player_session_proxy.cpp` (game-side stand-in for a gate session).
  - `gameserver/src/network/player_send_packet_controller.cpp` (outbound batching).
  - `gateserver/src/network/network_mgr.cpp` (`sendPacket` routes by session id).
  - `hk4e_proto/src/define.pb.h` (`ENET_*` disconnect reasons, source of `CloseReason` values).
- Grasscutter: `src/main/java/emu/grasscutter/server/game/GameSession.java` (single-process
  session close leading to logout).

## Tasks

- [x] `tunnel/ids.rs`: `SessionId`, `SessionKey`, and the re-exports (003 pins `CloseReason`).
- [x] `tunnel.proto` per `010_INTERNAL_MESSAGES`.
- [x] `frame.rs`: golden, round-trip and rejection tests with `todo!()` bodies, watch them fail,
  implement.
- [x] `OutboundBatch` and role checks in `mod.rs`, tests first.
- [x] `connection.rs`: ordering, liveness and budget tests on paused time over duplex streams,
  then the reader and writer tasks.
- [x] Add `rustls`, `tokio-rustls` and `rcgen` to workspace dependencies in sorted position;
  confirm the `ring` feature names of each and that `rcgen` builds without its default backend.
- [x] `tls.rs`: verifier tests with `todo!()` bodies, watch them fail, then `TunnelIdentity`,
  `PinnedVerifier` and the two configs.
- [x] `endpoint.rs`: parse and dial for tcp (with TLS), unix and mem.
- [x] `listener.rs`: token and replacement tests on the in-process broker, then the listener.
- [x] `listener.rs`: `TunnelListener::endpoint` and the `max_handshakes` cap, tests first.
- [x] `connector.rs`: pool and backoff tests, then the connector. Built except the
  `R.node.server.unreachable` publish and its test, which wait for 028's topic and message. The
  publish is built in the gate instead: `src/open-shen-gate/src/routing/router.rs` (lost tunnel) and
  `routing/login.rs` (`NoResponders`, with its test).
- [x] `tests/tunnel_end_to_end.rs` over all three endpoint kinds.
- [x] Metrics above, in `connection.rs`, `connector.rs` and `listener.rs`.
- [x] Record the in-game checks in `crates/open-shen-transport/src/tunnel/INDEX.md`.
- [x] Run the full gate from `rust.md`.
- [x] `endpoint.rs`: `TcpHost`, tests first; the listener's advertise checks and the connector's
  pin take it; the end-to-end test over a host name.
- [x] `MAX_FRAME` and `OutFrame::fits` exported, tests first.

## Open questions

1. Past `max_handshakes`, the listener closes the dialer at once (agent). The answer gave the cap
   but not what happens past it; waiting in the listen backlog was tried first and blocked real
   gates behind idle dialers past their 5 s `hello_timeout`. Keep fail-fast, or queue with a bound?
   Answered (human, 11-26-2026): fail fast, as built.
2. Answered (human): move the trace from the `TunnelSessionOpen` body to a
   `TRACE_ID` header flag (0x04) on `SessionOpen`, built like `SENT_MS`, with a tunnel protocol
   version bump; body field 7 reserved; gate and game both updated, the old version refused.

## Progress

- [11-17-2026] (20:15:37) Built the human answers on the listener: `TunnelListener::endpoint`
  reports the advertised endpoint, `[game.tunnel] max_handshakes` (default 64, 0 refused) caps the
  handshakes before `Hello`, and the error list names `ProtocolError::UnknownCloseReason`.
  `ServerUnreachableNotify` may carry incarnation 0 after `NoResponders`. The connector's
  unreachable publish is still not built; it is a later gate job.
- [11-17-2026] (21:24:45) Review fixes: a handshake slot is released once `HelloOk` is written,
  not when the game takes the `Tunnel`; past the cap a dialer is closed at once and counted in
  `tunnel_handshakes_refused_total` (agent, open question 1); an `advertise` on port 0 is refused
  at load; the default cap is `DEFAULT_MAX_HANDSHAKES`.
- [11-18-2026] (18:20:37) From 031: `TunnelSessionOpen.client_version = 6`, the verified gate
  ticket's client version text, empty for a session detected by cmd id; the game picks its
  `[[dispatch.hotfix]]` entry by it. Schema lock blessed.
- [11-18-2026] (18:21:44) Built two human answers. Host names (038's open question 2):
  `TunnelEndpoint::TcpHost` parses `tcp:<host>:<port>` when the text is not an IP, prints back the
  same, is resolved by `TcpStream::connect` at every dial, carries the pin and TLS like `Tcp`, and
  is refused as a `listen`; `advertise` may name one over an IP listen, port 0 refused as before.
  Oversize frames (030's open question 4): `tunnel::MAX_FRAME` is public and `OutFrame::fits`
  checks a body against it for a receiver count, so the game drops the frame and kicks its
  receivers instead of losing the tunnel. Tests seen failing on `todo!()` stubs first.
- [11-18-2026] (18:29:35) Review fixes: `OutFrame::fits` documents that it models `frames` for one
  receiver and `fanout` for more, since a one-session `fanout` is 6 bytes over what `fits(1)`
  counts. The host name end-to-end test retries its freed port on `AddrInUse` instead of racing
  parallel tests for it.
- [11-18-2026] (23:11:40) Built two human answers. Trace across the tunnel (011's open question
  1): `TunnelSessionOpen.trace_id = 7` carries the gate session's trace, 0 for none; schema lock
  blessed. Client `sent_ms` (031's ping checks): `FrameFlags::SENT_MS` (0x02) on a gate `Data`
  frame puts the head's `sent_ms` as 8 big-endian bytes ahead of the body; `OutFrame.sent_ms` and
  `TunnelEvent::Frame.sent_ms` carry it, `fits` counts it, received `flags` never show the bit,
  and the bit on another frame type or a body under 8 bytes is a protocol error. The tunnel
  protocol version is 2, so a version 1 peer is refused at `tunnel.open` instead of losing the
  tunnel on its first client packet. Tests seen failing before the codec change:
  `a_sent_ms_data_frame_golden_bytes_put_sent_ms_ahead_of_the_body`,
  `decode_rejects_sent_ms_on_a_frame_other_than_data`,
  `decode_rejects_a_sent_ms_data_frame_too_short_for_its_sent_ms`,
  `each_frame_type_round_trips_through_the_codec` (a stamped `Data` and a traced `SessionOpen`
  added), `a_body_with_sent_ms_fits_less_its_eight_bytes`,
  `received_frames_carry_the_gates_sent_ms`, `a_gate_built_before_sent_ms_is_refused`.
  `decode_rejects_unknown_flag_bits` now uses 0x04. No in-game check added here; 031's ping
  checks cover the field end to end.
- [11-18-2026] (23:29:26) Review fixes: `a_session_open_golden_bytes_carry_the_trace_id_in_the_body`
  pins a traced `SessionOpen` frame (tag 0x39, then 8 little-endian bytes); it passed from the
  start, as the codec was already built. The body placement is open question 2.
- [11-18-2026] (23:37:03) Review fixes, docs only: open question 2 states the header option
  as a `TRACE_ID` flag bit built like `SENT_MS`, not a header redesign, and 011 says "header
  flag". In 031 and 054: the highest `total_tick_time` is tracked only while `ping_checks` is
  on (031's open question 4), and with checks on a pinging player is saved every `save_interval`.
- [11-18-2026] (23:56:01) Built open question 2's answer. `FrameFlags::TRACE_ID` (0x04) on a
  gate `SessionOpen` puts the trace as 8 big-endian bytes ahead of the body, the way `SENT_MS`
  does on `Data` (one `split_stamp` reads both); `OutboundBatch::session_open` takes the trace and
  `TunnelEvent::Opened.trace` hands it on. `TunnelSessionOpen.trace_id` is gone and field 7
  reserved, schema lock blessed. The tunnel protocol version is 3, so a version 2 gate is refused
  at `tunnel.open` with `PROTOCOL_MISMATCH`. The gate sends its session's `Context.trace` there
  and the game's `on_session_open` builds the login's `Context` from it. Tests seen failing on
  `todo!()` stubs of the trace encode and decode:
  `a_traced_session_open_golden_bytes_put_the_trace_ahead_of_the_body`,
  `each_frame_type_round_trips_through_the_codec` (a traced and an untraced `SessionOpen`) and
  `received_session_opens_carry_the_gates_trace`. Passed from the start, as the flag checks and
  the version were written before the stubs: the three `decode_rejects` trace tests,
  `an_untraced_session_open_golden_bytes_carry_no_flag_and_no_trace` and
  `a_gate_built_before_the_trace_header_is_refused`. `decode_rejects_unknown_flag_bits` now uses
  0x08. No in-game check added; 011's log check covers the trace end to end.
- [11-19-2026] (00:09:10) Review fix, docs only: 030 and 027 get progress lines naming the new
  `Opened { trace }` and `session_open(.., trace)` shapes their call sites now use.
- [11-21-2026] (13:50:00) From 048's per-sender client mark: `TunnelSessionOpen.protocol_version
  = 8`, the gate session's `Version::name` (027), kept on the player (031) so world-gadget judges a
  client-allocated id by the sender's own version mark. The tunnel protocol version stays 3: an
  older game skips the unknown field and an older gate leaves it empty, which the game reads as
  unknown and judges by the common mark. Test: `each_frame_type_round_trips_through_the_codec`
  carries a `SessionOpen` with the field set. Schema lock blessed.
- [11-22-2026] (11:04:27) Task boxes synced with main: the `connector.rs` task ticked. Its
  `R.node.server.unreachable` publish is built in the gate, not the connector:
  `src/open-shen-gate/src/routing/router.rs` `report_unreachable` for a lost tunnel and
  `routing/login.rs` for `NoResponders` at incarnation 0. Docs only.
- [11-24-2026] (23:16:36) `TransferTarget` gains `enter_reason` (3) and `from_own_home` (4) for a
  return to the own world out of a home (033, R13-1). The gate passes the message through
  unchanged and still routes on `player_uid` alone. Schema lock updated.
- [11-26-2026] (06:26:24] on `fix/world-scene-m6-leftovers` (041's WLD-12): `FrameFlags::RTT` (0x08) puts the
  gate's KCP round trip as a big-endian u32 after `SENT_MS` on a `Data` frame; `OutFrame` and
  `TunnelEvent::Frame` carry `rtt_ms`, `fits` counts both stamps. Tunnel protocol version 4, so a
  version 3 gate is refused at `tunnel.open`. Golden-byte, rejection and fit tests, seen failing
  first, and a listener test refusing a version 3 gate.
- [11-28-2026] (09:32:35) Coverage sweep of the 7 open items against main
  (`docs/plan-sweep-022-018-065-013-061-030-014-008`). No GAP, so no code changed.
  - STALE, the 7 `**In-game:**` items of the Tests list: copies of the checks `docs/CATALOGUE.md`
    holds under PLT-140 to PLT-143, where their state lives (the two-client and `mem` ones are
    ticked there, the rest open; none was run in this task). The list now names the catalogue
    features.
- [12-06-2026] (12:20:05) CAT-4: the all-in-one stalled for 21 s under a load average of about 45
  (no log line from any task), and on resume both ends of the `mem:` tunnel lost on
  `PingTimeout` at the same instant: the peer's pings had stalled too. Liveness now leaves the
  process's own stall out of the silence (Liveness). Test seen failing first:
  `a_stall_of_the_whole_process_past_the_ping_timeout_keeps_both_ends`. A-39 (sessions going
  silent 2 to 3 s after login at `receive_window = 8`) is a KCP window bug, fixed in 005.
