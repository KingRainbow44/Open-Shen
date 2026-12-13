# Human - Gate Session

"Gate decodes"

"Ticket + first-packet fallback, mixed worlds allowed"

"The protobuf library is reflective but *compiled*: a version is included at compile time, then it
is detected at runtime. When protocol data needs to be written to the network, the writing part is
already compiled."

"7.2: add V72 first"

"Tunnel negotiated over broker"

"The goal is to build Open Shen like how Starlight was beginning to be built. Each part is a
component that contributes to the 'wholes' in `src`. The layout is: `src` contains the 'server
binaries' while `crates` contains the underlying code."

---

# Agent - Gate Session

## Scope

Builds the session layer of `src/open-shen-gate` (library plus thin `main.rs`): the UDP socket
loop that drives `open-shen-kcp`, one task per client session, the packet frame codec, the XOR key
states and the switch from region pad to session pad, version detection on the first packet,
decoding client frames to base `Packet`s and encoding base `Packet`s per receiver version,
`UnionCmdNotify` splitting, compressed and chunked frames, rate limits and input validation,
the operator protocol commands (live field remapping and runtime schemas, 007), metrics, and the
gate's process entry. `PingReq` is forwarded to the game like any other command (031 answers it).

Left to other plans: everything a session does with a decoded packet beyond union splitting
(027_GATE_ROUTING: token verification, the seed exchange, login, tunnels, kicks,
transfers, load reports); the KCP protocol (005_KCP); the primitives (004_CRYPTO); the
generated codecs (007, 008); the ticket format (025_DISPATCH).

Human decisions this plan follows, in the ledger's words: the gate detects the version, decodes
to base messages and forwards those, so the game is version-blind; dispatch passes the client
version in the gate ticket, the first packet's cmd id is the fallback and ambiguity is rejected;
players on different versions may share a world, and embedded invoke payloads are decoded and
re-encoded at the gate per receiver; several client versions are supported, as in Starlight; the
installed client is 7.2.0; the broker carries control traffic only, and client packets ride one
tunnel per game server tagged with the session id.

## Depends on

- 005_KCP: `KcpServer` (with `stats` and `rejections`), `KcpConfig` (with `pin_peer_address`),
  `KcpEvent`, `CloseCause` (with `Evicted`), `Conv`, `Transmit`, `Accepting`, `SessionStats` (its
  `peer` is the session's current address, which can change mid-session), `Rejection` (11
  variants, `CheckCode` and `PushTooLong` among them), ordering K1 to K4. Inbound check codes are
  enforced as the client does (005): a check of 0 is accepted, and a push with a wrong non-zero
  check is dropped without an ack and counted under `CheckCode`.
- 004_CRYPTO: `XorPad`, `Ec2b::{for_region, as_bytes, derive_pad}`, `RsaKeys`, `session_pad`,
  `SessionSeed`. `Ec2b::for_region(region)` is the region's key, which every gate and dispatch of
  the region derive alike from its client-internal region id.
- 003_TYPES: `AccountId`, `ClientSeq`, `CloseReason`, `Uid`, `UnixMillis`. 011_TRANSPORT_BROKER:
  `ServerId`.
