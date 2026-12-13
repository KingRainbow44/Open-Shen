# Human - Dispatch

"Ticket + first-packet fallback, mixed worlds allowed"

"Multi-region by design"

"7.2: add V72 first"

"Key files under `resources/`, no linking"

- The region's Ec2b: "An ec2b blob is per-region. Because there are many gates per region, the
  ec2b should be derived from the region's ID (the one internally used by the client, not the
  display name), or stored centrally in a region-central store (like dbgate, since that is
  one-per-region)."

---

# Agent - Dispatch

## Scope

Builds `src/open-shen-dispatch`, the global server that answers `/query_region_list` and
`/query_cur_region/{region}`:

- region definitions from config, multi-region by design;
- gate liveness and load from each region's node (`R.node.server.list`), and gate selection;
- the protobuf responses, encoded per client version, the per-key-id RSA encryption and
  signature, the region's Ec2b derived from its client-internal id, and the encrypted custom
  configs;
- version checks, force update and stop-server (maintenance) answers, with maintenance windows an
  operator sets at runtime through sdk's settings table;
- the signed gate ticket that carries the client version (`GateTicket`, shared with the gate
  through `open-shen-transport`), the per-version hotfix fields from config, and the known gaps
  for 7.2.

Human decisions this plan follows, in the ledger's words: dispatch is its own binary, not part of
sdk; dispatch passes the client version in the gate ticket, the gate falls back to the first
packet's cmd id and rejects an ambiguous one, and players on different versions may share a world;
dispatch lists the regions and tracks gates per region, and its subjects use the reserved prefix
`global`; the installed client is 7.2.0; config is TOML with environment overrides; per-version
client constants the servers need live with dispatch, not in the client patch; keys are read from
`crypto.keys_dir` (default `resources/keys`).

Left to other plans: the gate's KCP listener, its node registration with a `kcp` endpoint and
its load (`027_GATE_ROUTING`, `028_NODE`), its derivation of the same
region Ec2b (`026_GATE_SESSION`), reading and verifying the ticket in `GetPlayerTokenReq` and
calling `detect` (`026_GATE_SESSION`, `008_PROTO_REPO`), the v72 field numbers (`009_PROTO_V72`),
the reverse proxy that puts `/query_region_list` on the SDK origin (`038_COMPOSE_DEPLOY`), the
settings table (`023_SDK_ACCOUNTS`) and the operator's maintenance command (`035_ADMIN`).

## Depends on

- `011_TRANSPORT_BROKER`: `Broker`, `Topic`, `Subscription`, `Incoming`, `Sender`, `Scope`,
  `Region`, `ServerId`, `Context`. Dispatch registers for listing only and is never addressed by
  instance (011).
- `028_NODE`: `Presence::start` (with an empty `commands` list) and `Presence::stop`. Dispatch
  runs one `Presence` per configured region (the keys of `dispatch.regions`), each against that
  region's node, with its `Scope::Global` identity. The gate list: `R.node.server.list`
  (`ListServersReq { kind }`, `ListServersRsp { servers: [ServerInfo] }`, each with
  `server_id`, the `kcp` `Endpoint`, `load`, `max_load` and `status`), node's registry after its
  own `server_ttl_ms` expiry, and `ServerState::from_status`.
- `023_SDK_ACCOUNTS`: `ListSettingsReq/Rsp` on `G.sdk.setting.list`, `SettingChangedNotify` on
  `G.sdk.setting.changed`, the `maintenance/<region>` key family.
- `008_PROTO_REPO`: from the Shared `define.proto`, `open_shen_proto::game::{QueryRegionListHttpRsp,
  RegionSimpleInfo, ResVersionConfig, StopServerInfo, ForceUpdateInfo}` (one canonical numbering,
  `Message::encode`); from Base (`base/proto/dispatch.proto`), only `QueryCurrRegionHttpRsp` and
  `RegionInfo` (per-version numbering); `Version::from_client_version`; and the per-version
  encoder for a Base message that is not a command (`007_PROTOBUF_COMPILER`):
  `Version::encode_standalone(self, StandaloneRef::QueryCurrRegionHttpRsp(&rsp), &mut out)
  -> Result<(), ProtoError>`, failing with `ProtoError::NotInVersion { version: &'static str,
  message: &'static str }` when the version lacks the message. Dispatch enables the same
  `open-shen-proto` version features as the gate.
- `022_SERVER_FACADE`: `ConfigDoc`, `load_config`, `start`, `run`, `HttpService`,
  `CryptoConfig { keys_dir }`; from `open-shen-bootstrap`'s `http` feature, `HttpConfig` (the
  `[*.http]` section and `client_ip`, `trusts`) and `AddressLimiter`, both shared with
  `023_SDK_ACCOUNTS`.
- `003_TYPES`: `Retcode` consts `SUCC`, `FAIL`, `SVR_ERROR`, `STOP_SERVER`. This plan adds
  `CLIENT_FORCE_UPDATE = 20` to its `retcodes!` list.
- `004_CRYPTO`: `Ec2b::for_region(name: &str) -> Ec2b`, the region's Ec2b that dispatch and every
  gate derive from the region's internal name; `Ec2b::random()`, whose only caller is the region
  list secret; `Ec2b::{as_bytes, derive_pad}`, `XorPad::apply`, `KeyId`,
  `RsaKeys::{load, has_key, seal_region, server_public}`, `SealedRegion`, `CryptoError`, the
  `keys_dir` layout; `RsaKeys::encrypt_to_server(&self, content: &[u8]) -> Result<Vec<u8>,
  CryptoError>` (the same chunked PKCS#1 v1.5 as `seal_region` under the server key's own public
  half, no signature); and, for the gate ticket, `RsaKeys::sign_server(&self, data: &[u8]) ->
  Vec<u8>` with the free function `verify_server(key: &rsa::PublicKey, data: &[u8], sig: &[u8])
  -> bool`, the SHA256withRSA that `seal_region` already signs with.
- `026_GATE_SESSION`: `gate.advertise_host`, `gate.advertise_port`, `gate.advertise_domain`,
  `gate.max_sessions`, and the region Ec2b from `Ec2b::for_region`. `027_GATE_ROUTING`: the
  gate's `Presence` with `Endpoint { name: "kcp", address }` (the advertised host or domain and
  port), `Load { current: sessions, max: max_sessions }` and `Draining` on shutdown.
- Crates, checked on crates.io 2026-11-16: `axum` 0.8.9, `base64` 0.23.1, `serde_json`
  1.0.154, `rand` 0.10.4.

## Design

### Module layout

```
src/open-shen-dispatch/src/
  lib.rs          DispatchConfig, DispatchError, load_config, start, run
  main.rs         three lines (022)
  config.rs       DispatchConfig, RegionConfig, KeyConfig
  maintenance.rs  Maintenance: runtime windows from sdk's settings over the config's; follow
  presence.rs     register_with_node, one node Presence per configured region
  version.rs      ClientVersion
  gates.rs        GateTable, GateEntry, GateAddress, Chosen
  gate_list.rs    one R.node.server.list poll per configured region
  region_list.rs  build_region_list
  cur_region.rs   CurRegionQuery, Decision, decide, build_cur_region
  seal.rs         Sealed, seal_response, seal_region_config, xor_client_config
  http.rs         routes
crates/open-shen-transport/src/ticket.rs     GateTicket, TicketError
crates/open-shen-transport/src/settings.rs   StopServerWindow, maintenance_key
crates/open-shen-transport/src/hotfix.rs     HotfixConfig, ResVersionConfigToml, hotfix_for
```

`HotfixConfig` lives in `open-shen-transport` beside `StopServerWindow` for the same reason: the
game reads `[[dispatch.hotfix]]` too, for `PlayerLoginRsp`'s version fields (031), and a server
never links another server (001).

### Config

```toml
[dispatch]
public_url = "https://play.example.org"   # optional; else from the request (below)
cur_region_limit_per_minute = 120         # per client address (IPv6 per /64); 0: no limit
cur_region_max_in_flight = 64             # sealing at once, all clients; 503 past it; 0: no cap
client_custom_config = '{"sdkenv":"2"}'   # JSON text, region list; default below
[dispatch.http]                           # bootstrap's HttpConfig, the same keys as [sdk.http]
listen = "0.0.0.0:8081"
trusted_proxies = []                      # addresses or CIDR ranges; empty: the peer is used
trusted_proxy_count = 1                   # X-Forwarded-For hops the trusted proxies append
trust_cf_connecting_ip = false            # only with Cloudflare really in front
# keys: [crypto] keys_dir (004, default resources/keys), server.pem plus client/<key id>.pem

[dispatch.regions.dev]
title = "Open Shen"
kind = "DEV_PUBLIC"                       # RegionSimpleInfo.type
accept_versions = ["7.2"]                 # major.minor
force_update_url = ""
region_custom_config = '{"sdkenv":"2"}'   # JSON text, cur region; default below
[dispatch.regions.dev.stop_server]        # optional default window; a runtime setting replaces it
begin = 1763300000                        # unix seconds
end = 1763310000
url = ""
message = "Back at 18:00 UTC"
allow_ips = ["127.0.0.1"]

[[dispatch.hotfix]]                       # per exact client version, optional
version = "OSRELWin7.2.0"
resource_url = ""
data_url = ""
client_data_version = 0
# every RegionInfo resource field and res_version_config, below
```

```rust
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DispatchConfig {
    pub public_url: Option<String>,
    #[serde(default = "defaults::cur_region_limit_per_minute")]
    pub cur_region_limit_per_minute: u32,       // 120
    #[serde(default = "defaults::client_custom_config")]
    pub client_custom_config: String,
    pub http: HttpConfig,                       // open-shen-bootstrap, shared with 023
    #[serde(skip)]
    pub keys_dir: PathBuf,                      // from [crypto], set by load_config
    pub regions: BTreeMap<String, RegionConfig>,
    #[serde(default)]
    pub hotfix: Vec<HotfixConfig>,
    #[serde(skip)]
    pub heartbeat_interval: Duration,           // [broker] heartbeat_interval_ms, above 0
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RegionConfig {
    pub title: String,
    #[serde(default = "defaults::kind")]
    pub kind: String,
    pub dispatch_url: Option<String>,
    pub accept_versions: Vec<String>,
    #[serde(default)]
    pub force_update_url: String,
    #[serde(default = "defaults::region_custom_config")]
    pub region_custom_config: String,
    pub stop_server: Option<StopServerWindow>,
}

// open-shen-transport/src/settings.rs: admin (035) writes it, dispatch reads it.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct StopServerWindow {
    #[serde(rename = "begin")]
    pub begin_unix_secs: i64,
    #[serde(rename = "end")]
    pub end_unix_secs: i64,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub message: String,
    #[serde(default)]
    pub allow_ips: Vec<IpAddr>,
}

/// `maintenance/<region>`, the setting key 023 stores the region's runtime window under.
pub fn maintenance_key(region: &Region) -> String;

// open-shen-transport/src/hotfix.rs
/// The resource and version fields of `RegionInfo` and `PlayerLoginRsp` for one client version.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HotfixConfig {
    pub version: String,
    #[serde(default)] pub area_type: String,
    #[serde(default)] pub game_biz: String,
    #[serde(default)] pub resource_url: String,
    #[serde(default)] pub resource_url_bak: String,
    #[serde(default)] pub next_resource_url: String,
    #[serde(default)] pub data_url: String,
    #[serde(default)] pub data_url_bak: String,
    #[serde(default)] pub client_data_version: u32,
    #[serde(default)] pub client_silence_data_version: u32,
    #[serde(default)] pub client_data_md5: String,
    #[serde(default)] pub client_silence_data_md5: String,
    #[serde(default)] pub client_version_suffix: String,
    #[serde(default)] pub client_silence_version_suffix: String,
    pub res_version_config: Option<ResVersionConfigToml>,      // version, md5, release_total_size,
    pub next_res_version_config: Option<ResVersionConfigToml>, // version_suffix, branch, relogin
}
```

`load_config` checks: every region key passes `Region::new` and is not `global`; every
`accept_versions` entry is `major.minor`; both custom configs are valid JSON;
`RsaKeys::load(keys_dir)` succeeds; `stop_server.begin < end`; hotfix versions parse and are
unique.

Regions are config, not database rows (agent): dispatch holds no database (001: only sdk and
dbgate open one) and is stateless, so changing a region is an edit and a dispatch restart, which
drops nothing. Maintenance windows are the exception, because an operator switches them while
running: they are runtime settings in sdk's database (below).

### Maintenance at runtime (`maintenance.rs`)

```rust
#[derive(Default)]
pub struct Maintenance { windows: HashMap<Region, StopServerWindow>,
                         stamps: HashMap<String, SettingStamp> }

impl Maintenance {
    /// The runtime window when sdk holds one for the region, else the config's.
    pub fn window<'a>(&'a self, region: &Region, config: &'a RegionConfig)
        -> Option<&'a StopServerWindow>;
    /// One `maintenance/<region>` setting; an empty value removes the region's entry.
    pub fn apply(&mut self, key: &str, value_json: &str) -> Result<(), MaintenanceError>;
    /// A notify older than the key's last applied one is dropped; an unstamped (0) one applies.
    pub fn change(&mut self, setting: &Setting) -> Result<(), MaintenanceError>;
    /// Replaces every entry from a full `G.sdk.setting.list` answer; bad values are skipped.
    pub fn reload<'s>(&mut self, settings: impl IntoIterator<Item = &'s Setting>)
        -> Vec<MaintenanceError>;
}

/// Lists at once, then every 60 s, and applies each change between, until `shutdown`.
pub(crate) async fn follow(broker: Broker, changes: Subscription<SettingChangedNotify>,
    shared: Arc<Shared>, shutdown: CancellationToken) -> Result<(), DispatchError>;
```