- 008_PROTO_REPO and 007_PROTOBUF_COMPILER: `Version` (`decode`, `encode`, `kind`, `cmd_id`,
  `origin`, `from_name`, `first_packet_candidates`, `from_client_version`, `ALL`, `remap`,
  `clear_remaps`, `load_schema` behind `open-shen-proto`'s `runtime-schema` feature, which the
  gate's own `runtime-schema` feature enables; compiled versions
  and any loaded at runtime through 007's reflective path), `Packet`, `Packet::to_json`,
  `Packet::unknown_field_numbers` (top-level message only, for the trace line 009 relies on),
  `MessageKind`, `ProtoError`, `detect`, `TicketReading`, `DetectError`, `CmdId`,
  `game::{PacketHead, GetPlayerTokenReq, PingReq, UnionCmdNotify, UnionCmd,
  CombatInvocationsNotify, AbilityInvocationsNotify}` with the payload variants' `argument()` and
  `deliverable_to(origin)`, `LoadReport` and `LoadError` (007), the `ticket` field named in
  008 and 009 (v72 965, v70 986).
- 006_PROTOBUF_RUNTIME: `Message::decode`, `Message::encode`, `DecodeError` (including
  `InvalidEntityId`), `FieldRemap`, `RemapError`, and the JSON inspector (unknown fields as base64)
  behind `Packet::to_json`.
- 031_GAME_LOGIN_SAVE: the game answers every `PingReq` with `PingRsp { retcode 0, seq,
  client_time }` and owns the 120 s ping timeout (`login/ping.rs`).
- 035_ADMIN: calls the gate's protocol operations (below) on every gate of a region.
- 013_TRANSPORT_TUNNEL: `OutFrame`, `OutboundBatch`, `TunnelTx`, `SessionId`, `FrameFlags`
  (`FrameFlags::is_batch_end`). `TunnelEvent::Frame` and `TunnelEvent::Fanout` carry
  `flags: FrameFlags`; the session reads `flags.is_batch_end()` on each to pick the KCP flush.
- 005_KCP: `KcpServer::close_after_flush(conv, reason, deadline)` for `DriverCmd::CloseAfterFlush`
  (027's refusals and game kicks).
- 027_GATE_ROUTING: `Routing` and `LoginFlow` (called from the session task), the tunnel router.
- 025_DISPATCH: `GateTicket::parse(text, &server_public)` and `TicketError`
  (`open-shen-transport/src/ticket.rs`, text `os1:<client_version>:<region>:<sig>`, `sig` by the
  server key), which checks the signature against the server key's public half before reading
  the fields; the advertise keys `gate.advertise_host`, `gate.advertise_port`,
  `gate.advertise_domain`, `gate.max_sessions` are the ones 025 reads. The port follows the rule
  of 013's `TunnelListener::endpoint()`: an unset `advertise_port` is the bound port and an
  `advertise_port` of 0 is refused at load. A wildcard `advertise_host` is refused too, but an
  unset one is `127.0.0.1`, not the bound address as for a tunnel (human, Open questions 1).
  Dispatch reads the gate from node's list (`GateHeartbeatNotify` is retired, 025#6) and derives
  the same region Ec2b itself (004).
- 022_SERVER_FACADE: `ConfigDoc`, `ConfigError`, `open_shen_bootstrap::main(ServiceKind::Gate,
  load_config, run)`, the `run(config, broker, shutdown)` shape, the region from `[server]
  region`, and `CryptoConfig { keys_dir }` from its `[crypto]` section (default `resources/keys`,
  004's layout), and the process metrics recorder behind `/metrics`.
- 011_TRANSPORT_BROKER: the catalogue entries `R.gate.{id}.proto.remap`,
  `R.gate.{id}.proto.clear_remaps` and `R.gate.{id}.proto.load_schema`, which 011 does not list
  yet (messages under Protocol operations).
- Crates: `tokio` (net, sync, time, rt, macros, io-std), `tokio-util` (`CancellationToken`),
  `bytes`, `base64`, `rand`, `thiserror`, `tracing`, `metrics` (workspace, 022); `anyhow` in
  `main.rs` only.

## Design

### Crate layout

```
src/open-shen-gate/
  Cargo.toml           open-shen-proto with its default version features (one codec crate per
                       version, 008: the versions it serves); feature `runtime-schema`, off by
                       default, enables `open-shen-proto/runtime-schema`
  INDEX.md
  src/main.rs          open_shen_bootstrap::main(ServiceKind::Gate, load_config, run)
  src/lib.rs           load_config, run, GateConfig, GateError
  src/config.rs        GateConfig, LimitsConfig, KcpSection
  src/udp.rs           the socket task: UdpSocket + KcpServer
  src/table.rs         SessionTable, SessionHandle, SessionId allocation
  src/session/mod.rs   SessionTask: the per-session loop and its inbox
  src/session/frame.rs Frame codec, FrameError
  src/session/cipher.rs Cipher: inbound and outbound key state
  src/session/detect.rs first-packet version detection
  src/session/inbound.rs decode pipeline, union split, ping
  src/session/outbound.rs encode per version, frame, XOR, send
  src/session/limits.rs RateWindow, Limits
  src/proto_ops.rs     ProtoCommand: live remap and runtime schema, broker service, stdin
  src/routing/         027_GATE_ROUTING
```

### Tasks and channels

```
UdpSocket <-> udp task (KcpServer, conv -> session inbox)
                 |  SessionInput::Client(bytes)          ^ DriverCmd::{Send, Close, CloseAfterFlush}
                 v                                        |
          session task (one per client) ---------------- +
                 |  OutboundBatch                          ^ SessionInput::Tunnel(..)
                 v                                          |
          TunnelTx (027)                          tunnel router task (027)
```

- The udp task owns the socket and the `KcpServer`. It `select!`s over `recv_from` (64 KiB
  buffer), the `DriverCmd` channel and a 10 ms `interval` calling `KcpServer::update`; after each
  it drains `poll_event` and `poll_transmit` (sends with `try_send_to`; a `WouldBlock` drops the
  datagram: KCP resends a segment, never a disconnect frame, whose client then idles out). It
  never awaits anything else until the drain (Process entry).
- One session task per client: on `KcpEvent::Connected` the udp task creates the inbox
  `mpsc::channel::<SessionInput>(1024)`, inserts the session in the table and hands
  `NewSession { handle, inbox }` to `run` over an unbounded channel (KCP's session cap bounds
  it); `run` spawns the session task into its `JoinSet`. Everything a client sends is handled
  in this one task, in KCP order (K1), so per-session order holds end to end. This replaces
  Starlight's `Task.Run` per datagram in `GateServerService.OnReceive`, which lost it.
- The udp task delivers with `try_send`. A full inbox means the session task is stuck; the udp task
  closes that conv with `CloseReason::ServerKick` (agent) instead of waiting, so one slow session
  never delays the socket. On every `KcpEvent::Closed` it also cancels the handle's `gone` token,
  so a session whose inbox had no room for `Transport(cause)` still ends once it has drained.
- Session tasks send `DriverCmd`s on one shared `mpsc::channel(8192)` with an awaited `send`: a
  session waiting there blocks only itself.
- The tunnel router (027) delivers to session inboxes with `try_send` and treats a full inbox as
  `CloseReason::WaitSndMax`, as 013's backpressure rule requires.

```rust
pub(crate) enum SessionInput {
    Client(Vec<u8>),                  // one KCP message, still XORed
    Transport(CloseCause),            // KcpEvent::Closed for this conv
    Tunnel(TunnelInput),              // 027
    Kick(CloseReason),                // 027: account ban or delete before routing
}

pub(crate) enum DriverCmd {
    Send { conv: Conv, message: Vec<u8>, flush: Flush },
    Close { conv: Conv, reason: CloseReason },
    /// 005's `close_after_flush`: closes once every queued segment is acked, or at `deadline`.
    CloseAfterFlush { conv: Conv, reason: CloseReason, deadline: Instant },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Flush { Now, NextTick }
```

### Session table

```rust
pub struct SessionTable { inner: RwLock<HashMap<SessionId, Arc<SessionHandle>>>, next: AtomicU32 }

pub struct SessionHandle {
    pub id: SessionId,
    pub conv: Conv,
    peer: Mutex<SocketAddr>,              // std Mutex; written by the udp task, see below
    pub inbox: mpsc::Sender<SessionInput>,
    pub version: OnceLock<Version>,       // set once by detection
    pub uid: OnceLock<Uid>,               // set once by 027 after the token check
    pub account: OnceLock<AccountId>,     // set once by 027 after sdk verified the token
    game: AtomicU32,                      // read and written only through the accessors below
    pub(crate) gone: CancellationToken,   // cancelled by the udp task when KCP closes the conv
}

impl SessionHandle {
    /// The client's current address, which KCP may move mid-session (005).
    pub fn peer(&self) -> SocketAddr;
    pub(crate) fn set_peer(&self, peer: SocketAddr);
    /// The routed game (027); the stored 0 means none, `ServerId` is never 0.
    pub fn game(&self) -> Option<ServerId>;
    pub fn set_game(&self, game: Option<ServerId>);
}

impl SessionTable {
    pub(crate) fn insert(self: &Arc<Self>, conv: Conv, peer: SocketAddr,
        inbox: mpsc::Sender<SessionInput>) -> SessionLease;
    pub fn get(&self, id: SessionId) -> Option<Arc<SessionHandle>>;
    pub fn len(&self) -> usize;
    /// The live session count, changed on every insert and lease drop, for 027's load report.
    pub fn load(&self) -> watch::Receiver<usize>;
    pub fn snapshot(&self) -> Vec<Arc<SessionHandle>>;
}

/// Derefs to the `Arc<SessionHandle>`; dropping it removes the entry and moves the gauge.
pub(crate) struct SessionLease { table: Arc<SessionTable>, handle: Arc<SessionHandle> }
```

The entry is a lease (rust.md's RAII rule): `NewSession` carries it to the session task, whose
`SessionCore` holds it, so a session task that panics, or a `NewSession` nobody spawned, still
leaves the table and the `open_shen_gate_sessions` gauge. There is no public `remove`. The load
watch is sent under the table's write lock, so its values never arrive out of order; the gauge
moves after the lock drops.

`SessionId` is a counter from 1 per gate incarnation, skipping 0 and ids still in the table on wrap
(agent). It is not the conv: the conv is a random anti-spoofing value the client sees, the session
id is what game servers see (013). std `RwLock`, never held across an await.

The peer address is never taken from `KcpEvent::Connected` and kept: a session's address can
change mid-session (005 follows the official rule and moves it to each accepted datagram's
source). Before delivering each `Message`, the udp task reads `KcpServer::stats(conv).peer` and
calls `set_peer`, so `peer()` is the address of the latest accepted datagram; `insert` takes the
`Connected` address only as the value before the first message. 027's `client_ip` and every log
line that names the peer read `peer()`.

### Configuration

```toml
[gate]
listen = "0.0.0.0:22102"          # UDP bind
advertise_host = "127.0.0.1"      # what dispatch hands clients (027 reports it); not a wildcard
# advertise_port = 22102          # unset: the bound port; 0 is refused at load
# advertise_domain = "gate.example.org"   # set: replaces the host, as 025 reads it
max_sessions = 10000
log_packets = false               # true: debug! every decoded message both ways, as JSON
strict_seed_exchange = false      # false: official multi-block, zero-filled seed decrypt (004);
                                  # true: one RSA block and an 8-byte client seed only

[gate.kcp]                        # KcpConfig (005)
mtu = 1200                        # the 7.2 client's MTU, recovered (005)
send_window = 256
receive_window = 256
idle_timeout_ms = 30000
connects_per_second_per_ip = 50   # official KcpServerMgrBase default
wait_snd_max = 10000              # segments, official KcpServerMgrBase default
pin_peer_address = false          # true refuses a datagram from a new address (005)
cap_push_length = false           # true caps a push at the session's mss: mtu - 32 Checked,
                                  # mtu - 28 Plain (005)
# max_pending_sessions = 1000     # unset (official); set caps sessions not yet past their
                                  # first segment (005), example below
evict_oldest_pending = false      # true: at a session cap, a connect evicts the oldest pending
                                  # session (005)

[gate.limits]                     # one KCP message is capped by [gate.kcp], below
max_head_bytes = 1024             # PacketHead
packets_per_window = 500          # client frames, unions counted once; official max_count
window_ms = 5000                  # official check_interval
close_on_packet_flood = false     # true closes a flooding session (stricter than official)
# [gate.limits.cmd_frequency.EvtDoSkillSuccNotify]  # official CmdFrequencyConfig, none by default
# frequency_limit = 0             # packets a second; 0 is off; over it only logs
# discard_packet_freq_limit = 0   # over it drops the command
# disconnect_freq_limit = 0       # over it closes PacketFreqTooHigh
max_union_entries = 512
bad_frames_before_close = 8       # consecutive
token_deadline_ms = 30000         # connect -> GetPlayerTokenReq
login_deadline_ms = 30000         # GetPlayerTokenRsp -> PlayerLoginReq
```

```rust
#[derive(Clone, Debug, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct GateConfig {
    pub listen: SocketAddr,
    pub advertise_host: IpAddr,
    pub advertise_port: Option<u16>,     // 0 refused at load
    pub advertise_domain: Option<String>,
    pub max_sessions: usize,
    pub log_packets: bool,
    pub strict_seed_exchange: bool,
    pub kcp: KcpSection,
    pub limits: LimitsConfig,
    #[serde(skip)]
    pub keys_dir: PathBuf,               // `[crypto] keys_dir`, set by `load_config`
}

impl GateConfig {
    /// Node's `kcp` endpoint: `ip:port`, `[v6]:port` or `name:port`, the bound port when unset.
    pub fn kcp_endpoint(&self, bound: SocketAddr) -> String;
}

/// 005's ceiling for one KCP message we send: `(receive_window - 1) * (mtu - 32)`, 297 840 by default.
pub fn max_message_bytes(kcp: &KcpSection) -> usize;

/// The largest client message, 256 full `Plain` fragments at any window: 300 032 by default.
pub fn max_inbound_bytes(kcp: &KcpSection) -> usize;
```

`load_config` also refuses `receive_window` under 2 (no room for a message), a `send_window` of
0 (no segment ever sent), `window_ms` of 0 (the rate limit off), `packets_per_window` of 0
(every window a flood), `token_deadline_ms` of 0 (every session closed), `max_head_bytes` of 0
(every client frame dropped) and `bad_frames_before_close` of 0.

`Default` gives the values in the TOML above, so an empty `[gate]` section is valid (022);
`LimitsConfig` and `KcpSection` take the same attributes. `KcpSection` holds one field per
`[gate.kcp]` key and maps onto 005's `KcpConfig` field for field, `cap_push_length: bool`,
`max_pending_sessions: Option<usize>` and `evict_oldest_pending: bool` included.
`strict_seed_exchange`, `pin_peer_address`, `cap_push_length`, `max_pending_sessions` and
`evict_oldest_pending` are stricter than official, so they are off or unset by default (001
principle 3).

Example of the spoofed-connect guard (005): with `max_sessions = 10000`,

```toml
[gate.kcp]
max_pending_sessions = 1000       # at most 1000 sessions that have sent no segment yet
evict_oldest_pending = true       # the 1001st connect evicts the oldest of them
```

keeps a flood of spoofed connects to 1000 half-open sessions, so it never fills the 10 000 a real
client needs a slot in; without `evict_oldest_pending` the 1001st connect, a real client's
included, is dropped until a pending session sends its first segment or idles out.

`[crypto] keys_dir` (004) and `[server] region` (022) are read too; the region name is the
client-internal region id, and `Ec2b::for_region(server.region)` is the region's key. No Ec2b key
or seed exists in `[gate]`. `packets_per_window` and `window_ms` are official
`Root.PacketConf` `max_count` and `check_interval` defaults (500 per 5000 ms, hk4e-sources
`config.cpp`). The other limits are agent picks; they stay at these values until the in-game
checks have measured real peaks, and are then tightened from the peak body sizes the gate logs.
The peak frame rate is logged and exported to show how close real traffic comes to the official
limit.

### Frame codec (`frame.rs`)

All integers big-endian:

```
offset      size      field
0           2         head magic 0x4567
2           2         cmd id
4           2         head length h
6           4         body length b
10          h         PacketHead (protobuf, shared numbering)
10+h        b         body (protobuf, version numbering)
10+h+b      2         tail magic 0x89AB
total 12 + h + b
```

```rust
pub(crate) const HEAD_MAGIC: u16 = 0x4567;
pub(crate) const TAIL_MAGIC: u16 = 0x89AB;

pub(crate) struct Frame<'a> { pub cmd_id: CmdId, pub head: &'a [u8], pub body: &'a [u8] }

impl<'a> Frame<'a> {
    pub fn parse(message: &'a [u8], limits: &LimitsConfig) -> Result<Self, FrameError>;
}

pub(crate) fn write_frame(cmd_id: CmdId, head: &[u8], body: &[u8], out: &mut Vec<u8>);

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub(crate) enum FrameError {
    #[error("{0} bytes, under the 12 byte frame")]
    TooShort(usize),
    #[error("head magic {0:#06x}")]
    HeadMagic(u16),
    #[error("tail magic {0:#06x}")]
    TailMagic(u16),
    #[error("lengths declare {declared} bytes, message has {actual}")]
    Length { declared: u64, actual: usize },   // u64: 12 + h + b wraps a 32-bit usize
    #[error("head of {0} bytes over the limit")]
    HeadTooLarge(u16),
}
```

One KCP message is exactly one frame; trailing bytes are a `Length` error (Starlight's
`GamePacket` rule; the official packet parser agrees). Golden frame for the tests: cmd id 26605,
empty head, body `08 01`: `45 67 67 ed 00 00 00 00 00 02 08 01 89 ab`.

### Keys (`cipher.rs`)

```rust
pub(crate) struct Cipher {
    region: XorPad,                   // the region's Ec2b pad, derived once, shared by sessions
    session: Option<XorPad>,
    inbound: InboundKey,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum InboundKey { Region, Staged, Session }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OutboundKey { Region, Current }

impl Cipher {
    pub fn new(region: XorPad) -> Self;
    /// Decrypts in place and returns the parsed frame, trying the fallback key when allowed.
    pub fn open<'a>(&mut self, message: &'a mut [u8], limits: &LimitsConfig)
        -> Result<Frame<'a>, FrameError>;
    pub fn seal(&self, frame: &mut [u8], key: OutboundKey);
    /// Outbound `Current` moves at once, inbound on the first frame that opens under the pad.
    pub fn switch_to_session(&mut self, pad: XorPad);
}
```

- Before the switch every frame, both ways, uses the region pad.
- 027 sends `GetPlayerTokenRsp` with `OutboundKey::Region`, then calls
  `switch_to_session(session_pad(seed))`. From then on outbound `Current` is the session pad:
  KCP delivers in order, so every frame queued after the response reaches the client after it,
  when the client has already switched. This is the official order: `onGetPlayerTokenRsp` sets
  the session key before the response goes out, and `PlayerSession::sendPacket` seals the token
  response alone with the first-packet key and every later frame with the session key
  (hk4e-sources). `OutboundKey::Region` stays the region pad.
- Inbound is staged (`InboundKey::Staged`): the client's frames sent before it processed the
  response are still under the region pad. Inbound parses the whole frame under the region pad
  first and, only when that parse fails, under the staged pad; the head magic alone is not
  enough, since two pads share their first two bytes once in 65 536 seeds, and a session frame
  read under the region pad would then fail and never move the key.
- The first frame that parses under the staged pad makes it the inbound pad
  (`InboundKey::Session`), and the region pad is never tried again. A frame that fails to parse
  never moves the inbound key, and `switch_to_session` once a session pad is set changes nothing
  (a repeated token response cannot bring the region pad back or swap the pad under frames
  already sealed).
  A frame that opens under neither is a `FrameError` as before (agent, following Starlight
  (kitkat-multiverse); AstaPS tries both keys on every frame for the whole session, which hides
  real key bugs). Starlight (kitkat-multiverse) also holds its outbound key until the client's
  first frame under the new pad; the official order above wins (001 principle 1).

### Inbound pipeline (`inbound.rs`)

The pipeline is a plain function over the session's own state; it returns what to do and never
calls routing itself, so it is tested without a routing layer:

```rust
pub(crate) enum InboundAction {
    Forward(Packet, ClientSeq),          // the session task hands it to routing.on_client_packet
    Close(CloseReason),
    Drop(DropReason),                    // the `frames_dropped_total` label
}

pub(crate) fn process_inbound(core: &mut SessionCore, message: Vec<u8>, now: Instant)
    -> Vec<InboundAction>;               // a union yields one action per entry, in order
```

For each `SessionInput::Client(message)`, in order:

1. `message.len() > max_inbound_bytes(&kcp)`: drop, throttled `warn!` (the official gate logs
   "Packet is too large" and keeps the session). The cap is `256 * (mtu - 28)`, the most an
   honest client's 256 `Plain` fragments carry, whatever `receive_window` is (agent): 005 hands on
   a client message of more fragments than the window (A-39), and the 7.2 client sends a 9355-byte
   `ClientAbilityChangeNotify` right after login. The official gate's own `packet_recv_max_size`
   is 0 by default, no cap past KCP's.
2. `cipher.open`. A `FrameError` drops the frame with throttled `debug!`;
   `bad_frames_before_close` in a row closes with `CloseReason::ServerKick` (agent).
3. `PacketHead::decode(head)`; failure drops the frame like step 2.
4. Rate: `RateWindow::hit(now)` counts the frame, as official `checkRecvPacketFreqLimit` counts
   each packet `createPacket` parsed. A window opens on its first frame and is judged when a frame
   lands more than `window_ms` after its start, that frame included: more than
   `packets_per_window * elapsed / window_ms` is a flood, and the count restarts. Official logs
   a flood, reports it to the game (`PacketFreqencyExceedNotify`, which the game only logs) and
   sends the client a `ServerLogNotify`, and keeps the session; it also keeps the old start, so
   the next frame opens a fresh window. The gate `warn!`s, sends the client a `ServerLogNotify`
   (`LOG_LEVEL_ERROR`, official's "Packet recv frequency exceeds max! uid:<uid>, Packet Count:<n>
   in <ms>ms"; agent: without official's time stamp and per-command counts, which the client only
   logs) ahead of the judging frame, and keeps the session; with `close_on_packet_flood`
   (stricter than official, off; Open questions) it closes with `CloseReason::PacketFreqTooHigh`
   after the notify. Per-command limits run
   after decode (step 7), on the outer command only, as official `checkSinglePacketFreqLimit`:
   `CmdWindows::hit` counts the command in its own `window_ms` window, drops it inside the window
   once the count passes the pro-rated discard rate, and the first one past the window's end
   judges it: over the disconnect rate closes `PacketFreqTooHigh`, over the discard rate drops,
   over `frequency_limit` only `warn!`s. The rows are `[gate.limits.cmd_frequency.<Command>]`,
   none by default (079#gate-per-command-frequency-limits); a drop counts as `cmd_frequency`.
5. `head.decompressed_len > 0` or `head.total_chunks_count > 1`: compressed or chunked (below).
   Drop, count, throttled `warn!` naming the cmd id. `head.flags != 0`: `trace!` the value.
6. No version yet: version detection (below). It consumes the frame.
7. `version.decode(cmd_id, body)`:
   - `UnknownCmdId`: drop at throttled `debug!` (a command the schema does not have yet).
   - `Decode`: drop at throttled `warn!` naming kind and version, counted as `decode`. An entity
     id that does not fit the version's layout (`DecodeError::InvalidEntityId`, 006) is one of
     these.
8. `trace!("unknown fields in {kind:?}: {numbers:?}")` when `Packet::unknown_field_numbers` is
   non-empty (the line 009's checks grep for).
9. `ClientSeq(head.client_sequence_id)`; with `log_packets` on, `debug!(dir = "C>S", kind =
   ?kind, cmd_id, len, body)` with `body` = `packet.to_json()` (006's inspector, unknown fields
   as base64), union entries with `union = true`; then by kind:
   - `UnionCmdNotify`: split (below); each inner packet re-enters at this step.
   - anything else, `PingReq` included: `Forward(packet, client_seq)`; the session task passes it
     to `routing.on_client_packet` (027).

Step 4 counts a union once, as official does: its gate never splits one.

### Version detection (`detect.rs`)

The first frame of a session, under the region pad:

1. `candidates = Version::first_packet_candidates(cmd_id)`; empty means the client did not open
   with `GetPlayerTokenReq`: close with `CloseReason::LoginUnfinished` (the official gate's answer
   to any other first command, reason 8). A `PingReq` before the token is such a first command
   and closes the session the same way (no version to decode it with; 008 lists only
   `GetPlayerTokenReq` as a first packet).
2. For each candidate, `candidate.decode(cmd_id, body)`; keep those that decode to
   `Packet::GetPlayerTokenReq`.
3. For each survivor, read `ticket` (`os1:<client_version>:<region>:<sig>`): empty means
   `TicketReading.ticket = None`; otherwise `GateTicket::parse(text, &server_public)` (025) and
   `Version::from_client_version(&ticket.client_version)`. Any `TicketError` (a signature that
   does not verify included) and a ticket for another region give `ticket = None` with a
   throttled `warn!` (025). A broken or missing ticket therefore falls back to the cmd id and
   never rejects: a bad ticket only hurts its sender.
4. `detect(cmd_id, &readings)`; `Err` closes with `LoginUnfinished` and a `warn!` naming the peer
   and the `DetectError`.
5. `handle.version.set(version)`; the session span gains `version`; the decoded
   `GetPlayerTokenReq` goes to 027 as in step 9. `detect_version` returns
   `Detected { version, by: DetectedBy::{Ticket, CmdId}, packet }`, and the `info!` naming the
   version names `by` too, which the first in-game check reads.

The ticket is signed by dispatch with the server key (025) and the gate verifies it with the key's
public half from `crypto.keys_dir`, so a ticket the gate reads was issued by this deployment. A
client that strips or forges it still only falls back to the cmd id.

### Union splitting

`UnionCmdNotify { cmd_list: [UnionCmd { message_id, body }] }`, where `message_id` is a cmd id in
the client's version and `body` is in that version's numbering (008 leaves the split to the gate):

- More than `max_union_entries` entries: drop the whole union, throttled `warn!`. The count is
  read after the union decodes: counting `cmd_list` on the wire first would need the raw protobuf
  reader and each version's field number in the gate, and the decode is bounded by the message
  ceiling anyway.
- Each entry: `version.decode(CmdId(message_id), &body)`, then step 9 with the outer `ClientSeq`.
  A failing entry is dropped with throttled `debug!`; the rest still go, in list order.
- An entry that is itself a `UnionCmdNotify`, a `GetPlayerTokenReq` or a `PingReq` is dropped
  (agent: no nesting, no login or ping through a union).

### Ping

The gate never answers `PingReq` (human: "Forward every `PingReq`"). Every decoded ping is
forwarded like any other command and the game answers `PingRsp { retcode 0, seq, client_time }`
and owns the 120 s ping timeout (031 `login/ping.rs`, the official `PlayerMiscHandler::onPingReq`
and `Player::onPingReq`). What the gate cannot route yet is 027's: a ping before `PlayerLoginReq`
is dropped with the other early packets, and one during a transfer is dropped like any client
packet there. The game drops a ping that reaches it while the player is still logging in (031).
RTT for 027 comes from `SessionStats::srtt`. The UDP driver stores each delivery's `srtt` on the
`SessionHandle`, and a forwarded `PingReq` or `SceneInitFinishReq` carries it to the game as the
tunnel's `rtt_ms` when it is not 0 (official `PlayerSession::onRecv`'s `setExt(1, rtt)`, 041's
route start).

### Outbound (`outbound.rs`)

```rust
pub(crate) struct Outbound<'s> { session: &'s mut SessionCore }

impl Outbound<'_> {
    /// Encodes a base packet for this session's version and queues it on the session.
    pub fn send(&mut self, packet: &Packet, client_seq: ClientSeq, flush: Flush,
        key: OutboundKey) -> Result<(), SessionError>;
    /// Queues a body another task already encoded for this session's version (fan-out, 027).
    pub fn send_encoded(
        &mut self, cmd_id: CmdId, body: &[u8], client_seq: ClientSeq, flush: Flush,
    ) -> Result<(), SessionError>;
    /// 027's token step 6; frames queued before it go out under the region pad, later ones
    /// under the session pad.
    pub fn switch_to_session(&mut self, pad: XorPad);
    /// `DriverCmd::CloseAfterFlush`, queued behind the frames before it (027's refusals, kicks);
    /// only the first call counts, and a later immediate close keeps its reason.
    pub fn close_after_flush(&mut self, reason: CloseReason, deadline: Instant);
    /// `None` until detection; 027 asks `version.cmd_id(kind)` whether the client has a message.
    pub fn version(&self) -> Option<Version>;
    /// uid, account, `peer()` and `set_game` for 027's handlers.
    pub fn handle(&self) -> &SessionHandle;
}

impl SessionCore {
    /// Sends the queued `DriverCmd`s in order with the awaited send; `DriverGone` ends the task.
    pub async fn flush_queued(&mut self) -> Result<(), SessionError>;
}

/// Counts and logs the invoke entries `version`'s encoder will leave out of `packet`.
pub(crate) fn count_left_out(packet: &Packet, version: Version);
```

1. `version.encode(packet, &mut body)` gives the cmd id. `NotInVersion` drops the packet with a
   throttled `warn!` naming kind and version: the game sent something this client cannot receive.
   Before it, for `CombatInvocationsNotify` and `AbilityInvocationsNotify`,
   `count_left_out(packet, version)` counts each entry that is not
   `deliverable_to(version.origin())` (a `Raw` payload decoded under another version, which 007's encoder leaves out) in
   `open_shen_gate_raw_invoke_dropped_total` by version and argument, with a `warn!` throttled per
   argument naming it: that list is the payload mappings the base schema still lacks (008). 027's
   fan-out calls the same function once per version group.
2. Head: `PacketHead { client_sequence_id, sent_ms: UnixMillis::now(), ..Default }`, encoded with
   the shared codec.
3. With `log_packets` on, `debug!(dir = "S>C", kind = ?kind, cmd_id, len, body)` with
   `packet.to_json()` as inbound (`send_encoded` logs the cmd id and length only, having no
   `Packet`); then
   `chunk::plain_frames` (the frame itself, or its chunk frames past the KCP limit: Compressed
   and chunked frames), each through
   `cipher.seal(frame, key)`, `DriverCmd::Send { conv, message, flush }` pushed on the session's
   queue. 027's handlers are sync and get `&mut Outbound`; the session task calls
   `flush_queued` after every `select!` arm, so the awaited send on the driver channel still
   blocks only this session and the frames keep the order the handler wrote them in.
4. Frames arriving from the tunnel with `flags.is_batch_end()` use `Flush::Now`, the rest
   `NextTick`; the 10 ms update flushes them anyway.
5. Track the largest encoded body per `MessageKind`; a new maximum logs at `debug!`, so 013's
   8 MiB frame cap can be checked against it.

The udp task maps `KcpError::MessageTooLarge` from `KcpServer::send` to an `error!` naming the
conv and the size (the frame is sealed by then, so the kind is the session's `log_packets` line),
and closes that session with `CloseReason::ServerKick`: a silently dropped notify leaves the
client waiting forever. Chunking (Compressed and chunked frames) keeps every frame the session
queues under the limit, so this stays a guard.

### Mixed versions and builds

- Clients on different versions share a world, and gates and games built from different protocol
  revisions share one tunnel (008's stable command ids, 013). A `Data` or `DataFanout` frame whose
  message kind this build lacks never reaches a session: 013 drops it with a throttled `warn!`
  and counts it in `tunnel_unknown_kind_total`; the session and the tunnel stay open.
- Entity ids are version-neutral on the tunnel (003). The per-version shift runs in the gate's
  version codecs: in `version.decode` on every client frame, and in `version.encode` on every
  `Data` and `DataFanout` frame on the way out, once for each target version (027's fan-out
  encodes once per distinct version among its targets). The gate has no shift code of its own.
- Typed invoke payloads are re-numbered by the same encoders; `Raw` ones reach only receivers on
  the version they were decoded under, and each one left out is counted (Outbound, step 1).

### Compressed and chunked frames

What is known about 7.x: `PacketHead` carries `flags = 7`, `decompressed_len = 8`, `chunk_id = 9`
and `total_chunks_count = 10` (Starlight-Protocol `Starlight.Protocol.Base/extra.proto`), and a
body whose head has `decompressed_len > 0` is compressed. Community proxy research outside the
allowed reference list identifies the codec as Oodle Network (the OodleNetwork1 TCP variant with a
shared dictionary); it is not verified here. Chunking splits one large message across frames with
`chunk_id` and `total_chunks_count`; the reassembly rule is not documented anywhere local.

Recovered from the 7.2 client by static analysis (009, 11-27-2026 15:18:19 entry):

- The client never compresses or chunks what it sends. Its frame writer writes each message
  whole as one frame, the body straight from the message's own encoder, and its send path never
  sets `decompressed_len`, `chunk_id` or `total_chunks_count`, so all three go out as 0. A frame
  over 299 999 bytes is not sent at all. Inbound reassembly and decompression are therefore never
  needed; step 5's drop only guards against a client that is not the 7.2 one.
- The client reads both from the server: a frame whose `total_chunks_count` is not 0 has its body
  parsed as one fixed message class instead of the cmd id's, and one whose `decompressed_len` is
  not 0 is decoded with a shared-dictionary decoder of the Oodle Network TCP shape into a buffer
  of that size. The chunk reassembly behind the first is recovered below (12-03-2026).

Recovered from the 7.2 client by static analysis (12-03-2026): how it reads a chunked server
message.

- **A chunk frame** is an ordinary frame (`0x4567`, cmd id, head, body, `0x89AB`, under the
  session key) whose head carries `total_chunks_count` (10) non-zero. The frame reader
  (0x14A44D6F0) then parses the body as the fixed chunk class (`PFAJAKFPHGJ`), whose one field
  is `bytes` at 1, instead of the cmd id's class. Compression still applies first: a chunk frame
  whose head has `decompressed_len` set is decoded before that parse.
- **Every chunk frame needs `total_chunks_count` set.** The session's receive path
  (0x147E04260) hands a frame to the reassembler only while its head's count is non-zero; a later
  part with 0 there is parsed as a whole message of its cmd id.
- **Order** (the per-session reassembler `GKJAMJKBEBG`, 0x1482ACCC0): with nothing pending, a
  part must carry `chunk_id` (9) 0; it opens the assembly with the head's count as the total, its
  frame cmd id, its bytes and 1 as the next expected id. Each later part must carry exactly the
  next `chunk_id` (0, 1, 2 and so on, no gaps or repeats) and the same frame cmd id; only the
  first part's count is read. Any other part reports client error 4010 and drops the assembly.
  The opening part never completes it, so a count of 1 never delivers: a chunked message has 2
  parts or more.
- **Reassembly** (0x1482AC710): when the next expected id reaches the total, the parts' bytes are
  joined in order into one buffer of their summed length, which goes back through the same frame
  reader with the session key's XOR skipped (the reassembler's callback is the session's
  `BIGOAENHFEK`, its bool argument set). So the joined bytes are a whole plain frame of their
  own: `0x4567`, the real message's cmd id, its head and body, `0x89AB`. That inner frame's head
  may compress its body like any frame. The outer frames' cmd id only has to match between
  parts; the inner message's own cmd id is the natural value.
- **Split size:** the client sets none. The gate picks the part size so that each chunk frame
  stays under the KCP message limit (005); no cap on the joined size is read.

Outbound chunking (`session/chunk.rs`), built from that rule:

```rust
/// The plain frames for one message: itself when it fits `max_message_bytes`, else its chunks.
pub(crate) fn plain_frames(cmd_id: CmdId, head: &PacketHead, body: &[u8], max_message_bytes: usize)
    -> Vec<Vec<u8>>;
```

- A frame of at most `max_message_bytes` (`GateShared`, `config::max_message_bytes`) goes out
  whole and unchanged.
- A longer one is written whole as the plain inner frame (real cmd id, the head, the body, no
  XOR), cut into parts, and each part framed as a chunk frame: the same cmd id, the inner head
  with `chunk_id` from 0 and `total_chunks_count` set to the part count (agent: the inner head's
  seq and `sent_ms` ride along, since the outer heads are never read past the chunk fields), the
  chunk class body (`bytes` at 1). Each chunk frame is then sealed under the outbound key like
  any frame, and queued in order with the message's `Flush`.
- Part size: `max_message_bytes` less the frame overhead, the head with both chunk fields at the
  inner frame's length (no part count can pass it) and the `bytes` tag and length. Every chunk
  frame is then at most the limit, and a frame over the limit always gives 2 parts or more.
- Tests (`chunk.rs`): a fitting frame is unchanged, the split stays under the limit, ids run
  from 0 with the count on every part, the parts rejoin into the inner frame, golden bytes of a
  small split; `outbound.rs`: a message over the limit is queued as sealed chunk frames.

The gate never compresses outbound frames (`decompressed_len = 0`):

- No Rust Oodle decoder exists, and Oodle is proprietary; none of the reference servers decode
  compressed client frames, and AstaPS logs in with the 7.2 client without doing so.
- It drops inbound compressed or chunked frames with a counter (step 5), which stays at 0 with
  the 7.2 client.

### Protocol operations (`proto_ops.rs`)

The operator side of 007's reflective path (human: "Build them in"): a live field-number remap,
clearing it, and loading `.proto` files for a version at runtime. Loading reuses protox (007),
so it is behind the gate's own `runtime-schema` feature, off by default (human ruling): a default
gate links no prost, and its `LoadSchema` is refused with `ProtoOpError::NotBuilt`. The feature
enables `open-shen-proto/runtime-schema` (008), the only crate path to 007's `runtime`.

```rust
pub(crate) enum ProtoCommand {
    /// `Version::remap`.
    Remap { version: Version, entries: Vec<RemapEntry> },
    /// `Version::clear_remaps`; also drops a loaded schema (007).
    ClearRemaps { version: Version },
    /// `Version::load_schema`; `dir` is a path on the gate's host.
    LoadSchema { version: Version, dir: PathBuf },
}

/// A base message name, one of its field names and the wire number it moves to.
pub(crate) struct RemapEntry { pub message: String, pub field: String, pub number: u32 }

/// Applies the command; `Ok` carries the load report's warnings, empty for the other two.
pub(crate) fn run_proto_command(command: &ProtoCommand) -> Result<Vec<String>, ProtoOpError>;

/// One stdin line in one of the three forms below.
pub(crate) fn parse_line(line: &str) -> Result<ProtoCommand, ProtoOpError>;

#[derive(Debug, thiserror::Error)]
pub(crate) enum ProtoOpError {
    #[error("no enabled version {0:?}")]
    UnknownVersion(String),
    #[error("field number {0} is outside 1 to 2^29 - 1")]
    FieldNumber(u32),                    // 0 would drop the field, above 2^29 - 1 breaks the tag
    #[error("remap: {0}")]
    Remap(#[from] RemapError),
    #[error("schema: {0}")]
    Load(#[from] LoadError),
    #[error("runtime schema loading is not built into this gate (feature runtime-schema)")]
    NotBuilt,
    #[error("usage:\n{USAGE}")]
    Usage,                               // a stdin line in none of the three forms
}
```

Two front ends call `run_proto_command`, and each call logs at `info!` with the command and its
outcome:

- Broker, for 035: `R.gate.{id}.proto.remap`, `R.gate.{id}.proto.clear_remaps` and
  `R.gate.{id}.proto.load_schema`, one rpc per gate instance, in `gate.proto`
  (open-shen-transport):

  ```proto
  message FieldRemapEntry { string message = 1; string field = 2; uint32 number = 3; }
  message ProtoRemapReq { string version = 1; repeated FieldRemapEntry entries = 2; }
  message ProtoRemapRsp { int32 retcode = 1; string error = 2; }
  message ProtoClearRemapsReq { string version = 1; }
  message ProtoClearRemapsRsp { int32 retcode = 1; string error = 2; }
  message ProtoLoadSchemaReq { string version = 1; string dir = 2; }
  message ProtoLoadSchemaRsp { int32 retcode = 1; string error = 2; repeated string warnings = 3; }
  ```

  `version` is the manifest name (`v72`, `Version::from_name`); `retcode` is 0, or
  `Retcode::FAIL` with `error` the `ProtoOpError` text. 035 sends each to every gate of the region
  that node lists, so all gates read the same numbering.
- Stdin, one command per line: `proto remap <version> <Message>.<field>=<number> ...`,
  `proto clear <version>`, `proto load <version> <dir>`. Anything else prints the three forms.
  End of input (Compose gives no stdin) ends the reader quietly. The reader is a plain thread,
  not a task: a tokio stdin read blocked on a terminal would hold up the runtime's exit. A gate
  started in the background of an interactive shell (`open-shen-gate &`) is stopped by SIGTTIN on
  that read; start it with `< /dev/null` there (agent: no `libc` dependency to check for a
  foreground terminal).

A remap or a loaded schema lives in the process and is gone after a restart; what it proves
belongs in the protocol repository (009's overrides).

### Limits and validation

| Boundary | Rule | On violation |
|---|---|---|
| Datagram | 005: handshake, conv, token, peer, connect budget, table size | dropped in KCP |
| KCP message in | `max_inbound_bytes(&kcp)` | frame dropped |
| KCP message out | `max_message_bytes(&kcp)` | close `ServerKick`, `error!` |
| Rate | `packets_per_window` per `window_ms` window, judged at its end, unions counted once | `warn!`; with `close_on_packet_flood`, close `PacketFreqTooHigh` |
| Frame | magics, lengths, `max_head_bytes` | dropped; repeated: close `ServerKick` |
| First frame | must be `GetPlayerTokenReq` of an enabled version | close `LoginUnfinished` |
| Deadlines | `token_deadline_ms`, `login_deadline_ms` (027 arms it) | close `LoginUnfinished` |
| Decode | command known in the session's version and decodable | dropped |
| Command rate | `[gate.limits.cmd_frequency]` rows per `window_ms`, outer command only | log, drop, or close `PacketFreqTooHigh` |
| Union | `max_union_entries`, no nesting | dropped |
| Outbound | command exists in the receiver's version | dropped, `warn!` |
| Session inbox | 1024 entries | close `ServerKick` (from udp) or `WaitSndMax` (from tunnel) |
| KCP send queue | `wait_snd_max` (005) | close `WaitSndMax` |

Field-level checks of login packets (token lengths, a second `GetPlayerTokenReq`) are 027's.

### Metrics

Recorded through the `metrics` facade and exported by the bootstrap's `/metrics` (022), named
under 022's rules (`open_shen_gate_*`). Labels are bounded: no session id, uid, peer or cmd id.

| Name | Kind | Labels | Measures |
|---|---|---|---|
| `open_shen_gate_sessions` | gauge | version | live sessions |
| `open_shen_gate_frames_total` | counter | dir, version | frames decoded (`C>S`) and sent (`S>C`), union entries included |
| `open_shen_gate_frames_dropped_total` | counter | reason | `too_large`, `frame`, `head`, `compressed`, `chunked`, `unknown_cmd`, `decode` (`InvalidEntityId` included), `not_in_version`, `union`, `cmd_frequency` |
| `open_shen_gate_raw_invoke_dropped_total` | counter | version, argument | `Raw` invoke entries left out for a receiver on another version; `argument` is the enum name, `unknown` for a value the base enum lacks |
| `open_shen_gate_kcp_rejections_total` | counter | reason | 005's 11 `Rejection` kinds (`check_code` and `push_too_long` among them), set from `KcpServer::rejections()` once a second with `Counter::absolute` |
| `open_shen_gate_session_closes_total` | counter | reason | every `KcpEvent::Closed`: a local close by its `CloseReason` in snake case (`server_kick`), the client's own as `peer`, and `idle`, `dead_link`, `wait_snd_max`, `evicted` for 005's other causes |
| `open_shen_gate_foreign_datagrams_dropped_total` | counter | reason | a datagram one udp shard could not hand to another: `unknown_conv` (no shard holds its conv), `behind` (the shard's channel is full), `stopped` |
| `open_shen_gate_peak_frames_per_window` | gauge | none | highest per-session count in one judged window, for tuning the rate limit |
| `open_shen_gate_largest_body_bytes` | gauge | none | largest encoded outbound body |
| `open_shen_gate_kcp_retransmits_total` | counter | none | KCP segments sent again after their rto or a fast resend, from `KcpServer::retransmits()` once a second |
| `open_shen_gate_udp_busy_ratio` | gauge | shard | share of the last second a udp driver spent handling rather than waiting; the gate saturates near 1 |
| `open_shen_gate_router_queue_depth` | gauge | router | tunnel events waiting in a router's channel, sampled once a second |

### Session task loop (`session/mod.rs`)

```rust
pub(crate) struct SessionTask {
    core: SessionCore,               // handle, cipher, limits, rate window, driver sender
    inbox: mpsc::Receiver<SessionInput>,
    routing: Routing,                // 027: phase, login futures, buffered frames
}

impl SessionTask {
    pub async fn run(mut self, shutdown: CancellationToken);
}
```

The loop `select!`s, biased in this order: `shutdown`; the routing layer's in-flight future
(broker requests during login, 027); `inbox.recv()`; the token deadline (only while no version is
detected), so an input that is ready wins over a deadline that is too; the handle's `gone`
token. Client input is handled to completion before the next is read, except that 027 may park
non-login packets while a login request is in flight (027 describes the buffer). Every arm,
whichever fired, is followed by `flush_queued`, so what a handler queued through `Outbound`
always reaches the driver, ahead of the close that may follow.

The first close wins: once `close_after_flush` is queued, a later close (a gate limit, a kick,
`shutdown`) sends no `DriverCmd::Close`, and the session ends with KCP still flushing towards
that first reason. `shutdown` is a close like any other, with `CloseReason::ServerShutdown`:
the task sends `DriverCmd::Close` and then awaits `on_closed` (027's `routing.on_closed(reason)`
once wired), so the game gets its `session_close` and node its `LoginAbortNotify` while KCP is
still running and within the 5 s drain. On `Transport(cause)` or any close the task awaits
`on_closed` and ends; dropping its `SessionLease` removes the table entry, so ending is always
clean, a panic included.

The session span carries `id`, `conv`, `version` (recorded by detection) and `uid` (declared
empty, recorded by 027's token step 6).

### Process entry

```rust
pub fn load_config(doc: &ConfigDoc) -> Result<GateConfig, ConfigError>;

pub async fn run(config: GateConfig, broker: Broker, shutdown: CancellationToken)
    -> Result<(), GateError>;
```

`load_config` checks the key directory loads and the advertise address is set, so a bad config
fails at start (022).

1. Load `RsaKeys` from `crypto.keys_dir` (004); `Ec2b::for_region(&server.region)` and its
   `derive_pad()`, the same key every gate of the region and dispatch derive. No Ec2b is
   generated per process and none goes into a heartbeat.
2. Bind the UDP socket; `info!` the address.
3. Start the tunnel connector, router and presence (027), the protocol operations service on
   the broker and the stdin reader.
4. Run until `shutdown` or the udp task dies (`GateError::UdpTask`, so a gate never keeps running
   deaf). On `shutdown` the 5 s drain starts: the udp task stops accepting connects but keeps
   the socket and KCP running; sessions accepted just before are spawned too; every session task
   closes itself with `ServerShutdown` (above) and awaits `on_closed`; `run` waits for them until
   the drain deadline. Then it awaits the drain hook, 027's `go_away` on every tunnel, within the
   same deadline, and only then stops the udp task. The udp task applies every command still
   queued, keeps KCP running until no session is left (a `close_after_flush` finishing with its
   own reason) or the deadline, closes whatever is left with `ServerShutdown`, and waits out a
   full socket buffer for those disconnect frames until the deadline. A udp task that dies
   during the drain still ends `run` with `GateError::UdpTask`.

```rust
#[derive(Debug, thiserror::Error)]
pub enum GateError {
    #[error("binding {addr}: {source}")]
    Bind { addr: SocketAddr, #[source] source: io::Error },
    #[error("socket: {0}")]
    Socket(#[from] io::Error),
    #[error("keys: {0}")]
    Crypto(#[from] CryptoError),
    #[error("broker: {0}")]
    Broker(#[from] BrokerError),
    #[error("udp task died: {0}")]
    UdpTask(#[source] JoinError),
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum SessionError {
    #[error("udp task is gone")]
    DriverGone,
    #[error("session has no version yet")]
    NoVersion,
}
```

## Persistence

None. Sessions live in memory only.

## Events and intents

None. The gate is a server binary below the logic crates.

## Packets

Handled here: `UnionCmdNotify` (split, never forwarded). `PingReq` is forwarded to the game,
which answers every one (031); the gate sends no `PingRsp`.
Read here: `PacketHead` on every frame, `GetPlayerTokenReq` for detection (then passed to 027).
Every other client command is decoded and passed to 027. Ordering the client depends on: frames
of one session go out in the order the session task encodes them, which is tunnel order (013 O1,
O4) plus the gate's own replies (027's login refusals) interleaved where they were produced.

## Data

None.

## Tests

Unit tests:

- `frame.rs`: `frame_golden_bytes_parse_and_write`, `parse_rejects_a_bad_head_magic`,
  `parse_rejects_a_bad_tail_magic`, `parse_rejects_trailing_bytes`,
  `parse_rejects_a_head_over_the_limit`, `parse_rejects_a_message_under_twelve_bytes`,
  `parse_rejects_a_frame_shorter_than_its_lengths`,
  `the_largest_body_length_is_a_length_error_not_an_overflow`.
- `cipher.rs`: `frames_before_the_switch_use_the_region_pad`,
  `outbound_moves_to_the_session_pad_at_the_switch`,
  `a_second_switch_before_the_move_keeps_the_first_pad`,
  `inbound_tries_the_staged_pad_when_the_region_pad_fails`,
  `the_first_session_frame_moves_inbound_to_the_session_pad`,
  `the_region_pad_is_never_tried_after_the_move`,
  `frame_that_opens_under_neither_key_is_a_frame_error`,
  `a_session_frame_whose_magic_also_reads_under_the_region_pad_still_opens`,
  `a_malformed_frame_under_the_staged_pad_does_not_move_the_keys`,
  `a_second_switch_after_the_move_changes_nothing`.
- `detect.rs` (synthetic schemas from 007's fixtures, or v72 with a hand-built body):
  `first_frame_that_is_not_a_token_request_closes_with_login_unfinished`,
  `ticket_naming_the_decoded_version_selects_it`, `missing_ticket_falls_back_to_the_cmd_id`,
  `undecodable_ticket_falls_back_to_the_cmd_id`,
  `ticket_with_a_bad_signature_falls_back_to_the_cmd_id`,
  `ticket_for_another_region_falls_back_to_the_cmd_id`,
  `ambiguous_candidates_without_a_ticket_close`.
- `config.rs`: `the_message_ceiling_is_computed_from_the_kcp_window_and_mtu`,
  `the_inbound_ceiling_is_256_plain_fragments_whatever_the_window`,
  `an_empty_gate_section_loads_the_defaults`, `an_unknown_gate_key_is_rejected`,
  `log_packets_is_off_by_default`, `an_ec2b_seed_key_is_rejected_as_unknown`,
  `kcp_defaults_match_the_reference_values`, `pin_peer_address_is_off_by_default`,
  `strict_seed_exchange_is_off_by_default`, `cap_push_length_is_off_by_default`,
  `max_pending_sessions_is_unset_by_default`, `evict_oldest_pending_is_off_by_default`,
  `kcp_section_maps_every_key_onto_kcp_config`,
  `limits_that_switch_the_rate_or_the_window_off_are_refused`,
  `zero_deadlines_head_limits_bad_frame_counts_and_send_windows_are_refused`.
- `udp.rs` also: `stopping_closes_every_session_with_server_shutdown`,
  `draining_refuses_connects_and_keeps_sessions_open`,
  `a_session_close_racing_a_datagram_keeps_its_own_reason`,
  `stopping_applies_every_queued_command_first`,
  `a_lingering_close_ends_with_its_own_reason_while_draining`,
  `close_labels_are_snake_case_and_bounded`; `session/mod.rs`:
  `a_session_without_a_token_request_closes_at_the_deadline`,
  `a_detected_session_outlives_the_token_deadline`,
  `a_token_request_ready_with_the_deadline_is_handled_first`,
  `a_kick_closes_the_session_with_its_reason`,
  `a_kick_after_a_queued_close_after_flush_keeps_the_first_reason`,
  `frames_queued_before_shutdown_reach_the_driver_before_the_close`,
  `shutdown_closes_the_session_with_server_shutdown`; `lib.rs`:
  `a_dying_udp_task_ends_run_with_an_error`,
  `shutdown_closes_each_session_before_the_udp_task_stops`,
  `a_udp_panic_during_the_drain_ends_run_with_an_error`,
  `the_drain_hook_runs_after_the_sessions_and_before_the_udp_stop`.
- `table.rs` also: `a_session_without_a_routed_game_reports_none`,
  `set_peer_replaces_the_address_peer_reports`, `a_lease_dropped_by_a_panic_removes_its_session`,
  `the_load_watch_follows_inserts_and_lease_drops`.
- `inbound.rs` (calls `process_inbound` and checks the returned actions):
  `oversized_message_is_dropped_and_the_session_stays`,
  `a_flood_keeps_the_session_by_default`,
  `a_flood_closes_with_packet_freq_too_high_when_asked_to`, `a_union_counts_once_towards_the_rate`,
  `a_frame_that_does_not_open_is_not_counted`, `eight_bad_frames_in_a_row_close_the_session`,
  `compressed_frame_is_dropped_and_counted`, `chunked_frame_is_dropped_and_counted`,
  `every_ping_is_forwarded`, `union_is_split_in_list_order`,
  `nested_union_entry_is_dropped`, `union_over_the_entry_limit_is_dropped`,
  `unknown_cmd_id_is_dropped`, `invalid_entity_id_is_dropped_as_decode`.
- `outbound.rs`: `packet_missing_from_the_receivers_version_is_dropped`,
  `head_carries_the_client_seq_and_sent_ms`, `batch_end_flushes_now`,
  `raw_entry_from_another_version_is_counted_per_argument`,
  `raw_entry_from_the_same_version_is_not_counted`,
  `queued_commands_reach_the_driver_in_order_only_on_flush`,
  `a_frame_queued_before_the_switch_stays_on_the_region_pad`,
  `a_frame_queued_after_the_switch_goes_out_under_the_session_pad`,
  `a_flush_after_the_udp_task_is_gone_reports_it`,
  `a_message_past_the_kcp_limit_is_queued_as_sealed_chunk_frames`.
- `chunk.rs`: `a_frame_that_fits_goes_out_whole_and_unchanged`,
  `a_frame_past_the_limit_splits_into_two_or_more_chunk_frames_within_it`,
  `one_byte_past_the_limit_still_gives_two_parts`,
  `chunk_ids_run_from_zero_and_every_part_carries_the_count_and_cmd_id`,
  `the_parts_rejoin_into_the_plain_inner_frame`, `a_small_split_matches_its_golden_bytes`.
- `proto_ops.rs` (v72, test-only schema directory):
  `remap_moves_a_field_for_the_named_version`, `clear_remaps_restores_the_compiled_numbers`,
  `load_schema_returns_the_report_warnings` (feature `runtime-schema`),
  `load_schema_without_the_runtime_schema_feature_is_refused`, `an_unknown_version_name_is_refused`,
  `stdin_line_parses_into_a_remap_command`, `a_malformed_stdin_line_prints_the_usage`,
  `a_remap_to_a_number_protobuf_cannot_carry_is_refused`,
  `read_commands_applies_each_line_until_the_end_of_input`,
  `a_remap_request_maps_to_a_remap_command`,
  `broker_requests_for_an_unknown_version_are_answered_fail`.
- `limits.rs`: `a_burst_inside_the_window_is_not_judged_until_a_frame_lands_past_its_end`,
  `the_frame_past_the_end_judges_the_window_it_closes`,
  `the_limit_is_pro_rated_to_how_long_the_window_ran`,
  `a_window_under_the_limit_restarts_at_the_judging_frame`,
  `after_a_flood_the_next_frame_judges_a_fresh_window_from_the_old_start`.
- `table.rs`: `session_ids_start_at_one_and_skip_ids_in_use_on_wrap`.
- `udp.rs` (loopback socket, real KCP from 005, scripted client):
  `messages_of_one_session_reach_the_session_task_in_order`,
  `the_clients_nine_segment_ability_change_passes_a_receive_window_of_8`,
  `a_full_session_inbox_closes_that_session_only`, `client_disconnect_ends_the_session_task`,
  `an_outbound_message_over_the_kcp_ceiling_closes_the_session_with_server_kick`,
  `close_after_flush_reaches_the_kcp_server_with_its_deadline`,
  `a_client_moving_to_a_new_address_updates_the_session_peer`.

In-game checks live in `docs/CATALOGUE.md` (14.7 Gate sessions, and 14.2 for the region keys)
under the feature each proves:

- `session/cipher.rs` and `session/detect.rs`: PLT-70, PLT-71.
- `session/inbound.rs`: PLT-73, PLT-74, PLT-75, PLT-76.
- `udp.rs`: PLT-81.
- `lib.rs`: PLT-97, and PLT-14 for the region Ec2b two gates share.
- `proto_ops.rs`: PLT-84.

## References

- Starlight: `Source/Starlight.Gate/GateServerService.cs` (region key from `Ec2bKeyGen`, `Task.Run`
  per datagram, the ordering bug), `Session/StarlightSession.cs` (XOR, parse, first-packet version
  resolution), `Network/GamePacket.cs` (frame layout), `Crypto/CryptoHelper.cs`, `GateConfig.cs`.
- Starlight (kitkat-multiverse), 7.x evidence: `Source/Starlight.Gate/Session/StarlightSession.cs`
  (`Rekey` stages the pad, `HandlePacket` moves both directions on the first frame under it,
  `LogPackets` logging), `Source/Starlight.Gate/GateConfig.cs` (`Connections.LogPackets`),
  `Source/Starlight.Gate/Session/Modules/NetworkModule.cs` (union entries logged).
- hk4e-sources (under `data/jenkins/jenkins_hk4e/workspace/hk4e_3.4_dev/`):
  `gateserver/src/network/player_session.cpp` (`onRecv`: size and frequency limits, single-command
  frequency, refusal of commands before a uid with reason 8, `encryptPacketData`,
  `encryptFirstPacketData`, `setSecretKey`),
  `gameserver/src/handler/player_misc_handler.cpp` (`onPingReq`),
  `gameserver/src/player/player.cpp` (`Player::onPingReq`: `PingRsp` with seq and client time),
  `gateserver/src/config/config.cpp` (`Root.PacketConf` knobs),
  `framework/common/minet/net_tools/src/packet.cpp` (frame parser, magic errors).
- AstaPS: `src/main/java/emu/grasscutter/server/game/GameSession.java` (two-key trial per frame,
  magic check messages), `src/main/java/emu/grasscutter/server/packet/recv/HandlerPingReq.java`,
  `src/main/java/emu/grasscutter/net/packet/PacketOpcodes.java` (7.2 cmd ids:
  `GetPlayerTokenReq` 24604, `PingReq` 26605, `UnionCmdNotify` 24007).
- Grasscutter: `src/main/java/emu/grasscutter/server/game/GameSession.java` (frame loop, XOR with
  the dispatch key before the session key), `src/main/java/emu/grasscutter/server/packet/recv/
  HandlerUnionCmdNotify.java`.
- Starlight-Protocol: `Starlight.Protocol.Base/extra.proto` (`PacketHead` 7.x fields),
  `Starlight.Protocol.Base/cmd_misc.proto` (`PingReq`, `UnionCmdNotify`).

## Tasks

- [x] Create `src/open-shen-gate` with `Cargo.toml`, `src/lib.rs`, `src/main.rs` and `INDEX.md`
  in one change (an empty crate folder breaks the workspace).
- [x] `config.rs` with defaults and validation.
- [x] `[gate.kcp] cap_push_length` (default `false`), `max_pending_sessions` (default unset) and
  `evict_oldest_pending` (default `false`) in `KcpSection`, passed to 005's `KcpConfig`, and
  `[gate] strict_seed_exchange` (default `false`, official seed rules):
  `cap_push_length_is_off_by_default`, `max_pending_sessions_is_unset_by_default`,
  `evict_oldest_pending_is_off_by_default`, `strict_seed_exchange_is_off_by_default` and
  `kcp_section_maps_every_key_onto_kcp_config` first, then the fields.
- [x] `session/frame.rs`: golden and rejection tests, then the codec.
- [x] `session/cipher.rs`: key state tests, then `Cipher`.
- [x] `session/limits.rs`, `table.rs`: tests, then code.
- [x] `session/detect.rs`: detection tests over hand-built frames, then the code.
- [x] `session/inbound.rs` and `session/outbound.rs`: pipeline tests on `process_inbound`'s
  returned actions, then the code; the hand-off to `Routing` stays untested wiring.
- [x] `udp.rs` and the session task loop: ordering and isolation tests on loopback, then the code.
- [x] `proto_ops.rs`: command tests, then `run_proto_command` and the stdin reader.
- [x] The broker service for `proto_ops.rs`: `gate.proto` with the three rpcs and their catalogue
  entries in `open-shen-transport`, then the service on `R.gate.{id}.proto.*`.
- [x] The off-by-default `runtime-schema` feature and `load_schema_returns_the_report_warnings`:
  needs `open-shen-proto/runtime-schema`, `Version::load_schema` and 007's `runtime` loader.
- [x] `lib.rs` `run` and `main.rs` with this plan's own pieces (keys, region pad, socket, udp
  task, session tasks, the 5 s drain) and the metrics in the table above.
- [x] `run` wired to 027's pieces (tunnel connector, router, presence, drain), and the session
  task's `hand_off` to `Routing`. Built: `src/open-shen-gate/src/lib.rs` and `hand_off` in
  `session/mod.rs`.
- [x] Recover from the 7.2 client whether it chunks or compresses its own frames, and record how
  under Compressed and chunked frames: it does neither, so no inbound reassembly is built.
- [x] Implement outbound chunking from the recovered reassembly (Compressed and chunked frames,
  12-03-2026): a message whose frame would pass the KCP limit is framed whole and unencrypted,
  split into 2 or more parts, each sent as a chunk frame (`chunk_id` from 0, the part count in
  `total_chunks_count` on every part, the body `bytes` at 1), with golden tests built from that
  rule. Built: `session/chunk.rs`, called from `outbound.rs` (PLT-313).
- [x] Record the in-game checks in `src/open-shen-gate/INDEX.md`; run the full gate.

## Open questions

1. Should an unset `advertise_host` follow the bound address and refuse a wildcard, as 013's
   `TunnelListener::endpoint()` does for `advertise`, instead of defaulting to `127.0.0.1`?
   Recommendation: keep `127.0.0.1`. With the default `listen = "0.0.0.0:22102"` the tunnel
   rule refuses an empty `[gate]` section, which 022 requires to be valid, and a local gate
   works with no config. Alternative: `advertise_host: Option<IpAddr>`, unset meaning the bound
   address, a wildcard bind with no `advertise_host` refused at load; one rule for every
   advertised address, at the price of a required key whenever the gate binds a wildcard.
   Answered (human, 11-28-2026): "Keep (recommended)". An unset `advertise_host` stays
   `127.0.0.1`, as built.
2. Should a client packet flood close the session by default? 001's standing principle 3 puts
   rate limits of Open Shen's own infrastructure on by default; official only logs a flood and
   keeps the session, so a close is stricter than official, which principle 3 puts off by
   default. Recommendation: keep `close_on_packet_flood` off. The 7.2 client legitimately sends
   a burst of about 484 `GetWidgetQuickSlotListReq` after a bulk open state change (Progress), so
   a close punishes a real client, and the `warn!` and the peak metric still expose a flood.
   Alternative: on by default, with a `packets_per_window` raised above the measured burst.
   Answered (human, 11-21-2026): `close_on_packet_flood` stays off, as official.

## Progress

- [11-16-2026] (13:31:58) From 004: `[gate] strict_seed_exchange` (default `false`) added to the
  configuration, with its default test; 027 step 4 passes it to `exchange_seed` as `SeedRules`.
- [11-17-2026] (19:35:45) Human answers applied: inbound check codes enforced as the client does,
  `[gate.kcp] cap_push_length` and `max_pending_sessions` off or unset by default, the official seed
  rules by default, and runtime schema loading behind the gate's off-by-default `runtime-schema`
  feature, which enables `open-shen-proto`'s. Review fixes: the stricter-than-official defaults cite
  001 principle 3; 001 and 035 now state the prost exception for that feature.
- [11-17-2026] (20:28:58) From 005: `Rejection` has 11 kinds with `PushTooLong`, so
  `kcp_rejections_total` gains a `push_too_long` label; `CloseCause` gains `Evicted`, counted under
  its own `evicted` close label (027); `cap_push_length` caps at the session's mss; and
  `[gate.kcp] evict_oldest_pending`, off by default, joins `KcpSection` with its default test.
- [11-17-2026] (21:33:46) From 025's fix round: the 025 dependency no longer names
  `GateHeartbeatNotify`, which is retired (human answer 025#6); dispatch reads gates from node's
  list.
- [11-17-2026] (22:24:06) M1 slice built on `feat/gate-session`: config, frame codec, keys, rate
  window, session table, detection, inbound pipeline, outbound encoders, udp task, session task
  loop, stdin protocol commands, `run` with this plan's own pieces, `main.rs`, the index and its
  in-game checks. The v70 ticket field is now `ticket` (986), so v70 maps onto base like v72
  does. Advertise keys follow `TunnelListener::endpoint()`. Agent picks while building: the udp
  task hands `NewSession` to `run` rather than spawning, so its loopback tests read the inbox;
  `SessionHandle.gone` ends a session whose inbox could not carry its close; detection reports
  `DetectedBy`; drops carry their `DropReason`; a `PingReq` as the first frame closes with
  `LoginUnfinished` (first-command rule); `ambiguous_candidates_without_a_ticket_close` feeds two
  copies of v72 to the candidate reader, since no two enabled versions share a first cmd id;
  `invalid_entity_id_is_dropped_as_decode` checks the error mapping, since v72's 27-bit shift can
  never fail it. Not built: chunking and compression recovery (M1 ships without), the broker
  service and `gate.proto` (open-shen-transport), the `runtime-schema` feature (no
  `open-shen-proto/runtime-schema` yet), and 027's wiring and `Routing` hand-off, which the
  session task leaves at `hand_off`. The session and metrics modules carry a
  `cfg_attr(not(test), expect(dead_code))` until 027 calls the encoders, key switch and kicks.
- [11-18-2026] (00:02:24) Review fixes on `feat/gate-session`: the staged pad is picked by a full
  frame parse and the keys move only after one, never back; a dying udp task ends `run` with
  `GateError::UdpTask`; table entries are `SessionLease`s, so a panicking session leaves the
  table; shutdown closes each session with `ServerShutdown` while the udp task keeps KCP running
  through the 5 s drain; a session's own close wins over a racing datagram; config refuses
  `receive_window` under 2 and a zero `window_ms` or `packets_per_window`; remaps to field number
  0 or past 2^29 - 1 are refused; frame lengths are summed in `u64`; flood-prone warnings are
  throttled and a connect logs at `debug!`. For 027: `Outbound` borrows the session mutably,
  queues frames and `close_after_flush` synchronously and exposes `switch_to_session`; the
  session task sends the queue after each input. Ping-first closes and the pad rule are written
  into the design. Not changed: a too-large message keeps the official order (no rate hit, no bad
  frame count), the union entry cap stays after the decode, the stdin reader stays a plain thread
  with its SIGTTIN note; the `advertise_host` default is open question 1.
- [11-18-2026] (00:27:52) Second review fixes on `feat/gate-session`: outbound `Current` moves to
  the session pad at `switch_to_session`, as the official gate seals everything after the token
  response with the new key, while inbound stays staged; config refuses a zero send window,
  token deadline, head limit or bad frame count; the session loop flushes after every arm,
  reads a ready inbox item before the token deadline and keeps the first close; the udp task
  applies queued commands on stop, runs KCP until no session is left or the 5 s deadline and
  waits out a full socket buffer for the last disconnects; a udp task dying in the drain ends
  `run` with an error; flood-prone close warnings are throttled. Seams for 027: the `uid` span
  field, `SessionTable::load`, an awaited `on_closed`, the drain hook before the udp stop, and
  `Outbound::{version, handle}`.
- [11-18-2026] (20:00:35) Broker service and runtime schema loading built on
  `feat/protobuf-compiler-runtime-schema`. `gate.proto` (open-shen-transport) holds the seven
  messages above; the catalogue's `gate` module has `PROTO_REMAP`, `PROTO_CLEAR_REMAPS` and
  `PROTO_LOAD_SCHEMA` as `InstanceRpc`s, since the subjects are `R.gate.{id}.proto.*` (the
  audit said `Rpc`, which has no instance). `ProtoService` serves them from `run`; each request
  becomes a `ProtoCommand` (an unknown version answers `FAIL` with the error text), runs on a
  blocking thread (a load parses files) and logs at `info!`. The `runtime-schema` feature (off by
  default; a default gate's normal dependencies hold no protox or prost, checked with `cargo
  tree`) makes `LoadSchema` call `Version::load_schema` and return the report's warnings as
  lines; `ProtoOpError::Load` and `NotBuilt` are each behind their side of the feature, and
  `ProtoOpError` no longer derives `PartialEq`, since `LoadError` wraps an I/O error.
  `load_schema_returns_the_report_warnings` loads the protocol's own `v72/proto` (identical to the
  compiled numbering, so no other test sees a change) and was seen failing on a stub. Workspace
  CI lints and tests the gate, proto and fixture crates with the feature on.
- In-game, not run (the game was not to be touched): the two `**In-game:**` items on
  `src/proto_ops.rs` in the gate's `INDEX.md` for `proto.remap` and `proto.load_schema`.
- [11-18-2026] (20:05:05) From 011's branch: the session span also carries `trace`, the login's
  trace id from 027's `Routing`, set when the span is built.
- [11-20-2026] (07:09:30) `fix/gate-openstate-burst`: the rate limit follows official
  `checkRecvPacketFreqLimit` (design step 4): 500 frames per 5000 ms by default (official
  `max_count` and `check_interval`), counted once a frame opens with a decodable head, a union
  once, a window judged by the first frame past its end with the limit pro-rated. The earlier
  design's claim that official disconnects was wrong: official logs, reports to the game and keeps
  the session, so a flood now `warn!`s and keeps it, and `close_on_packet_flood` (off) restores
  the close. Prompted by 034's `openstate all`: the 7.2 client answered it with a burst of empty
  `GetWidgetQuickSlotListReq` (6949, mapped by 009 in the same change), which the old 300 a second
  sliding count closed on after 227 of them (287 in an earlier run), so the log never showed the
  whole burst. Tests seen failing on `todo!()` stubs first:
  `limits.rs`'s six window tests and `inbound.rs`'s `a_flood_keeps_the_session_by_default`,
  `a_flood_closes_with_packet_freq_too_high_when_asked_to`, `a_union_counts_once_towards_the_rate`
  and `a_frame_that_does_not_open_is_not_counted`. Not built: official's `ServerLogNotify` to the
  client on a flood, and its per-cmd limits (079#gate-per-command-frequency-limits). The burst
  check is the unticked `openstate all` item in `src/open-shen-game/src/console/INDEX.md`.
- [11-20-2026] (07:25:28) `fix/gate-openstate-burst` review fixes: measured against the 7.2 client
  on this branch, `openstate all` on a fresh account in the opening quests drew 484
  `GetWidgetQuickSlotListReq` (none in a union) within 234 ms, and the gate logged `519 frames
  inside 5.110716755s, over the rate limit, kept (1 so far)` and kept the session, so the burst
  alone nearly fills official's 500 per 5 s. The console `openstate all` check now expects the
  session kept, at most one `kept` line; the peak checks expect no `over the rate limit` line
  instead of a peak under `packets_per_window`, since a judged window can run past `window_ms`.
  `limits.rs` drops `the_openstate_burst_stays_under_the_official_defaults`, which modelled a
  guessed burst. The default of `close_on_packet_flood` is Open question 2.
- [11-20-2026] (07:33:33) `fix/gate-openstate-burst` second review fixes: the console
  `openstate all` check allows no `over the rate limit` line, since 519 frames in 5.11 s cleared
  the pro-rated 511 by only 8 and a burst split across two windows floods neither. It and the
  gate's rate checks run on a freshly started gate, as the warn is throttled per process (1st,
  2nd, 4th and so on). The limits paragraph gives the peak frame rate its real purpose, and the
  branch's first Progress stamps are local time.
- [11-20-2026] (19:53:13) `fix/gate-combat-invoke-sequence`: step 2's head no longer only echoes.
  A frame answering a request still echoes its seq; every other frame takes the session's next
  pushed seq, counted per receiving session from 1, and a pushed `CombatInvocationsNotify` also
  carries that value as its body `client_sequence_id`. This differs from official 3.4, whose
  `GateserverSession::sendPacket` copies the seq of the client packet being handled onto every
  packet sent while handling it, so other pushes go out at 0. The 7.2 client drops a combat or
  move sync task whose seq is 0 and orders a remote entity's tasks by it, so the per-receiver
  counter is a 7.2 client requirement, verified in game both ways. Step 3's debug lines log the
  head seq used. Details and tests are in 039's progress entry of the same date.
- [11-26-2026] (06:26:24] on `fix/world-scene-m6-leftovers` (041's WLD-12): `SessionHandle::rtt_ms` holds
  the KCP `srtt` the UDP driver saw last; `inbound.rs`'s `rtt_stamp` puts it on a forwarded
  `PingReq` or `SceneInitFinishReq` only, a 0 left off, as official. Tests
  `only_a_ping_or_scene_init_finish_carries_a_nonzero_rtt` and
  `a_forwarded_ping_carries_the_sessions_kcp_rtt`, seen failing first.
- [11-27-2026] (15:18:19) On `fix/proto-v72-gear-picture-and-framing` (PLT-78): the 7.2 client's
  send path, read statically (009's entry of the same time), never compresses or chunks its own
  frames and leaves `decompressed_len`, `chunk_id` and `total_chunks_count` at 0, so step 5's
  inbound drop is final and the gate needs no change. The client does read chunked and compressed
  server frames; the chunk reassembly stays open as the outbound chunking task.
- [11-28-2026] (09:06:10) Coverage sweep of the 14 open items against main
  (`docs/plan-sweep-046-042-026-023-058-053-044`). No GAP, so no code changed.
  - STALE, the 12 `**In-game:**` items of the Tests list: copies of the checks `docs/CATALOGUE.md`
    holds under PLT-14, PLT-70, PLT-71, PLT-73 to PLT-76, PLT-81, PLT-84 and PLT-97, where their
    state lives (none was run in this task). The list now names the catalogue features per file.
  - DONE, `run` wired to 027: `src/open-shen-gate/src/lib.rs` (tunnel connector, router,
    presence, `report::drain`), `Routing` behind `hand_off` in `session/mod.rs`; test
    `the_drain_hook_runs_after_the_sessions_and_before_the_udp_stop`, and every ticked login check
    under ACC-1 runs through it.
  - BLOCKED, kept open: outbound chunking, on client recovery of the chunk reassembly (what the
    chunk class carries, how `chunk_id` orders the parts, the split size).
- [11-30-2026] (04:39:40) `feat/account-items-mail` (PLT-77): per-command limits built as
  official `checkSinglePacketFreqLimit` (design step 4): `session/cmd_frequency.rs`'s
  `CmdWindows`, fed from `[gate.limits.cmd_frequency.<Command>]` rows that name a command of
  `MessageKind` (an unknown name or a negative rate is refused at load), judged in `deliver` on the
  outer command. With no official rows the table is empty by default, so nothing changes until an
  operator adds one (079#gate-per-command-frequency-limits). Tests seen failing on `todo!()` first:
  `cmd_frequency.rs`'s four window tests, `config.rs`'s
  `a_cmd_frequency_row_loads_by_command_name_and_a_bad_one_is_refused` and `inbound.rs`'s
  `a_command_past_its_discard_rate_is_dropped_and_the_session_kept`.
- [12-03-2026] On `feat/world-scene-home-row-four` (PLT-76): the flood `ServerLogNotify`. Design:
  `InboundAction::Reply(Packet)`, the gate's own packet to the client, which the session task
  sends through `Outbound` before the next action; `count_hit` pushes it on every judged flood,
  closing or not. The uid is 0 before the token step, as official's `uid_`. Tests seen failing
  first: gate `a_flood_tells_the_client_in_a_server_log_before_the_judging_frame` and the updated
  `a_flood_closes_with_packet_freq_too_high_when_asked_to`. In-game: PLT-76's flood check now
  also reads the notify, unticked.
- [12-03-2026] (07:30:00) `docs/client-recovery-r104`, static, docs only: the 7.2 client's chunk
  reassembly is recovered and recorded under Compressed and chunked frames (the chunk class with
  `bytes` at 1, `chunk_id` from 0 in order under one cmd id, the count on every part, the joined
  bytes read again as a whole plain frame, error 4010 otherwise). The outbound chunking task now
  waits on build only; no code changed.
- [12-03-2026] (06:50:00) `feat/gate-outbound-chunking` (PLT-313): outbound chunking built from
  the recovered rule (Compressed and chunked frames): `session/chunk.rs`'s `plain_frames` writes a
  frame past `max_message_bytes` whole and plain, cuts it into parts sized for the largest head
  and `bytes` prefix a part can need, and frames each as a chunk frame; `outbound.rs` seals and
  queues every part with the message's `Flush`, and logs the part count at `debug!`. Agent pick:
  the outer heads keep the inner head's seq and `sent_ms`. Tests seen failing on `todo!()` first:
  the six in `chunk.rs` and `outbound.rs`'s
  `a_message_past_the_kcp_limit_is_queued_as_sealed_chunk_frames`.
- [12-06-2026] (08:05:27) A-39 follow-up: the inbound size check reads `max_inbound_bytes`
  (`256 * (mtu - 28)`, 300 032 at MTU 1200) instead of `max_message_bytes`, which stays the
  outbound limit. At `receive_window = 8` the old check dropped the 7.2 client's 9355-byte
  `ClientAbilityChangeNotify` as too large once KCP delivered it. Tests seen failing first:
  `the_inbound_ceiling_is_256_plain_fragments_whatever_the_window` and
  `the_clients_nine_segment_ability_change_passes_a_receive_window_of_8`.