`start` subscribes `G.sdk.setting.changed` (`Delivery::Fanout`, every dispatch sees every change)
before it returns, so a change published once `start` has returned is never missed; a failed
subscribe is `DispatchError::Broker`. A list answer and a change are handled one at a time, so a
change that arrives while a list is in flight is applied after it. With several sdk instances
changes can arrive out of commit order, so `change` keeps each key's last applied
`Setting.updated_at_ms` (023: the row's stamp, never moving back) and drops an older change; an
equal stamp applies, and 0 is unstamped (every sdk sends the stamp, so only a hand-built change
carries 0), so it always applies. A list answer is applied whatever its stamps, since it heals a
lost or misordered change, and raises each listed key's held stamp.

- At start, and then every 60 s, dispatch asks `G.sdk.setting.list { prefix: "maintenance/" }`
  and reloads; between those it applies each `G.sdk.setting.changed` whose key has that prefix.
  The periodic reload heals a lost fan-out message.
- sdk unreachable at start: dispatch starts anyway on the config windows, warns, and the next
  reload picks the settings up. Dispatch never refuses logins because sdk is down.
- A value that does not parse as a `StopServerWindow`, or with `begin >= end`, is skipped with a
  throttled warn; the config window then applies to that region. An entry for a region not in
  config is kept and ignored.
- A runtime window whose time is over is simply not active; admin clears it (035) to fall back to
  the config's.
- `Maintenance` sits in a `std::sync::Mutex` beside the gate table, never held across an await.
- Warnings are throttled per kind (sdk not answering, a bad listed value) with the gate list's
  power-of-two `Failures`, and reset by the next good list. A list counts once however many bad
  values it holds, and its warning names each of them; a bad value in a change is warned every
  time, unthrottled, since each change is one put.
- The change feed ending (broker closed) is warned once; the 60 s list keeps running.

### Node presence (`presence.rs`)

`start` spawns one `register_with_node` per key of `dispatch.regions`: a
`Presence` with no endpoints, no commands and the default load, at `[broker]
heartbeat_interval_ms`, as sdk's (023). It logs `Registered` and `NodeRestarted`, stops the
presence on `shutdown` (node gets `R.node.server.unregister`), and on `Superseded` stops it and
ends with `DispatchError::Superseded(region)`. As in sdk, the gate list polls, the presences and
`follow` run under a `stopping` child token in one inner `JoinSet`, and `background` holds one
`join_all` over it: the first error cancels `stopping`, waits for every task to end (each other
region's node gets its unregister), then ends dispatch (`serve_http`'s first error).

### Client version (`version.rs`)

```rust
/// The `version` query parameter, `OSRELWin7.2.0`: letters, then major.minor.patch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientVersion { pub text: String, pub prefix: String, pub major: u32, pub minor: u32,
                           pub patch: u32 }

impl ClientVersion {
    pub fn parse(text: &str) -> Option<Self>;     // at most 32 bytes, [A-Za-z]+\d+\.\d+\.\d+
    pub fn major_minor(&self) -> String;          // "7.2"
}
```

### Gate liveness and load (`gates.rs`, `gate_list.rs`)

Node owns gate liveness and load (human, open question 6): every gate registers with its
region's node and heartbeats `ServerHeartbeatReq { load, max_load, status }` (027, 028), and node
drops a gate silent past its `server_ttl_ms`. Dispatch reads node's list and keeps no expiry of
its own. `GateHeartbeatNotify`, `G.dispatch.gate.heartbeat` and `GateState` are gone from
`open-shen-transport`, and the gate sends dispatch nothing (027).

```rust
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GateAddress { Ip { host: String, port: u16 }, Domain { name: String, port: u16 } }

pub struct GateEntry {
    pub address: GateAddress,
    pub online: u32,           // ServerInfo.load, the gate's session count
    pub max: u32,              // ServerInfo.max_load, 0 = no limit
    pub state: ServerState,    // ServerState::from_status
    pending: u32,              // picks since node's last list
}

pub struct Chosen { pub server: ServerId, pub address: GateAddress }

#[derive(Default)]
pub struct GateTable { regions: HashMap<Region, BTreeMap<ServerId, GateEntry>> }

impl GateTable {
    /// Takes node's list for the region, forgetting pending picks; returns the entries skipped.
    pub fn replace(&mut self, region: &Region, servers: &[ServerInfo]) -> Vec<(u32, &'static str)>;
    /// Node did not answer, so the region has no gate it can vouch for.
    pub fn clear(&mut self, region: &Region);
    /// `pick(n)` returns an index below n; tests pass a fixed one, the server a random one.
    pub fn choose(&mut self, region: &Region, pick: impl FnOnce(usize) -> usize) -> Option<Chosen>;
}
```

Rules (agent unless marked):

1. `gate_list.rs` runs one task per configured region. At start and then every 5 s it asks
   `R.node.server.list { kind: Gate }` in that region. A `SUCC` answer replaces the region's
   entries. A failed request or another retcode keeps the last `SUCC` list until it is 15 s old
   (`catalogue::node::DEFAULT_SERVER_TTL_MS`, node's default `server_ttl_ms`, 028; dispatch does
   not read node's config, so an operator-set `[node] server_ttl_ms` leaves dispatch at 15 s),
   then clears the region, so its clients get "No gate available" until node answers again
   (agent, open question 7). Failures log a power-of-two `warn!` per region and kind (node
   failures, skipped gates); the count resets on recovery, which is logged once.
2. An entry is skipped (throttled `warn!`) when its server id is 0, it has no `kcp` endpoint, or
   that endpoint is not `host:port` with a port above 0. An IP literal (`10.0.0.1:22101`,
   `[2001:db8::1]:22101`) is sent as `gateserver_ip`; anything else (`gate.example.org:22101`) as
   `gateserver_domain_name` with `use_gateserver_domain_name`. A bare IPv6 splits on its last `:`
   (`2001:db8::1:8080` is port 8080), so brackets are preferred (027, 028). A name holds only
   letters, digits, `-`, `.` and `_`; anything else is skipped.
3. `choose`: candidates are entries with `state == Live` and `max == 0 || online < max` (human:
   the cap checks `online` only). Take those with the least `online + pending`, order them by
   `ServerId`, take `pick(len)`, then increment its `pending`. None left: `None`.

`pending` is the official `choose_add_load` idea at a fixed step of one session: a burst of logins
between two lists spreads over the gates instead of all landing on the one that was least loaded
at the last list. It orders only, so unauthenticated calls cannot make a capped gate look full
(human). The official chooser's two load thresholds are dropped; least loaded with random ties
gives the same spread for our gate counts (agent).

Between two lists `online` is up to one poll stale and `pending` never counts against `max`, so
a burst of logins inside one poll can send a gate a few past its cap (accepted, human).

A gate that stops is out of the table within node's `server_ttl_ms` (15 s) plus one poll (5 s).
The table sits in a `std::sync::Mutex` shared by the poll tasks and the HTTP handlers, never
held across an await.

### Ec2b secrets

- **Region list:** dispatch makes its own `Ec2b::random()` at start and sends it as
  `client_secret_key`; `client_custom_config_encrypted` is the config JSON with
  `derive_pad().apply` over it. Each instance has its own; the client uses it only for that one
  response (agent).
- **Cur region:** `client_secret_key` is the region's Ec2b, `Ec2b::for_region(name)`, derived from
  the region's client-internal id: its `name`, the `RegionSimpleInfo.name` the client keys the
  region by (the config key, which is also the broker `Region`), never the display `title`. Every
  gate of the region derives the same blob from its own `server.region` (026), so a client sent
  to any gate of the region decrypts there, a gate restart changes nothing, and no blob travels
  in heartbeats or config. `DispatchState` computes one per configured region at load.
- `region_info.secret_key` stays empty, as the 7.2-era AstaPS response has it (in-game check).

### Responses

Region list (`GET /query_region_list?version=&lang=&platform=&binary=&time=&channel_id=&
sub_channel_id=`), body `text/plain`, standard base64 of `QueryRegionListHttpRsp`:

1. `version` absent or not a `ClientVersion`: `retcode = FAIL` only.
2. Otherwise `region_list` holds every region whose `accept_versions` contains
   `major_minor()`, or every region when none does and the version has a built codec, in name
   order: `name`, `title`, `type = kind`, `dispatch_url` (config, else
   `{base}/query_cur_region/{name}`); `client_secret_key`, `client_custom_config_encrypted`,
   `enable_login_pc = true`, `retcode = SUCC`. Official 3.4 keeps an outdated version bound to
   its regions and refuses it in `getCurrRegionInfo` (retcode 20 with `force_udpate`); a list
   the 7.2 client gets empty stops it on 4205 before it asks query_cur_region, so no update
   dialog shows. An empty list is `retcode = FAIL` only, as official answers a version bound to
   no region or one it has no config for (-1): a version without a built codec that no region
   accepts gets it, since query_cur_region could only answer "Not Found version config".
3. `{base}` is `public_url`; else `X-Forwarded-Proto` (`http` or `https`) and
   `X-Forwarded-Host` when the peer is in `http.trusted_proxies` (`HttpConfig::trusts`), each
   the last value across lines and commas, the one the proxy appended; else `http://` plus
   `Host`; else `http://` plus `http.listen`. A host is used only when it holds letters, digits
   and `-._:[]` (agent): a client's own `Host` only shapes its own answer, but a cache in front
   must not store a URL it bent.

Cur region (`GET /query_cur_region/{region}?version=&lang=&platform=&binary=&time=&channel_id=&
sub_channel_id=&account_type=&dispatchSeed=&key_id=&aid=`):

```rust
/// Every parameter as text; parse failures become decisions, never a 400.
#[derive(Deserialize)]
pub struct CurRegionQuery {
    pub version: Option<String>,
    pub key_id: Option<String>,
    #[serde(rename = "dispatchSeed")]
    pub dispatch_seed: Option<String>,
    pub aid: Option<String>,
    // lang, platform, binary, time, channel_id, sub_channel_id, account_type: read, unused
}

pub enum Decision<'a> {
    UnknownRegion,
    BadVersion,
    ForceUpdate { url: &'a str },
    Stopped { version: ClientVersion, window: StopServerWindow },  // window cloned out of the lock
    NoGate,
    Serve { version: ClientVersion, proto: Version, region: &'a Region, gate: Chosen,
            hotfix: Option<&'a HotfixConfig> },
}

/// Validated config: regions keyed by `Region`, keys loaded, custom configs checked.
pub struct DispatchState {
    pub config: DispatchConfig,
    pub regions: BTreeMap<Region, RegionConfig>,
    pub region_ec2b: BTreeMap<Region, Ec2b>,   // Ec2b::for_region, one per configured region
    pub keys: RsaKeys,
    pub ec2b: Ec2b,                 // this instance's region list secret
}

pub fn decide<'a>(state: &'a DispatchState, table: &mut GateTable, maintenance: &Maintenance,
                  region: &str, query: &CurRegionQuery, client_ip: IpAddr, now_ms: u64,
                  pick: impl FnOnce(usize) -> usize) -> Decision<'a>;

/// The body before sealing: `Version::encode_standalone` for `Serve`, `ForceUpdate` and
/// `Stopped`; base numbering (`Message::encode`) for `UnknownRegion` and `BadVersion`.
pub fn build_cur_region(decision: Decision<'_>, state: &DispatchState)
    -> Result<Vec<u8>, DispatchError>;
```

`decide` checks in this order (the official `getCurrRegionInfo` order, agent where noted):

1. Region not configured: `SVR_ERROR`, msg "Not Found region config".
2. `version` absent or unparsable as a `ClientVersion`, or `Version::from_client_version` finds
   no codec built for it: `SVR_ERROR`, msg "Not Found version config".
3. `major_minor()` not in `accept_versions`: `CLIENT_FORCE_UPDATE`, msg naming the server's and
   the client's versions, `force_update.force_update_url`.
4. Inside the region's window (`Maintenance::window`: the runtime setting, else the config's
   `stop_server`) and the client IP not in `allow_ips`: `STOP_SERVER`, msg `message`,
   `stop_server { stop_begin_time, stop_end_time, url, content_msg }`, and `region_info` with the
   hotfix fields only (official `fillRegionInfoProto` runs before the window check; no gate, no
   client secret, no custom config). The 7.2 client reads `region_info` on the stop reply and
   throws a `NullReferenceException` when it is absent.
5. `choose` returns `None`: `FAIL`, msg "No gate available" (the official server: -1, "Not found
   Gateserver").
6. Otherwise `SUCC`, below.

Every reply but `SUCC` carries an empty `region_info` at least, as official `queryCurrRegion`
creates one for any non-zero retcode.

The client IP is `HttpConfig::client_ip`, sdk's order through the one shared helper (human, open
question 4): from a peer in `trusted_proxies`, `CF-Connecting-IP` with `trust_cf_connecting_ip`
on, else the `X-Forwarded-For` hop `trusted_proxy_count` places from the end; else the peer.
`serve_http` always hands the handler the peer, so the address is never unknown.
The stop window is `begin <= now < end` in Unix seconds.

`SUCC` response:

- `region_info.gateserver_ip` and `gateserver_port`, or `use_gateserver_domain_name = true` with
  `gateserver_domain_name`, from the chosen gate;
- the hotfix fields when `[[dispatch.hotfix]]` has the exact `version` text, else every one left
  at its default, 0 or empty with no `res_version_config` (the 7.2 gap, below);
- `client_secret_key` = the region's `Ec2b::as_bytes` from `region_ec2b`;
- `region_custom_config_encrypted` = `seal_region_config(region_custom_config)`;
- `client_region_custom_config_encrypted` empty;
- `connect_gate_ticket` = `GateTicket { client_version, region }.encode_signed(&state.keys)`.

The whole `QueryCurrRegionHttpRsp` is encoded with the client's version
(`version.encode_standalone(StandaloneRef::QueryCurrRegionHttpRsp(&rsp), &mut out)`), since it
and `RegionInfo` are Base messages: a field only a newer client has is added to the version's
schema without touching the others. `ProtoError::NotInVersion` there means the version's schema
lacks the message, a build error in the protocol repository: HTTP 500 and an `error!`, like a
sealing failure.

### Sealing (`seal.rs`)

```rust
/// The JSON body of cur region.
#[derive(Serialize)]
pub struct Sealed { pub content: String, pub sign: String }

pub fn seal_response(plain: &[u8], key_id: Option<&str>, keys: &RsaKeys)
    -> Result<Sealed, CryptoError>;
pub fn seal_region_config(json: &str, keys: &RsaKeys) -> Result<Vec<u8>, CryptoError>;
pub fn xor_client_config(json: &str, ec2b: &Ec2b) -> Vec<u8>;
```

- `seal_response`: when `key_id` parses as a `KeyId` and `has_key`, it is 004's `seal_region`
  (chunks of modulus minus 11 under the client key, SHA256withRSA signature by the server key
  over the plaintext; the official `encryptRegionInfo`, hk4e-api `encryptAndSignRegionData`).
  A `key_id` that is absent, not a number or not loaded gives plain base64 `content` and an
  empty `sign`, logged at `debug!` (agent; patched clients that skip decryption read it).
- `seal_region_config`: `encrypt_to_server`, which is what AstaPS sends to 7.2 clients (the
  official 3.4 server XORed it with the Ec2b pad instead). The in-game check below settles it: if
  the 7.2 client does not apply the sealed config, the field is sent empty, as Starlight
  (kitkat-multiverse) does, never in the 3.4 XOR form. The client falls back to its defaults when
  it cannot read the blob, so neither outcome blocks login.
- A `CryptoError` while sealing answers HTTP 500 and logs at `error!`; it means a broken key.
- Response headers: `content-type: application/json` for cur region, `text/plain` for the region
  list.

Default custom configs (agent): `client_custom_config` holds `sdkenv "2"`, `checkdevice "false"`,
`loadPatch "false"`, `showexception "false"`, `regionConfig "pm|fk|add"`, `downloadMode "0"`,
`codeSwitch [4334]` and `coverSwitch [40]`; `region_custom_config` the same keys with
`regionConfig "pm"` and `coverSwitch [40, 41, 42]`. These are the values AstaPS
(`RegionHandler.java`) and Starlight (kitkat-multiverse) (`Source/Starlight/Config.cs`) agree on,
AstaPS's for the cur-region copy; Starlight's extra codes 3201, 3237, 3248 and 3628 are
unverified and left out. Key order is kept as written in config, since the client is reported to
be sensitive to it (AstaPS pins its literal in a test).

### Gate ticket (`open-shen-transport/src/ticket.rs`)

The ticket is written by dispatch and read by the gate, two servers that may share only
`open-shen-transport` (001), so it lives there (agent).

```rust
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GateTicket { pub client_version: String, pub region: Region }

impl GateTicket {
    pub const PREFIX: &'static str = "os1";
    /// `os1:<client_version>:<region>`, at most 80 bytes: the signed part.
    pub fn body(&self) -> String;
    /// `<body>:<sig>`, `sig` the unpadded base64url SHA256withRSA of `body` by the server key.
    pub fn encode_signed(&self, keys: &RsaKeys) -> String;
    /// Version and region are checked only after the signature verifies.
    pub fn parse(text: &str, server: &rsa::PublicKey) -> Result<Self, TicketError>;
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum TicketError {
    #[error("ticket is empty")]
    Empty,
    #[error("ticket does not start with os1:")]
    UnknownFormat,
    /// Any count but 3 or 4; three fields is an unsigned ticket, `Signature`.
    #[error("ticket has {0} fields, expected 4")]
    Shape(usize),
    #[error("ticket signature is missing or does not verify")]
    Signature,
    #[error("client version {0:?} is not [A-Za-z0-9.]{{1,32}}")]
    BadVersion(String),
    #[error("region: {0}")]
    Region(#[from] SubjectError),
}
```

- The gate turns `client_version` into a `Version` with `Version::from_client_version` and builds
  the `TicketReading` of `008_PROTO_REPO`. A ticket naming another region is ignored with a warn
  (the client was sent to the wrong gate's region by a misconfigured URL).
- The signed text is `body()`, exactly `os1:<client_version>:<region>` as UTF-8, and the ticket
  is that text, `:`, then the signature. `parse` splits on `:`, verifies the signature over the
  first three fields joined back with `:` using `verify_server` and the server key's public half,
  and only then checks the fields. A ticket with no signature field or an empty one is
  `Signature`, as is one that fails verification.
- Signed with the server key: a ticket the gate accepts was issued by dispatch for that version
  and region, so the gate may trust both fields. With a 2048-bit server key the signature adds
  342 characters (about 424 bytes in all). A ticket that fails `parse` (signature included) is
  treated as absent, with a throttled warn, and detection falls back to the first-packet cmd id;
  it never refuses the session by itself. Account binding is not its job; the combo token does
  that (`023_SDK_ACCOUNTS`).
- 7.2: `GetPlayerTokenReq.ticket` is field 965 in v72 (`009_PROTO_V72`), so a 7.2 gate reads the
  ticket and detects the version by it; a client that sends none still falls back to the cmd id.

### The 7.2 data gaps

- **Hotfix fields.** The official response carries the resource and data version fields the
  client compares with its local files. No 7.2 response is in the references (AstaPS ships 7.0
  for the global PC client and 7.1 for Android CN only). With no `[[dispatch.hotfix]]` entry for
  the client's exact version, every hotfix field is left at its default (0 or empty, no
  `res_version_config`). An all-zero entry, which sends the same fields, lets the 7.2 client skip
  the resource download and enter the world. Sending the revisions its install holds without
  base URLs is worse: the 7.2 client fetches `client_silence` data from an empty URL and stops on
  `-9000` (in-game, 11-18-2026). An operator serving a CDN adds the URLs and revisions as a
  hotfix entry. Nothing is invented here.

```rust
// open-shen-transport/src/hotfix.rs
/// The exact version's entry or none; revisions without URLs stop the 7.2 client on `-9000`.
pub fn hotfix_for(version: &str, config: &[HotfixConfig]) -> Option<HotfixConfig>;
/// Dispatch's rule, without its parse: a game deployed alone loads entries dispatch never checked.
pub fn check_hotfix(config: &[HotfixConfig]) -> Result<(), String>;
```

  In AstaPS's 7.0 hotfix file the revisions map to `ResVersionConfig.Version`,
  `ClientSilenceDataVersion` and `ClientDataVersion`, the `res_version_config.version`,
  `client_silence_data_version` and `client_data_version` keys of a hotfix entry.
- **Version-dependent `RegionInfo` fields.** Starlight-Protocol's base `RegionInfo` stops at field
  36; its V70 dump has eleven more unnamed string fields (37 to 47). `RegionInfo` and
  `QueryCurrRegionHttpRsp` are Base messages with a per-version numbering (`008_PROTO_REPO`,
  `009_PROTO_V72`), so such a field enters the v72 schema when a check shows the client needs it,
  without a reshuffle. Today's fields keep their numbers in every version, as Starlight-Protocol's
  V65, V66 and V70 dumps show.

### HTTP (`http.rs`)

| Method and path | Answer |
|---|---|
| `GET /query_region_list` | above |
| `GET /query_cur_region/{region}` | above |
| `GET /query_security_file` | empty `text/plain` body (hk4e-api does the same) |
| `GET /healthz` | 200, empty body (human answer on 011's global ping: HTTP health, no broker ping) |

No other route; the fallback is 404. `start` returns `HttpService { router, background }` with
one gate list poll per configured region, the maintenance reload and subscription, and one
`Presence` per configured region (an empty `commands` list) in `background` (`022_SERVER_FACADE`).
Both routes read the peer through `serve_http`'s connect info.

`GET /query_cur_region` is limited per client address (human: on by default, configurable):
bootstrap's `AddressLimiter` (sdk's registration limiter, shared), a sliding window of
`cur_region_limit_per_minute` answers a minute per address, IPv6 per /64, counted per dispatch
instance. Default 120 (agent, raised from 30): a client asks once per login attempt, so a
household, a cafe or a carrier-grade NAT sharing one address stays under it, while a flood is
held to 240 RSA private key operations a minute per address. Over the limit: HTTP 429, empty body, before any decision or sealing.
`0` switches it off. The region list is not limited (no private key operation). The limiter
remembers at most 65,536 attempts across addresses, the oldest forgotten first, so a flood from
rotating addresses costs it O(1) a request and bounded memory (agent).

Address rotation still reaches sealing at full rate, so sealing also takes a permit of
`cur_region_max_in_flight` (default 64, agent: sealing is two RSA private key operations, so 64
waiting is well under a second of work and keeps the unbounded blocking pool from filling). No
permit free: HTTP 503, empty body, at once. `0` switches the cap off.

```rust
#[derive(Debug, thiserror::Error)]
pub enum DispatchError {
    #[error("keys: {0}")]
    Crypto(#[from] CryptoError),
    #[error("encode: {0}")]
    Proto(#[from] ProtoError),
    #[error("broker: {0}")]
    Broker(#[from] BrokerError),
    #[error("another dispatch registered with this id in region {0}")]
    Superseded(String),
    #[error("http: {0}")]
    Http(Box<HttpServeError<DispatchError>>),
}
```

## Persistence

None of its own. Dispatch is stateless; its gate table rebuilds from node's lists within one
poll of a restart, and runtime maintenance windows are read from sdk's `setting` table
(`023_SDK_ACCOUNTS`, its migration `0007_sdk_settings_audit.sql`; key `maintenance/<region>`,
value a `StopServerWindow` as JSON).

## Events and intents

None inside the game. Consumes the broker topic `G.sdk.setting.changed`; requests
`R.node.server.list` in every configured region and `G.sdk.setting.list`.

## Packets

No game packets. HTTP bodies use these messages of `open_shen_proto::game`: Shared
`QueryRegionListHttpRsp`, `RegionSimpleInfo`, `ResVersionConfig`, `StopServerInfo`,
`ForceUpdateInfo`; Base (`base/proto/dispatch.proto`) `QueryCurrRegionHttpRsp` (with the
`detail` oneof: `force_update`, `stop_server`) and `RegionInfo`, encoded per client version through
`Version::encode_standalone`. Their current numbering is the same
in Starlight-Protocol's base and its V65, V66 and V70 dumps.

Ordering the client depends on: region list, then cur region on the URL it named, then KCP to the
address and with the secret from that same cur region response. A cur region answer whose gate
stops before the client connects fails that one login; the client retries dispatch.

## Data

None. No resource pack table is read; hotfix values are config (above).

## Tests

Unit tests:

- `version.rs`: `client_version_parses_prefix_and_three_numbers`,
  `client_version_rejects_missing_numbers_and_overlong_text`.
- `gates.rs`: `a_listed_gate_is_chosen_at_its_kcp_address`,
  `a_kcp_address_that_is_not_an_ip_is_served_by_name`,
  `a_gate_without_a_usable_kcp_endpoint_is_skipped`,
  `a_new_list_replaces_the_region_and_forgets_pending_picks`, `a_cleared_region_has_no_gate`,
  `choose_takes_the_least_loaded_live_gate`, `choose_skips_draining_and_full_gates`,
  `pending_picks_order_gates_but_never_make_one_look_full`,
  `choose_in_an_empty_or_unlisted_region_returns_none`,
  `a_bare_ipv6_kcp_address_takes_its_port_after_the_last_colon`.
- `http.rs`: `query_cur_region_answers_503_while_sealing_is_at_its_cap`,
  `a_zero_cap_leaves_sealing_unbounded`.
- `maintenance.rs`: `a_runtime_window_replaces_the_config_window`,
  `an_empty_setting_falls_back_to_the_config_window`,
  `an_unparsable_or_inverted_setting_is_skipped`, `reload_replaces_every_entry`,
  `settings_outside_the_maintenance_prefix_are_ignored`,
  `a_change_older_than_the_region_s_last_is_dropped_and_an_unstamped_one_applies`,
  `a_listed_window_older_than_the_region_s_last_still_applies`.
- `cur_region.rs`: `decide_checks_region_then_version_then_stop_window_then_gate`,
  `an_unaccepted_version_answers_force_update_with_the_configured_url`,
  `inside_the_stop_window_a_listed_ip_is_still_served`,
  `the_stop_reply_carries_the_hotfix_region_info_and_nothing_to_connect_with`,
  `every_failure_reply_carries_a_region_info`,
  `the_success_response_carries_the_chosen_gates_address_and_the_region_secret`,
  `every_gate_of_a_region_is_served_with_the_same_secret`,
  `the_region_secret_is_derived_from_the_name_not_the_title`,
  `a_client_version_without_a_built_codec_answers_not_found_version_config`,
  `a_matching_hotfix_entry_fills_the_resource_fields`,
  `without_a_hotfix_entry_every_resource_field_is_empty`,
  `a_hotfix_entry_leaves_the_fields_it_omits_empty`,
  `the_response_ticket_names_the_request_version_and_region`.
- `region_list.rs`: `the_region_list_offers_only_regions_accepting_the_client_version`,
  `a_built_version_no_region_accepts_is_offered_every_region`,
  `a_version_without_a_built_codec_no_region_accepts_is_retcode_fail_only`,
  `the_dispatch_url_uses_public_url_then_forwarded_headers_then_host`,
  `the_value_a_trusted_proxy_appends_wins_over_the_client_value`,
  `host_values_that_would_bend_the_url_are_refused`,
  `a_region_list_without_a_version_is_retcode_fail_only`,
  `region_list_golden_bytes_match_for_a_fixed_ec2b` (one region, fixed secret, pinned base64).
- `seal.rs` (test keys under `tests/fixtures/`):
  `a_loaded_key_id_seals_with_that_client_key`,
  `an_unknown_or_unparsable_key_id_gives_plain_base64_and_an_empty_sign`,
  `the_region_config_decrypts_with_the_server_private_key`,
  `client_config_xor_round_trips_with_the_pad`. Chunking and signing are tested in 004.
- `ticket.rs` in `open-shen-transport`: `ticket_round_trips_through_encode_and_parse`,
  `ticket_parse_rejects_unknown_prefix_wrong_shape_and_bad_version`,
  `ticket_parse_rejects_the_reserved_region_name`, `the_signed_part_fits_in_80_bytes`,
  `a_ticket_with_an_altered_field_fails_the_signature`,
  `an_unsigned_or_empty_signature_ticket_is_a_signature_error`,
  `a_ticket_signed_by_another_key_fails_the_signature`.
- `config.rs`: `the_http_section_takes_the_proxy_keys_sdk_takes`,
  `load_config_rejects_a_region_named_global`,
  `load_config_rejects_an_accept_version_without_minor`,
  `load_config_rejects_custom_config_that_is_not_json`,
  `default_custom_configs_carry_the_agreed_code_and_cover_switches`,
  `the_heartbeat_interval_comes_from_the_broker_section_and_must_be_above_zero`.
- Integration, `tests/dispatch.rs` on the in-process broker: a fake node lists a gate,
  `GET /query_cur_region/dev` returns it, node stops listing it, and after the next poll (paused
  time) the same request answers `FAIL`; a node that fails the list request keeps the last list
  for 15 s, then leaves the region without a gate; a stop window admits the address a trusted
  proxy forwards and refuses the same address sent straight; the third request a minute from one
  address answers 429 under a limit of 2. A fake sdk serves `G.sdk.setting.list`: a
  `maintenance/dev` window it lists at start turns the answer into `STOP_SERVER` with the
  window's message, and an empty value published on `G.sdk.setting.changed` serves again; a
  `maintenance/dev` setting published on `G.sdk.setting.changed` turns the next answer into
  `STOP_SERVER` with no list between; a list sdk fails after one that held a window keeps that
  window; with sdk
  failing the list at start dispatch serves on the config window, takes sdk's window at the next
  60 s list, and falls back to the config window on an empty change. Two regions' fake nodes each
  receive `R.node.server.register` from dispatch's global identity with no endpoints, then a
  heartbeat, then `R.node.server.unregister` on shutdown; a `SUPERSEDED` heartbeat answer in one
  of two regions ends the background with `DispatchError::Superseded`, after the other region's
  node got `R.node.server.unregister`. A 7.2 client where the only region accepts 7.1 gets that
  region in the list, and its `dispatch_url` answers `CLIENT_FORCE_UPDATE` with the
  `force_update_url`.

In-game checks live in `docs/CATALOGUE.md` (14.5, the PLT features) under the feature each
proves:

- Region list and the sealed custom config: PLT-53, PLT-52, PLT-54.
- Gates and the signed ticket: PLT-59, PLT-55.
- Hotfix, versions and the region request limit: PLT-56, PLT-57, PLT-60.
- Maintenance windows: PLT-58, PLT-250.

## References

- hk4e-sources (under `data/jenkins/jenkins_hk4e/workspace/hk4e_3.4_dev/`):
  `dispatch/src/network/http_session.cpp` (`queryRegionList`, `queryCurrRegion`,
  `getCurrRegionInfo` with retcodes 1, 11 and 20, stop-server white IPs, `getGateserverInfo`,
  `encryptRegionInfo` per `key_id`), `dispatch/src/gateserver_mgr.cpp` (`addGateserver`,
  `delGateserver`, `grabGateserver`, `syncGateserverLoad`),
  `dispatch/src/network/gateserver_session.cpp` (gates announcing address and load),
  `framework/gamecore/src/utils/server_load_balance_mgr.cpp` (threshold buckets, random pick,
  `choose_add_load`).
- Starlight (`Source/Starlight.SDK/`): `Services/DispatchRegionCache.cs` (Ec2b secrets derived
  per region, XORed client custom config, region list per host, no gate expiry, empty ticket),
  `Http/Endpoints/RegionEndpoints.cs` (`content` and `sign` body), `DispatchService.cs`
  (heartbeat subscription), `DispatchConfig.cs`, `Resources/Protobuf/define.proto`.
- hk4e-api: `src/main/java/org/httpsrv/controllers/Region.java` (maintenance as retcode 11, version
  mismatch as retcode 20, custom configs, `query_security_file`),
  `src/main/java/org/httpsrv/algorithms/RSA.java` (`encryptAndSignRegionData`: 245-byte chunks,
  SHA256withRSA).
- AstaPS: `src/main/java/emu/grasscutter/server/http/dispatch/RegionHandler.java` (7.2 response
  without hotfix data, RSA-sealed region custom config, plain content for clients without
  `dispatchSeed`),
  `src/main/java/emu/grasscutter/server/http/dispatch/RegionVersionConfigLoader.java` and
  `data/version/7.0.0/OSRELWin7.0.0.json` (per-version hotfix data).
- Starlight (kitkat-multiverse), 7.x evidence: `Source/Starlight/Config.cs` (`SaveDefaultConfig`
  custom config switches), `Source/Starlight.SDK/Services/DispatchRegionCache.cs` (`GetRegion`
  never sets `region_custom_config_encrypted`, and its client logs in).
- Starlight-Protocol: `Starlight.Protocol.Base/define.proto` (`QueryCurrRegionHttpRsp`,
  `RegionInfo`), `Starlight.Protocol.V70/autogenerated/all.proto` (`RegionInfo` fields 37 to 47).
- Grasscutter: `src/main/java/emu/grasscutter/server/http/dispatch/RegionHandler.java`.

## Tasks

- [x] `ticket.rs` and `settings.rs` in `open-shen-transport`: tests with a `todo!()` body, watch
  them fail, implement (after 004's `sign_server`).
- [x] Tell the `026_GATE_SESSION` owner the `GateTicket` API (so far only in the run report).
  Done: 026 lists `GateTicket::parse` among its inputs and the gate's `session/detect.rs` uses it.
- [x] `proto/dispatch.proto` with its lock file entries, and the `G.dispatch.gate.heartbeat`
  catalogue constant.
- [x] `version.rs` and `config.rs` with `load_config` validation, tests first.
- [x] `hotfix.rs`: the built-in revision tests first, then `hotfix_for`.
- [x] `hotfix.rs`: the built-in revisions removed after the 11-18 in-game run, tests first.
- [x] `HotfixConfig`, `ResVersionConfigToml` and `hotfix_for` moved to `open-shen-transport`
  (human, 031), dispatch's use unchanged.
- [x] `gates.rs`: table tests first, then `GateTable`.
- [x] `maintenance.rs`: tests first, then `Maintenance` and its reload task (after 023's settings
  subjects).
- [x] `encrypt_to_server` in `open-shen-crypto` (with 004's owner); `seal.rs` with the test key
  fixtures, tests first.
- [x] `region_list.rs` and `cur_region.rs`: decision and builder tests, the golden region list,
  then implementation (after `RegionInfo` and `QueryCurrRegionHttpRsp` are Base messages with
  `Version::encode_standalone`).
- [x] `gate_list.rs`, `http.rs`, `lib.rs` (`start` with one `Presence` per configured region,
  `run`); the integration test.
- [x] Create `src/open-shen-dispatch/INDEX.md` with the in-game checks above.
- [x] Full gate from `rust.md`.
- [x] Client address through the helper sdk uses (023's `client_ip`, moved to
  `open-shen-bootstrap`), replacing `trust_forwarded` and the first hop; the peer is no longer an
  `Option` (open question 4, human).
- [x] The gate cap checks `online` only; `GET /query_cur_region` limited per client address
  (open question 5, human), tests first.
- [x] Gates from node's `R.node.server.list` in place of `GateHeartbeatNotify` and the table's
  expiry (open question 6, human), tests first.
- [x] `GateHeartbeatNotify`, `G.dispatch.gate.heartbeat` and the gate's sender are removed from
  `open-shen-transport` and `027_GATE_ROUTING`.
- [x] A maintenance change older than the region's last applied one is dropped (023's setting
  stamps), test first. The list heal test came after the code and was checked by making `reload`
  skip an older entry, which fails it.

## Open questions

1. Settled by 023's build: the `G.sdk.setting.list` and `G.sdk.setting.changed` lines and the
   `Setting*` messages are in `open-shen-transport` (`catalogue::sdk`, `proto/sdk.proto`), with
   dispatch among `G.sdk.setting.list`'s callers; dispatch uses them as built.
2. Answered (human): `serve_http` (022) serves with connect info, so every handler sees the
   peer, and the peer is the final client address fallback everywhere. Built on 023's branch.
3. Answered (human): `open-shen-transport` may depend on `open-shen-crypto` (and `rsa`,
   `base64`) for the signed `GateTicket`'s `sign_server` and `verify_server`; 001's dependency
   row names crypto. Built as is.
4. Answered (human): dispatch resolves the client address in sdk's order (023's Client address
   rule) through one helper and one config shape both servers share. Built: bootstrap's
   `HttpConfig`.
5. Answered (human): the cap check uses `online` only, `pending` orders only, and
   `GET /query_cur_region` gets a per-client-address limit, on by default and configurable.
   Built: `cur_region_limit_per_minute`, default 30.
6. Answered (human): dispatch reads node's gate list and drops `GateHeartbeatNotify` and its own
   expiry. Built against `R.node.server.list`.
7. Agent choice, open to the human: when node fails a list request, dispatch keeps the region's
   last `SUCC` list until it is 15 s old (node's default `server_ttl_ms`) instead of clearing it
   at once, so one blip does not fail every login of the region for a poll. The cost: a gate that
   died just before the last list can be offered for up to 15 s more. Keep it, or clear at once?
   Answered (human, 11-26-2026): keep 15 s, as built.

## Progress

- [11-16-2026] (14:01:59) M1 slice, everything that needs no node presence and no sdk settings
  rpc. Built `ticket.rs`, `settings.rs` (with `MAINTENANCE_PREFIX`), `proto/dispatch.proto` and
  `catalogue::dispatch::GATE_HEARTBEAT` in `open-shen-transport`; in dispatch `version.rs`,
  `config.rs`, `hotfix.rs`, `gates.rs`, `maintenance.rs`, `seal.rs`, `region_list.rs`,
  `cur_region.rs`, `heartbeat.rs`, `http.rs`, `lib.rs` and the three-line `main.rs`; the first
  integration test. Every listed unit test was written first and seen failing on `todo!()`.
  - Not built: one `Presence` per region in `start` (`028_NODE` is not on main); the maintenance
    reload task and its `G.sdk.setting.*` subscription (open question 1); the integration tests
    for the fake sdk and the fake nodes. `run` skips `serve_ping`, which fails for global kinds
    (011 open question 3, since answered: HTTP `/healthz`, below).
  - Deviations: `Maintenance::apply` and `reload` take `(key, value_json)` pairs instead of the
    `Setting` message, so the reload task maps `Setting` once it exists. `decide` takes an `Ask`
    (region, query, client IP) and a `Now` (monotonic gate ms, Unix seconds for windows), since
    one `now_ms` cannot serve both clocks and the plan's list trips clippy's argument limit.
    `ForceUpdate`, `Stopped` and `NoGate` carry the client's `Version`, so `NoGate` is encoded
    per version too. The hotfix is looked up in `build_cur_region`, not carried in `Serve`
    (clippy's variant size limit). `DispatchState` keys its maps with `HashMap`, as `Region` has
    no `Ord`. `DispatchError` adds `Proto` and `Http`. No `KeyConfig`: `keys_dir` sits on
    `DispatchConfig`.
- [11-16-2026] (14:21:38) Review fixes. An unknown client IP (no peer, nothing trusted forwarded)
  now matches no allow list, where it was `0.0.0.0` and matched a listed `0.0.0.0`; the stop
  window in-game check says it needs `trust_forwarded` behind a proxy. `GateTable::expire` logs
  each expiry itself, so one found by `choose` is logged too. `accept_versions` entries must be
  in the form `major_minor` prints (`07.2` refused). The cur region answer is decided, signed
  and sealed under `spawn_blocking`. Clock conversions saturate through `TryFrom`.
  `StopServerWindow` fields are `begin_unix_secs` and `end_unix_secs`, still `begin` and `end`
  in JSON and TOML. `GET /healthz` answers 200, per the human answer on 011's global ping. The
  pending reset and check order tests now fail on the regressions they name, and the golden
  region list is pinned to `tests/fixtures/region_list.b64`. The `GateTicket::parse` doc says
  shape is checked before the signature. Open questions 3 and 4 added.
  - Rejected: bounding `GateTable`'s expired set (server ids come from each server's `[server]
    id`, and only configured regions reach the table, so both are bounded by the deployment);
    switching to the last or a counted `X-Forwarded-For` hop (open question 4); reusing
    `open-shen-crypto`'s test keys (that directory also loads `client/3.der`, which dispatch's
    unloaded key id test needs absent, and transport's tests would read another crate's
    fixtures); rewriting the branch history to move the
    `proto/dispatch.proto` index line and split the `GateTicket` and `StopServerWindow` commit
    (`commits.md` forbids rebasing a branch this agent did not create).
  - Deviation: dev-only `tower` (`ServiceExt::oneshot` in `tests/dispatch.rs`), already in the
    lock through `axum`, is not in the checked crate list above.
- [11-16-2026] (15:22:18) Cross-branch critique. `trust_forwarded`'s doc now says the proxy must
  replace `X-Forwarded-*`, never append. Open questions 4 (the spoofable first hop), 5 (`pending`
  exhaustion and the missing rate limit) and 6 (gate liveness reported to node and to dispatch)
  carry the rest; none is built, since each needs a design answer. Transport's crypto dependency
  stays as built, pending open question 3.
- [11-17-2026] (16:13:09) Checked against the human answer on 011's global ping: `GET /healthz`
  already answers 200 with an empty body, so nothing changed. Open question 4 now names sdk's
  `trusted_proxies` keys; dispatch's client IP stays as built until it is answered.
- [11-17-2026] (19:30:52) From 023's branch: open questions 2 and 4 answered by the human.
  `serve_http` now serves with connect info, so `cur_region` gets the peer (its `None` case is
  left only for a router served without `serve_http`). The shared client address helper is a
  task here, not built.
- [11-17-2026] (20:37:31) Human answers on open questions 4 to 6, built.
  - Client address: `client_ip` and sdk's `[sdk.http]` struct moved to
    `open-shen-bootstrap/src/client_ip.rs` as `HttpConfig` (beside `serve_http`; 001's dependency
    table needs no change, bootstrap only gains `ipnet` behind `http`). `[dispatch.http]` is that
    struct, so dispatch takes `trusted_proxies`, `trusted_proxy_count` and
    `trust_cf_connecting_ip`; `trust_forwarded` is gone and refused as an unknown key. The
    forwarded origin of the region list is believed only from a trusted peer
    (`HttpConfig::trusts`). Both routes take `ConnectInfo` directly, so the `None` peer and its
    stale comment are gone.
  - Gate cap: `online < max` only; `pending` orders.
  - Rate limit: sdk's registration limiter moved to bootstrap as `AddressLimiter`;
    `cur_region_limit_per_minute = 30` per address a minute, 0 off, 429 past it.
  - Gates from node: `gate_list.rs` polls `R.node.server.list { kind: Gate }` per region every
    5 s; `GateTable` is `replace`, `clear` and `choose`; `heartbeat.rs`, `Observe`, the expiry,
    the sweep and `DispatchError::HeartbeatsEnded` are gone. `Now` keeps only `unix_secs`; the
    limiter runs on `Shared::uptime_ms`. Left to other owners: dropping `GateHeartbeatNotify`,
    `GateState` and `catalogue::dispatch::GATE_HEARTBEAT` from `open-shen-transport`, and the
    gate's sender from 027.
- [11-17-2026] (21:33:46) Review fixes.
  - `AddressLimiter` (bootstrap): one arrival-ordered queue and a count per address replace the
    per-call sweep, so `admit` is amortised O(1); at most 65,536 attempts are remembered, the
    oldest forgotten first. sdk's registration limit behaves as before below that.
  - `cur_region_max_in_flight` (default 64, 0 off): a semaphore before `spawn_blocking`; 503 past
    it.
  - A failed node list keeps the last good one for 15 s (rule 1, open question 7); warnings are
    throttled per region and kind and reset on recovery.
  - `base_url` takes the proxy's own (last) forwarded values, checks the proto and host, and
    falls back to `http.listen` for a missing or bad `Host` (Responses rule 3).
  - Bare IPv6 `kcp` addresses split on the last `:`; names are checked (rule 2).
  - `DispatchError::Broker` was never built and is gone; it returns with the maintenance
    subscription. `start` stays `async` (rejected review point): 022's facade gives sdk and
    dispatch one `async fn start`, and the maintenance subscription it is planned to start awaits
    the broker.
  - Noted: a stale `online` may let a burst exceed the cap (accepted, human).
- [11-17-2026] (22:04:32) Post-merge cleanup: `GateHeartbeatNotify`, `GateState`,
  `proto/dispatch.proto` and `G.dispatch.gate.heartbeat`'s constant are removed from
  `open-shen-transport`, and 027 no longer names the heartbeat period its dispatch sender used.
- [11-17-2026] (22:06:36) Post-merge cleanup: node and dispatch share
  `catalogue::node::DEFAULT_SERVER_TTL_MS` in `open-shen-transport`, so
  `node_server_ttl_matches_the_default_in_node_config` and its `include_str!` of node's config
  are gone.
- [11-17-2026] (22:07:10) Post-merge cleanup: open question 3 closed by the human answer (transport
  may depend on `open-shen-crypto`; 001's row already names it). Nothing in the code changed.
- [11-17-2026] (22:21:47) Post-merge cleanup: the `010_INTERNAL_MESSAGES` dependency for
  `proto/dispatch.proto` is dropped (the file is deleted), and rule 1 names
  `catalogue::node::DEFAULT_SERVER_TTL_MS` for the 15 s in place of the removed test.
- [11-17-2026] (23:54:50) Correction to the 22:04:32 entry: 027 names the heartbeat period again, as
  its node presence period `[broker] heartbeat_interval_ms` (027's 22:21:47 entry).
- [11-18-2026] (00:02:24) From 026's review fixes: the token request field is `ticket` (v72 965),
  so the "7.2 gap" note under the ticket and the ticket in-game check no longer say a 7.2 gate
  cannot read it; the same check in `src/open-shen-dispatch/INDEX.md` follows.
- [11-18-2026] (14:15:54) From 024's build: sdk's client routes now share the all-in-one's merged
  listener with `/query_region_list` and `/query_cur_region`, which an end-to-end test in
  `src/open-shen/src/all_in_one/edge.rs` drives after the sdk logins. 024's announcement board
  copies `base_url`'s proxy rule (`last_value`, `is_host`) for its banner URLs.
- [11-18-2026] (16:50:27) In-game: the built-in 7.2 revisions make the client download
  `client_silence` data from an empty base URL and stop on `-9000`. A `[[dispatch.hotfix]]` entry
  with only `version = "OSRELWin7.2.0"` (every revision 0) skips the download and enters the world.
- [11-18-2026] (16:55:29) Fix for the 16:50:27 run: `BUILTIN_REVISIONS` and `BuiltinRevisions` are
  gone, so a client version with no `[[dispatch.hotfix]]` entry gets every hotfix field at its
  default, the fields the all-zero entry sent when it entered the world. The override path is
  unchanged. New
  tests `a_version_without_an_entry_has_no_hotfix` and
  `without_a_hotfix_entry_every_resource_field_is_empty` were seen failing first; the two entry
  tests are renamed off "built-in". The hotfix in-game check is reworded and still unticked.
- [11-18-2026] (17:02:42) From the 16:55:29 fix's review: the `hotfix_for` doc comment now states
  its contract (the exact version's entry or none) here and in the code.
- [11-18-2026] (18:20:37) From 031 (human: "Build it: shared config home."): `HotfixConfig`,
  `ResVersionConfigToml` and `hotfix_for` moved with their tests from `config.rs` and `hotfix.rs`
  to `open-shen-transport/src/hotfix.rs`; dispatch imports them from there and behaves as before.
  The game reads the same `[[dispatch.hotfix]]` entries and keys them by the gate ticket's
  client version, the text dispatch keys them by. No test added, the move changes no behaviour.
- [11-18-2026] (18:33:27) From 031: the duplicate hotfix version check moved to
  `open-shen-transport`'s `check_hotfix`, which the game shares; dispatch keeps its parse check
  and behaves as before. Covered by
  `load_config_rejects_an_inverted_stop_window_and_bad_hotfix_versions`.
- [11-18-2026] (19:30:21) M1 audit gaps: node presence and runtime maintenance.
  - `presence.rs`: `start` spawns `register_with_node` per configured region (no endpoints, no
    commands, default load, `[broker] heartbeat_interval_ms`, read by `load_config` into
    `DispatchConfig::heartbeat_interval` and refused at 0); `Superseded` stops the presence and
    ends with the new `DispatchError::Superseded`, shutdown stops it with an unregister.
  - `maintenance.rs`: `start` subscribes `G.sdk.setting.changed` (fan-out) before it returns, a
    failed subscribe being the re-added `DispatchError::Broker`; `follow` lists
    `maintenance/` at once and every 60 s, maps each `Setting` to its `(key, value_json)` for
    `Maintenance::reload`, applies each change between, keeps the last list when sdk fails, and
    warns through `Failures`, moved from `gate_list.rs` to `lib.rs` with a label.
  - Tests seen failing on `todo!()` first: the heartbeat config test, two fake sdk tests and two
    fake node tests in `tests/dispatch.rs`. Every dispatch test config now has a `[broker]`
    section, which `load_config` requires, as gate's and sdk's do.
  - In-game check added on `src/maintenance.rs` (a `maintenance/dev` row in sdk's `setting`
    table), unticked; no admin command writes settings yet (035).
- [11-18-2026] (19:54:27) Review fixes on the M1 audit gaps.
  - `lib.rs`: the background tasks join under a `stopping` child token as in sdk, so a
    superseded region ends dispatch only after every other region's presence unregistered.
  - `maintenance.rs`: a list's bad values count once and are named in one warning; a bad change
    is warned unthrottled, so the list's count cannot hide an operator's put.
  - Tests added in `tests/dispatch.rs`:
    `a_window_sdk_publishes_stops_the_region_before_the_next_list` and
    `a_failed_list_keeps_the_windows_sdk_listed_last` (both seen failing against a broken
    `follow`); the superseded test now runs two regions. The warning change gets no test
    (log output, `testing.md`).
- [11-18-2026] (19:59:15) Second review fix: the superseded test reads eu's unregister with a zero
  timeout, so it fails when a first-error abort leaves that unregister to a detached publish
  (seen failing against that regression).
- [11-28-2026] (09:12:59) Coverage sweep of the 13 open items against main
  (`docs/plan-sweep-031-025-038-067-060-071-037`). No GAP, so no code changed.
  - DONE: telling 026 the `GateTicket` API; 026 lists `GateTicket::parse` and the gate's
    `src/session/detect.rs` verifies tickets with it.
  - STALE, the 12 `**In-game:**` items of the Tests list: copies of the checks `docs/CATALOGUE.md`
    holds under PLT-52 to PLT-250 (14.5), where their state lives (all open there; none was run in
    this task). The list now names the catalogue features.
- [12-06-2026] (07:22:24) In-game FAIL A-40 (PLT-57): with `accept_versions = ["7.1"]` the 7.2
  client got an empty region list and stopped on 4205. A version no region accepts is now offered
  every region, so query_cur_region answers the force update (Responses, region list rule 2).
  A version without a built codec that no region accepts now gets `retcode = FAIL` only, as
  official refuses a version it has no config for.
