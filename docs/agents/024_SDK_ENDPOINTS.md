# Human - SDK Endpoints

"This has some of the code, but Starlight's SDK is also a good reference."

"Auto-create switch, admin create, and registration page. Auto-create & admin create are useful.
Registration for production deployments."

"UGC / custom dungeons, Limited-time activities, Recharge / payment"

"Account ban (sdk)"

"Runtime, Starlight-Patch model"

---

# Agent - SDK Endpoints

## Scope

Builds the HTTP surface of `src/open-shen-sdk`: the framework choice, the router, the response
envelope, every endpoint group the 7.2 client calls from launch to login and during play, each
classified as implemented, static stub or omitted, with request and response shapes for the
implemented ones; the operator override directory for stub bodies; the announcement board from
config and files; the GeoIP country lookup per login; the wish history and wish details pages;
the TLS and proxy stance; the host names the patched client sends to us; the patch config endpoint the client patch (`077_CLIENT`) asks for the
server's public keys.

Human decisions this plan follows, in the ledger's words: stub-only areas (UGC and custom
dungeons, limited-time activities, recharge) answer the client so menus do not hang, with no real
logic, and recharge lists products and grants purchases by admin command only; a banned account
is refused at sdk login; the client patch reads its own config, then asks the server for its
public keys over HTTP, and sdk serves that endpoint.

Left to other plans: what the implemented endpoints do with accounts and tokens
(`023_SDK_ACCOUNTS`), the registration page and its Turnstile check (`023_SDK_ACCOUNTS`),
announcements managed through admin (not part of this design; operators edit config and files), `/query_region_list` and
`/query_cur_region` (`025_DISPATCH`, a separate binary), the reverse proxy that puts both behind one
origin (`038_COMPOSE_DEPLOY`), the all-in-one merge of the two routers (`022_SERVER_FACADE`).

## Depends on

- `023_SDK_ACCOUNTS`: `Accounts` (with `login_password(.., client, now)` and `set_country`),
  `AccountError` (with `Throttled`), `BanUntil`, `Login`, `ClientPassword`, `reveal`,
  `PasswordKey`, `IssuedToken`, `AccountRow` (with `country`), `SdkConfig`, `Registration`,
  `Turnstile`, `Accounts::verify_authkey` and `AuthkeyOwner { account, uid, region }`, and the
  one `reqwest::Client` sdk builds at `start`. This plan's config keys (`country`, `geoip`,
  `static_dir`, `announcements`, `gacha_history_days`, `pack_path`, `gate_address`) are fields of
  023's `SdkConfig`.
- `011_TRANSPORT_BROKER`: `Broker::request`, `Rpc::to`, `Scope::Region`, the catalogue line
  `R.dbgate.gacha.list`.
- `029_DBGATE` and `063_FEATURE_GACHA`: `ListGachaRecordsReq { uid, gacha_types, page, size,
  since_ms }`, `ListGachaRecordsRsp { retcode, records, more }`, `GachaRecordData { gacha_type,
  seq, schedule_id, item_id, at_ms }`; dbgate clamps `size` to 20.
- `004_CRYPTO`: `RsaKeys::load`, `RsaKeys::server_public`, `PasswordKey::public`; the patch
  config endpoint encodes the password key from `rsa`'s `PublicKeyParts::{n, e}` with `base64`
  and the server key with `rsa`'s `EncodePublicKey::to_public_key_pem`.
- `077_CLIENT`: the patch config request and the JSON it parses (below).
- `016_RESOURCES_READER` and `017_RESOURCES_TABLES`: `ResourcePack::load`, `ResourcesConfig`,
  `Area::{Names, Avatar, Weapon, Item, Gacha, Shop}`, `NameIndex`, `NameKind`, `Lang`,
  `AvatarRow.quality_type`, `MaterialRow.material_type` and the `Server/Gacha*` overlay rows; 017
  also needs an id-to-name lookup on `NameIndex` (`name(kind, lang, id) -> Option<&str>`).
  `WeaponRow.rank_level` and `MaterialRow.rank_level` (`rankLevel`) this plan adds to 017
  itself, under 017's rule that each plan adds the rows it needs.
- `022_SERVER_FACADE`: `HttpService`, `serve_http`, `start`, `run`.
- `003_TYPES` (assumed): `AccountId`.
- Crates, checked on crates.io 2026-11-16: `axum` 0.8.9 (default features: `json`, `query`,
  `form`, `tokio`, `http1`), `serde` 1.0.229, `serde_json` 1.0.154, `tokio` 1.54.1, `reqwest`
  0.13.5 (023's line). No
  `tower-http`: `axum::extract::DefaultBodyLimit` and one `axum::middleware::from_fn` cover body
  limits and request logging (agent). Path syntax is axum 0.8's `/{name}` and `/{*rest}` (checked
  in the 0.8.8 source).

## Design

### Framework and stance (agent)

- **axum 0.8.9** on the tokio runtime the servers already use; `serve` with
  `with_graceful_shutdown` gives the shutdown `022_SERVER_FACADE` needs.
- **Plain HTTP only.** The server never terminates TLS. Compose puts a reverse proxy in front
  that terminates HTTPS when a domain is configured and routes dispatch paths to dispatch
  (`038_COMPOSE_DEPLOY`). The patched client can be pointed at plain `http://` (in-game check).
- **One origin, routed by path.** The patched 7.2 client rewrites every official SDK, dispatch,
  log and static host to one configured base URL, so no handler looks at `Host`. The only host
  dependent value is the dispatch URL inside the region list (`025_DISPATCH`).
- **Lenient decoding.** Request bodies deserialise with unknown fields ignored and missing optional
  fields defaulted; a body that is not JSON at all answers the group's parameter error retcode
  with HTTP 200, because the client reads `retcode`, not the status (all three references do
  this).
- Body limit 1 MiB on every route (agent). The log sinks never read their body, so they need no
  larger one.
- **Outbound calls:** the GeoIP lookup below (one per login, cached), and 023's Turnstile check.
  Neither ever blocks a login: the lookup falls back, and only registration depends on Turnstile.
- **Client address:** bootstrap's `HttpConfig::client_ip`, per 023's Client address rule (headers
  only from a trusted proxy, else the peer); the GeoIP lookup, 023's limiters and Turnstile all
  read this one value.

### Host names the patched client sends here

From the references' route comments and configs; which ones 7.2 really calls is the first
in-game check below. All of them arrive at our one origin.

| Group | Official host (global client) |
|---|---|
| region list | `dispatchosglobal.yuanshen.com` (the per-region URL comes from our region list) |
| account, combo, mdk, shield | `hk4e-sdk-os.hoyoverse.com`, `api-account-os.hoyoverse.com` |
| static configs | `sdk-os-static.hoyoverse.com`, `hk4e-sdk-os-static.hoyoverse.com` |
| abtest | `abtest-api-data-sg.hoyoverse.com` |
| device fingerprint | `sg-public-data-api.hoyoverse.com` |
| announcements | `sg-hk4e-api.hoyoverse.com` |
| webstatic, i18n | `webstatic-sea.hoyoverse.com`, `sdk-os-static.hoyoverse.com` |
| log sinks | `log-upload-os.hoyoverse.com`, `ys-log-upload-os.hoyoverse.com` |
| log sinks | `overseauspider.yuanshen.com`, `apm-log-upload-os.hoyoverse.com` |

### Module layout

```
src/open-shen-sdk/src/http/
  mod.rs          SdkState, router, prefixed, request logging, unknown path log
  envelope.rs     Api<T>, ApiRetcode, PassportRetcode
  headers.rs      DeviceId extractor
  passport.rs     ma-passport login, verify, getConfig
  shield.rs       shield login, verify, loadConfig
  granter.rs      combo granter login, beforeVerify, getConfig, compareProtocolVersion
  device.rs       device fingerprint
  patch.rs        patch config for the client patch (077)
  geoip.rs        GeoIp, is_local
  announce.rs     Announcements, AnnouncementEntry, board and content bodies, asset route
  gacha.rs        wish history page, history_since, its tabs and rows, page_override
  gacha_details.rs  wish details page
  gacha_items.rs  ItemLabel, item_label, page_lang, the name cell both pages share
  stubs.rs        Stub table, StubSet (compiled-in bodies or the override directory)
  register.rs     023
  turnstile.rs    023
src/open-shen-sdk/static/
  *.json          one file per static stub body
```

### Router

```rust
#[derive(Clone)]
pub struct SdkState {
    pub accounts: Accounts,
    pub config: Arc<SdkConfig>,
    pub stubs: Arc<StubSet>,
    pub announcements: Arc<Announcements>,
    pub geoip: Arc<GeoIp>,
    pub patch_config: Option<Arc<str>>,   // the /starlight/patchConfig body; None: no server key
}

impl SdkState {
    pub fn load(config: Arc<SdkConfig>, accounts: Accounts, password: Option<&PasswordKey>,
        client: reqwest::Client) -> Result<Self, StateError>;
}

pub fn router(state: SdkState) -> axum::Router;   // merged after 023's Register router

/// "/mdk/shield/api/login" -> the hk4e_global and bare forms.
pub(crate) const PREFIXES: [&str; 2] = ["/hk4e_global", ""];
pub(crate) fn prefixed(path: &str) -> [String; 2];
```

- Groups the references serve under `hk4e_global` and bare paths are registered under both
  (`{P}` in the list below). The CN client is not a target, so `hk4e_cn` is not registered
  (agent).
- Request logging middleware: `debug!("{method} {path} -> {status} in {elapsed:?}")`; query
  strings are never logged (they carry tokens).
- Fallback: 404 with an empty body, and `info!("unhandled {method} {path}")` for every unknown
  request, so the in-game sweep can read the list of paths we miss straight from the log (the
  build task's ruling; no first-seen set). A known path called with a method it is not
  registered for goes the same way (`method_not_allowed_fallback`), not axum's silent 405.
  axum applies that only to routes already in the router, so `run` and the all-in-one's merge set
  it again once assembled: dispatch's paths, `/account/register` and `/healthz` answer 404 too.

### Envelope (`envelope.rs`)

```rust
#[derive(Serialize)]
pub struct Api<T: Serialize> {
    pub retcode: i32,
    pub message: Cow<'static, str>,
    pub data: Option<T>,                   // serialised as null when absent
}

impl<T: Serialize> Api<T> {
    pub fn ok(data: T) -> Self;            // retcode 0, message "OK"
}
impl Api<()> {
    pub fn fail(retcode: i32, message: impl Into<Cow<'static, str>>) -> Self;   // data null
}
// ApiRetcode::fail(self) and PassportRetcode::fail(self) -> Api<()>, message from ::message

/// Shield, granter and device groups.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum ApiRetcode {
    Success = 0,
    Fail = -1,
    SystemError = -101,
    ParameterError = -103,
    LoginFailed = -111,
    NetworkAtRisk = -115,
    AccountBanned = -201,                  // AstaPS's ban answer, with the ban text as message
    AccountNotFound = -216,
    SessionKeyError = -3201,
}

/// ma-passport group, whose client code reads its own range.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum PassportRetcode {
    Success = 0,
    InvalidRequest = -1,
    DecryptFailed = -10,
    ReloginRequired = -101,
    ParameterError = -3001,
    PasswordFormat = -3004,
    AccountNotExist = -3203,
    WrongPassword = -3208,
}
```

Values come from Starlight's `Common/Retcode.cs` and AstaPS's `MaPassportError` (the 7.2 one).
Every implemented handler maps `AccountError` through one function per enum:

| `AccountError` | `ApiRetcode` | `PassportRetcode` |
|---|---|---|
| `Password(Decrypt)` | `LoginFailed` | `DecryptFailed` |
| `Password(PlainRefused)` | `LoginFailed` | `DecryptFailed` |
| `UnknownAccount` | `AccountNotFound` | `AccountNotExist` |
| `WrongPassword` | `AccountNotFound` | `WrongPassword` |
| `TokenRejected` | `SessionKeyError` | `ReloginRequired` |
| `Throttled { retry_after_secs }` | `LoginFailed` | `InvalidRequest` |
| `Banned { until, reason }` | `AccountBanned` | `InvalidRequest` (agent: no ma-passport ban code known) |
| `BannedUnproven` | `AccountBanned`, the fixed text, no end or reason | `InvalidRequest` |
| `Deleted` | `AccountNotFound` | `AccountNotExist` |
| `Name`, `Password(Length)` on auto-create | `ParameterError` | `PasswordFormat` |
| `Store`, `Hash` | `SystemError` (and `error!`) | `InvalidRequest` (and `error!`) |

A `Banned` answer carries the message `This account is banned until <UTC date or "forever">:
<reason>` in place of the code's fixed text, so the client's dialog says why (agent). A
`Throttled` answer carries `Too many failed logins. Try again in <n> minutes.` the same way; no
reference has a dedicated code for it.
Reactivating a deleted account is an admin operation (`035_ADMIN`); the client's own reactivate
flow stays omitted (32).

### Client headers (`headers.rs`)

```rust
/// The `x-rpc-device_id` header: 1 to 128 bytes of `[A-Za-z0-9_-]`.
pub struct DeviceId(String);
impl DeviceId { pub fn parse(raw: &str) -> Option<Self>; }

impl DeviceId { pub fn from_headers(headers: &HeaderMap) -> Option<Self>; }
/// `from_headers`, warning (power-of-two throttled) when the header is absent, not malformed.
impl DeviceId { pub(crate) fn for_login(headers: &HeaderMap, path: &str) -> Option<Self>; }
```

The shield and ma-passport logins require the header (absent, repeated or malformed: shield
`NetworkAtRisk`, ma-passport `ParameterError`, as Starlight does); the granter login and every
other handler ignore the headers. The four logins read it through `for_login`: a proxy that drops
headers holding an underscore (Caddy 2.11 unless `expected_underscore_headers` lists it) refuses
every login with a 200, and the 7.2 client then stalls after its password login with nothing in
the log, so an absent header warns (agent). No handler reads `x-rpc-language` or `x-rpc-client_type`, so
no `ClientHeaders` type was built (agent).

### Endpoint groups

`{P}` marks paths registered under both prefixes. "When": L launch, A login, P during play.
Numbers are used by the shapes section.

Implemented:

- (1) `POST {P}/account/ma-passport/api/appLoginByPassword` (A): the 7.2 password login.
- (2) `POST {P}/account/ma-passport/token/verifySToken` (L): login with the cached session token.
- (5) `POST {P}/mdk/shield/api/login` (A): the older password login.
- (6) `POST {P}/mdk/shield/api/verify` (L): the older cached login.
- (8) `POST {P}/combo/granter/login/v2/login` and `/login` (A): the combo token.
- (22) `POST /device-fp/api/getFp` (L): echoes or makes a device fingerprint.
- (29) `GET /_ts` (L): server time.
- (35) `GET /starlight/patchConfig` (L, before anything else): the server's public keys for the
  client patch (077), on the path and in the shape Starlight-Patch uses, per the ledger.
- (24a) `GET /common/hk4e_global/announcement/api/getAnnList` and `getAnnContent`, and the same
  under `/common/hk4e_cn/` (P): the board built from `[sdk.announcements]` (below).
- (36) `GET /announcement/assets/{*path}` (P): banner images and other files the board names,
  from `<static_dir>/announcement/`.
- (36a) `GET /hk4e/announcement/index.html` (P): the board page the 7.2 client opens, below.
- (37) `GET /gacha/record` (P): the wish history page behind `gacha_record_url` (063), below.
- (38) `GET /gacha/details` (P): the wish details page behind `gacha_prob_url` (063), below.
- (39) `GET /dispatch/dispatch/getGateAddress` (L): the configured gate, below; 404 without one.

Static stubs (a body from `static/` or the override directory, two of them with values filled
in):

- (3) `POST {P}/account/ma-passport/api/getConfig` (L): `country_code` from the GeoIP lookup of
  the caller, per request.
- (4) `GET {P}/account/ma-passport/api/getSwitchStatus` (L): every switch off.
- (7) `GET, POST {P}/mdk/shield/api/loadConfig` (L): `guest` false, `disable_regist` from config.
- (9) `POST {P}/combo/granter/login/beforeVerify` (A): nothing required.
- (10) `GET, POST {P}/combo/granter/api/getConfig` (L).
- (11) `GET, POST {P}/combo/granter/api/compareProtocolVersion` and `getProtocol` (L): unmodified.
- (13) `GET {P}/combo/box/api/config/sdk/combo` (L): the `vals` map.
- (14) `GET {P}/combo/box/api/config/sw/precache` (L): disabled.
- (15) `GET, POST {P}/combo/guard/api/ping` and `ping2` (P): never stops or bans.
- (16) `POST {P}/combo/red_dot/list` (P): empty.
- (17) `POST {P}/combo/postman/device/setUserTags` and `setAlias` (A).
- (18) `GET {P}/mdk/agreement/api/getAgreementInfos` (A): no agreements.
- (19) `POST {P}/mdk/agreement/api/operateAgreement` (A).
- (20) `POST /data_abtest_api/config/experiment/list` (L): no experiments.
- (21) `GET /device-fp/api/getExtList` (L): empty lists.
- (23) `POST /account/risky/api/check` (A): `ACTION_NONE`, for older clients; the 7.2 sdk has no
  such path and raises a captcha only from an `x-rpc-aigis` header on a passport reply.
- (24) `GET /common/hk4e_global/announcement/api/{getAlertPic,getAlertAnn}` and the same under
  `/common/hk4e_cn/` (P): no alert; `getAlertAnn` also under `/common/hk4eugc_global/`, which the
  7.2 client asks after a top-up.
- (25) `GET /admin/mi18n/{*path}` (L): `{"version": 1}` for a `*-version.json` path, else 404.
- (26) `GET, POST {P}/mdk/shopwindow/shopwindow/listPriceTier` and `listPriceTierV2` (P): the
  recharge products' price tiers in USD, none without `pack_path` (the human's recharge stub).
- (27) `POST /log/sdk/upload`, `/sdk/dataUpload`, `/crash/dataUpload`, `/apm/dataUpload`,
  `/h5/upload`, `/common/h5log/log/batch`, `/log` (L, P): body discarded, `{"code":0}`.
- (28) `GET /perf/config/verify` (P): `{"code":0}`.
- (40) `POST {P}/account/ma-passport/api/logout` (A): empty `data`, as hk4e-api answers; the
  7.2 client sends it from Other Account at the title. The session token is not revoked: what
  the client sends with it is not recorded yet.

Omitted (404 through the fallback):

- (12) Guest login: `{P}/mdk/guest/guest/v2/login` and `/login`. There are no guest accounts
  (023); the endpoint sweep below shows whether the 7.2 client calls it.
- (30) Launcher: `/hyp/hyp-connect/api/*`, `{P}/mdk/launcher/api/*`, `/downloader/sophon/*`.
- (31) Payment: `/plutus/*`, `{P}/mdk/tally/*`, `{P}/mdk/luckycat/*` but `createOrder` (below),
  shopwindow `fetchGoods` and `getCurrencyAndCountryByIp` (the human: recharge is a stub).
- (32) Real name, binding, captcha, device grant: `/account/auth/api/*`, `/account/binding/api/*`,
  `/account/device/api/*`, and shield's `bindRealname`, `emailCaptcha`, `mobileCaptcha`,
  `actionTicket`, `reactivateAccount`, `loginByAuthTicket`.
- (33) QR login, CN passport, marketing: `{P}/combo/panda/qrcode/*`, `/account/ma-cn-*`,
  `/sdk_global/*`.
- (34) Web pages inside the client: `/webstatic/{*path}`, `/sdk-public/{*path}`.

`/account/register` (023) and the dispatch paths (025) complete the origin.

### Implemented shapes

Field names below are what the client reads; values in angle brackets are filled per request.
Strings that the references send as numbers in quotes stay strings.

**1. ma-passport password login.** Both fields are RSA-encrypted (`reveal` from 023 on each).

```rust
#[derive(Deserialize)]
pub struct PassportLoginReq { pub account: String, pub password: String }

#[derive(Serialize)]
pub struct PassportLoginData {
    pub token: PassportToken,              // { token_type: 1, token: <session> }
    pub user_info: PassportUserInfo,
    pub ext_user_info: ExtUserInfo,        // { guardian_email: "", birth: "0" }
    pub reactivate_action_ticket: &'static str,   // ""
    pub bind_email_action_ticket: &'static str,   // ""
}

#[derive(Serialize)]
pub struct PassportUserInfo {
    pub aid: String,                       // account id, decimal
    pub mid: String,                       // same
    pub account_name: String,              // username
    pub email: String,                     // masked: first and last character kept
    pub is_email_verify: u8,               // 0
    pub area_code: &'static str,           // "**"
    pub mobile: &'static str,              // "" for these and the next six
    pub safe_area_code: &'static str,
    pub safe_mobile: &'static str,
    pub realname: &'static str,
    pub identity_code: &'static str,
    pub rebind_area_code: &'static str,
    pub rebind_mobile: &'static str,
    pub rebind_mobile_time: &'static str,  // "0"
    pub links: Vec<serde_json::Value>,     // always empty
    pub country: String,                   // the GeoIP country (below)
    pub password_time: String,             // password_changed_at, decimal
    pub is_adult: u8,                      // 1
    pub unmasked_email: &'static str,      // ""
    pub unmasked_email_type: u8,           // 0
}
```

**2. verifySToken.** `{ "mid": "<account id>", "stoken": "<session>" }` calls
`Accounts::login_session`; when `mid` does not parse as an account id, the account comes from the
session token alone (`Accounts::session_owner`, 023) instead of a refusal. Data carries both
`token: { token_type: 1, token: <same session> }` and `tokens: [{ token_type: 1, token: <same
session> }]` beside `user_info` and `ext_user_info`, the same "send both so either parser finds
one" rule as shield's `id` and `uid`: AstaPS sends `tokens` and uses `mid`, Starlight
(kitkat-multiverse) sends `token` and resolves from `stoken` alone, and both log in. The in-game
check records which form the 7.2 client read. A rejected token is `ReloginRequired`, which sends
the client to the password screen.

**5. shield login.** `{ account, password, is_crypto, game_key? }`; `is_crypto: true` means
`ClientPassword::Encrypted`. Data:

```rust
#[derive(Serialize)]
pub struct ShieldLoginData {
    pub account: ShieldAccount,
    pub device_grant_required: bool,       // false for all five
    pub safe_moblie_required: bool,        // hk4e-api's spelling
    pub safe_mobile_required: bool,        // AstaPS's and Starlight's; both sent (agent)
    pub realperson_required: bool,
    pub reactivate_required: bool,
    pub realname_operation: &'static str,  // "None"
}

#[derive(Serialize)]
pub struct ShieldAccount {
    pub uid: String,                       // account id; also sent as `id` (agent)
    pub id: String,
    pub name: String,
    pub email: String,                     // masked
    pub token: String,                     // session
    pub country: String,                   // the GeoIP country (below)
    pub is_email_verify: &'static str,     // "0"
    // mobile, realname, identity_card, safe_mobile, facebook_name, google_name, twitter_name,
    // game_center_name, apple_name, sony_name, tap_name, steam_name, cx_name,
    // reactivate_ticket, device_grant_ticket, unmasked_email: all "", area_code "**",
    // unmasked_email_type "0" (a string in hk4e-api and Starlight)
}
```

The references disagree on `id` against `uid` (hk4e-api and Starlight `id`, AstaPS at 7.2 `uid`);
both are sent so either parser finds one (agent).

**6. shield verify.** `{ "uid": "<account id>", "token": "<session>" }`, same data as 5.

**8. combo granter login.** The `sign` HMAC is not checked: its key ships in every client, so it
proves nothing (agent).

```rust
#[derive(Deserialize)]
pub struct GranterLoginReq {
    pub app_id: u32,
    pub channel_id: u32,
    pub data: String,                      // JSON text, parsed into GranterLoginData
    pub device: String,
    #[serde(default)]
    pub sign: String,
}

#[derive(Deserialize)]
pub struct GranterLoginData {
    pub uid: String,                       // account id
    #[serde(default)]
    pub token: String,                     // session
    #[serde(default)]
    pub guest: bool,                       // true is refused, there are no guests
}

#[derive(Serialize)]
pub struct GranterLoginRsp {
    pub combo_id: &'static str,            // "0" (agent; the references use unrelated constants)
    pub open_id: String,                   // account id
    pub combo_token: String,
    pub data: String,                      // {"guest":false,"country_code":"<cc>","is_new_register":false}
    pub heartbeat: bool,                   // false
    pub account_type: u8,                  // 1, a normal account as the client numbers it
    pub fatigue_remind: Option<()>,        // null
}
```

`guest: false` calls `issue_combo(uid, token)`; `guest: true` answers `Fail`. A `uid` that is not
a decimal `u32` is `ParameterError`. The inner `data` carries the GeoIP country as Starlight's
granter does.

### Country (`geoip.rs`)

Every response that names a country (passport login and verifySToken `user_info.country`, shield
login and verify `account.country`, the granter's inner `country_code`, ma-passport getConfig's
`ip.country_code`) resolves it per request, the way Starlight does:

1. `GeoIp::country(client_ip)`, below;
2. else the account's stored `country` (023), on the endpoints that know the account;
3. else `sdk.country` (default `"US"`).

A login whose resolved country differs from the stored one calls `Accounts::set_country`, so the
last known country survives a lookup outage.

```toml
[sdk]
country = "US"                        # last fallback
[sdk.geoip]
enabled = true
endpoint = "http://ip-api.com/json"   # the free tier serves HTTP only, 45 requests a minute
api_key = ""                          # pro tier, with an https endpoint
timeout_ms = 2000
cache_secs = 300                      # 0: no cache
```

```rust
pub struct GeoIp {
    client: reqwest::Client,
    config: GeoIpConfig,
    cache: Mutex<HashMap<IpAddr, (String, UnixMillis)>>,   // std lock, at most 10,000 entries
    paused_until: AtomicU64,                               // unix ms; set by the rate limit
}

impl GeoIp {
    /// Two uppercase letters, or `None` for a local address, a pause, a timeout or any failure.
    pub async fn country(&self, ip: IpAddr, now: UnixMillis) -> Option<String>;
}

/// Loopback, unspecified, RFC 1918, link-local, CGNAT 100.64/10, IPv6 ULA and link-local.
pub(crate) fn is_local(ip: IpAddr) -> bool;
/// ip-api's `{"status":"success","countryCode":"DE"}`; anything else is `None`.
pub(crate) fn read_reply(body: &[u8]) -> Option<String>;
```

- The request is `GET {endpoint}/{ip}?fields=status,message,countryCode`, plus `&key={api_key}`
  when set. A local address never leaves the process, so a development stack makes no call.
- The reply's `X-Rl` (requests left) and `X-Ttl` (seconds to the window reset) headers are
  honoured: `X-Rl: 0` or an HTTP 429 sets `paused_until = now + X-Ttl`, and every lookup until
  then answers `None` without a call (Starlight's `IpApiGeoIpLookup` rule).
- Answers are cached per address for `cache_secs`, misses included (a `fail` status, a timeout,
  an unreachable endpoint), so one address costs one call per window; a miss that came with the
  rate-limit pause is not cached. When the map is full, expired entries are dropped first, then
  the oldest.
- `enabled = false` answers `None` always; the fallbacks then apply.
- Failures log at `debug!`, a pause at `info!` once per pause. The lookup never fails a login.

**22. device fingerprint.** `{ "device_fp": "<13 hex>?", .. }`; data `{ "code": 200, "msg": "ok",
"device_fp": <the sent value, or 13 random lowercase hex when empty> }`.

**29. server time.** `{ "code": 0, "message": "app running", "milliTs": "<unix ms>" }`.

**35. patch config.** No envelope, no prefix, no header requirement; the body is built once at
`start` from the loaded keys and served as is:

```json
{
  "sdkKey": "<RSAKeyValue XML of PasswordKey::public>",
  "checkSignKey": "<SPKI PEM of RsaKeys::server_public>",
  "useSdkRsa": true
}
```

The field names and key forms are Starlight (kitkat-multiverse)'s
(`Source/Starlight.SDK/Http/Endpoints/StarlightPatchEndpoints.cs`), so either patch works against
either server. `sdkKey` replaces the client's SDK password key and is in the XML form the client's
own key strings use, `<RSAKeyValue><Exponent>..</Exponent><Modulus>..</Modulus></RSAKeyValue>`
(Exponent first, no whitespace) with standard base64 of the trimmed big-endian exponent and
modulus, byte for byte what 077 embeds. `checkSignKey` is the key the client verifies dispatch
signatures with and encrypts `client_rand_key` to, as an SPKI PEM (`-----BEGIN PUBLIC KEY-----`,
64-column base64, `\n` line ends). When sdk has no password key (023's
`password_transport = "rsa_or_plain"`, so `SdkState::load` gets `None`), `sdkKey` is omitted and
`useSdkRsa` is `false`, so the patch leaves the client's SDK key as it is; otherwise `useSdkRsa` is
`true` (agent; Starlight sets it from its own skip-RSA switch).

```rust
/// Pure; pinned by golden tests against the committed keys.
pub fn rsa_key_xml(key: &RsaPublicKey) -> String;
pub fn patch_config_body(server: &RsaPublicKey, password: Option<&RsaPublicKey>) -> String;
```

`SdkState::load` loads `RsaKeys` from `crypto.keys_dir` for this body alone; sdk signs and
decrypts nothing with the server key. A keys directory without a server key logs `warn!` and
the route answers 404, so the patch keeps its embedded copy (agent: failing start would break
every sdk-only deployment that has no region keys). Keys are public halves, so the route needs no authentication. A
patch that gets a 404 or a body that does not parse falls back to its embedded copy of the
committed set (077). Changing the server's keys needs no patch rebuild.

### Wish history (`gacha.rs`)

The banner's `gacha_record_url` (063's overlay, `{schedule}` and `{type}` substituted) points at
`{base}/gacha/record`; the client opens it in its web view with `authkey`, `authkey_ver`,
`sign_type`, `lang` and the banner's gacha type appended. The page reads `authkey`, `gacha_type`
(`init_type` too, the name official gacha log links carry), `page` (default 1) and `lang`, and
ignores the rest.

```toml
[sdk]
gacha_history_days = 180   # how far back the page lists; 0 lists every record
pack_path = "/srv/open-shen/pack/7.2.0"   # optional; a pack directory or a .zip of one
```

```rust
/// `since_ms` for `ListGachaRecordsReq`: `now - days * 86_400_000`, or 0 (no bound) when days is 0.
pub(crate) fn history_since(now: UnixMillis, days: u32) -> u64;

/// The page's tabs in official order; a wish-2 or unknown type opens Character Event Wish.
pub(crate) const TABS: [GachaType; 4] = [ActivityAvatar, ActivityWeapon, Standard, Newbie];
pub(crate) fn tab_of(gacha_type: u32) -> GachaType;
/// The record types a tab lists: 301 and 400 for Character Event Wish, else the tab's own.
pub(crate) fn listed_types(tab: GachaType) -> Vec<u32>;
/// The official tab and wish type names; "" for a type no 3.4 banner used.
pub(crate) fn wish_type_name(gacha_type: GachaType) -> &'static str;

// gacha_items.rs
pub(crate) enum ItemKind { Character, Weapon }
/// What a page shows for one item; `name`, `rarity` and `kind` are `None` without a pack.
pub(crate) struct ItemLabel<'p> { pub id: ItemId, pub name: Option<&'p str>,
    pub rarity: Option<u8>, pub kind: Option<ItemKind> }
pub(crate) fn item_label(pack: Option<&ResourcePack>, id: ItemId, lang: Lang) -> ItemLabel<'_>;
/// The client's `lang` query (`en`, `en-us`, `zh-cn`, `ja-jp`, ...) as a text map language,
/// else `En`.
pub(crate) fn page_lang(lang: &str) -> Lang;
/// `<td class="rank-5">Venti (5-Star)</td>`, the name or the id, escaped.
pub(crate) fn name_cell(label: &ItemLabel) -> String;
```

Names and rarity (human ruling): when `pack_path` is set, `start` loads
`ResourcePack::load(&ResourcesConfig { path: pack_path }, &[Area::Names, Area::Avatar,
Area::Weapon, Area::Item, Area::Gacha, Area::Shop])` once on `spawn_blocking`, shared as an
`Arc<ResourcePack>` by both wish pages and the price tiers; a pack that does not load fails
`start` like any other config error (agent). `Area::Avatar` reads the pack's path-hash index
(`Index/PathHash.json`, 017: Avatar and Monster read it from M1, human), so sdk loads that index
too and a pack without it fails `start`. `item_label` reads the item's tables in turn: an avatar
id is a Character named under `NameKind::Avatar`, five-star for `QUALITY_ORANGE` and
`QUALITY_ORANGE_SP`, four-star for `QUALITY_PURPLE`; a weapon is a Weapon with its
`rank_level`; a material is named under `NameKind::Item` with its `rank_level`, and is a
Character when it is a `MATERIAL_AVATAR` card (063 records an avatar pull as the id the client was
sent, which official sends as the avatar's card). Each name is in `page_lang(lang)`, then `En`
when that language has none. Unset, or an id the pack does not know, the page shows the item id
and no rarity.

1. `Accounts::verify_authkey(authkey, now)` (023) gives `AuthkeyOwner { uid, region, .. }`. A
   missing, expired or unknown authkey renders the page with "Your session expired, reopen the
   history from the wish menu." and asks dbgate nothing.
2. `R.dbgate.gacha.list` through `Rpc::to(Scope::Region(owner.region))`:
   `ListGachaRecordsReq { uid, gacha_types: listed_types(tab_of(gacha_type)), page, size: 20,
   since_ms: history_since(now, gacha_history_days) }`. The default 180 days is the six months
   the official page shows.
3. The answer renders the compiled-in `static/gacha_record.html` (replaceable in `static_dir`
   like a stub body): the tabs (each a link to its first page, the open one marked), then one row
   per record, newest first, with the official page's columns: item type (Character or Weapon),
   item name (`name_cell`: the name coloured by rarity with "(4-Star)" or "(5-Star)", or the id),
   wish type (`wish_type_name` of the record's own type, so a wish-2 pull reads "Character Event
   Wish-2") and the time in UTC; then previous and next links (next only while `more`). Links
   carry the authkey, the tab and the client's `lang` when it is a plain language code.

A broker failure (`NoResponders`, `Timeout`) renders "The history is unavailable, try again
later." with HTTP 503 and logs `warn!` with the region. The page never shows a uid other than the
authkey's. Labels are English; only item names follow `lang` (agent: the official page's other
languages are web texts no pack holds).

### Wish details (`gacha_details.rs`)

The banner's `gacha_prob_url` (063's overlay `probUrl`) points at `{base}/gacha/details`; the
client appends the same query as for the history page. The page renders the compiled-in
`static/gacha_details.html` (replaceable in `static_dir`, placeholders `{{message}}`,
`{{rates}}` and `{{items}}`) from the banner's `Server/GachaBanner` row and the `Server/GachaPool`
and `Server/GachaProbRule` rows it names, all from the pack at `pack_path`:

- rates, one row per rarity of the prob rule in its order: the rarity, its base probability
  (`base` in ten-thousandths as a percentage with three decimals, `75` as `0.750%`), the banner's
  promotional items of that rarity by name and their share (`prob`, `5000` as `50.000%`);
- items, one table per rarity (five, four, three stars, by the pool row's item type), each pool
  item in pool order with its item type and `name_cell`.

`banner` is read up to its first non-digit, in case the client appends its query with another
`?`. It needs no authkey and asks the broker nothing; a missing authkey is ignored. Without a pack
it renders "Wish details are unavailable on this server." with HTTP 200; a banner id the pack
does not hold, or one whose prob rule is missing, renders "This wish is not available." with HTTP
404 (agent).

### Static stubs (`stubs.rs`)

```rust
pub(crate) struct Stub {
    pub name: &'static str,               // the file name, static/<name>.json
    pub body: &'static str,               // include_str!("../../static/<name>.json")
    pub methods: MethodFilter,
    pub paths: &'static [&'static str],
    pub prefixed: bool,
}

pub(crate) const STUBS: &[Stub];
```

Bodies are plain JSON files authored for Open Shen from the field names the references use, each
the whole response body (envelope included, so the abtest and log sink shapes need no special
case), served with `content-type: application/json`. Three stubs take values by string replacement of a
placeholder in their file: `loadConfig` (`"disable_regist": {{disable_regist}}` from
`sdk.registration`, filled once at start), ma-passport getConfig (`"country_code":
"{{country_code}}"`, filled per request from the country chain above) (agent), and listPriceTier
(`"tiers": {{price_tiers}}`, filled once at start, below).

Override directory:

```toml
[sdk]
static_dir = "/etc/open-shen/sdk-static"   # optional; unset serves the compiled-in bodies only
```

```rust
/// Every stub body after the override pass, keyed by the stub's file name.
pub(crate) struct StubSet { bodies: HashMap<&'static str, Arc<str>> }

impl StubSet {
    /// A file `<static_dir>/<name>.json` replaces the compiled-in body of that name.
    pub fn load(static_dir: Option<&Path>) -> Result<Self, StubError>;
}
```

- The file names are the compiled-in ones (`static/<name>.json`), so an operator copies one from
  the repository and edits it; `register.html` (023) is overridable the same way.
- At `start`, each override must still be valid JSON after its placeholders are filled with check
  values (`US`, the registration switch, `[""]` for the tier list), and must keep every placeholder the compiled-in body has; otherwise `load_config` fails
  naming the file. A file matching no stub logs `warn!` and is ignored.
- Overrides are read once at start; sdk holds no state, so changing one is a file edit and an sdk
  restart.

Contents in one line each:

- ma-passport getConfig: `ip` block with `country_code "{{country_code}}"`, empty white lists,
  `guardian_age_limit 0`, `disable_mmt false`, `show_birthday "false"`.
- getSwitchStatus: `switch_status_map` with every entry `{ "enabled": false, "disabled_versions":
  [] }` except `pwd_login_tab`, which is on so the password tab shows (agent).
- loadConfig: `id`, `game_key "hk4e_global"`, `client "PC"`, `identity "I_IDENTITY"`,
  `guest false`, the placeholder, `scene "S_ACCOUNT"`, `name "Open Shen"`, every third-party and
  firebase flag off, empty `thirdparty` list.
- granter getConfig: `protocol false`, `qr_enabled false`, `log_level "INFO"`,
  `announce_url ""`, `push_alias_type 0`, `disable_ysdk_guard true`,
  `enable_announce_pic_popup false`, `app_name "Open Shen"`, `qr_enabled_apps` with `bbs` and
  `cloud` false, `qr_app_icons` with empty strings, `qr_cloud_display_name ""`,
  `enable_user_center false`, empty `functional_switch_configs`; no field is null.
- compareProtocolVersion: `{ "modified": false, "protocol": null }`.
- beforeVerify: `is_heartbeat_required`, `is_realname_required`, `is_guardian_required` all false.
- combo box `sdk/combo`: `vals` with every PC key Starlight and hk4e-api send, each a string
  (`"true"`, `"false"`, a number, or JSON text), telemetry, h5 log and kibana off.
- `sw/precache`: `data { data: { enable: "false", url: "" } }`, both references' shape.
- guard `ping`: `{ stop: false, msg: "", interval: 80 }`; `ping2`: `{ interval: 300,
  banned: false, msg: null }`.
- red dot: `[]`. postman: `{}`. agreements: `{ marketing_agreements: [] }`. operateAgreement:
  `{}`. abtest: top level `{ retcode: 0, success: true, message: "", data: [] }` (no envelope).
- getExtList: `{ code: 200, msg: "ok", ext_list: [], pkg_list: [], pkg_str: "" }`.
- risky check: `{ id: "none", action: "ACTION_NONE", geetest: null }`.
- announcement alerts: `getAlertAnn` `{ alert: false, alert_id: 0, remind: false,
  extra_remind: false }`; `getAlertPic` `{ total: 0, list: [] }`.
- listPriceTier: `{ suggest_currency: "USD", tiers: [...], price_tier_version: "0" }`, the tiers
  below; the request's `currency` is ignored.
- log sinks and perf verify: `{ "code": 0 }` (no envelope).

### Price tiers (`price_tier.rs`)

The 7.2 client's native sdk posts `{"currency": ...}` to listPriceTier, reads `data.tiers`, keeps
`t_price[0]` of each tier (a tier whose `t_price` is not a non-empty array is dropped), matches
each recharge product's `price_tier` to a `tier_id`, and drops a product with no match; it shows
`symbol` plus `price` / 100 to two places. It asks only once the game's `PlayerRechargeDataNotify`
has named the products (064). V2 is answered the same; the native sdk never calls it.

```rust
/// `Tier_N` and 064's battle pass discount `Tier_bp_N` in US cents: `N * 100 - 1` for 1 to 50,
/// 9999 for 60, `None` for any other id (`Tier_05` and `Tier_+5` included, so they never shadow
/// `Tier_5`).
pub(crate) fn tier_cents(tier_id: &str) -> Option<u32>;
/// One entry per distinct id, cheapest first, then by id; an id `tier_cents` cannot price is
/// skipped with `warn!`.
pub(crate) fn tier_list<'a>(tier_ids: impl IntoIterator<Item = &'a str>) -> serde_json::Value;
/// Blocking: `Area::Shop` of the pack, the `priceTier` of every mcoin and card product (064).
pub(crate) fn load_tiers(pack_path: PathBuf) -> Result<serde_json::Value, LoadError>;
```

Each entry: `{ "tier_id": "Tier_5", "t_price": [{ "price": "499", "currency": "USD", "symbol":
"$", "country": "US" }] }`, the price a string of cents. When `pack_path` is set, `start` runs
`load_tiers` on `spawn_blocking` and fills `{{price_tiers}}` with the list; a pack that does not
load fails `start`, like the wish pages' load (agent). Unset, the list is `[]` and the mall lists
no recharge product; the all-in-one sets it from `[resources] path` when the file gives none
(022). An override of the `price_tier` stub is checked with `[""]` filled in, so one that
quotes `{{price_tiers}}` fails `start` as not JSON, with or without a pack. The wish pages' load, once built, adds its areas to this one.

### Free top-up pay chain (`luckycat.rs`)

The 7.2 client calls the sdk to pay only after the game answered its `RechargeReq` with success,
which happens only with 064's `[game.shop] free_recharge` on (off, the game answers 661 and the
client never gets here), so the sdk needs no copy of that switch. Its PC pay manager defaults to
the direct card flow (dialog type 3): it posts `{P}/mdk/luckycat/luckycat/createOrder` with no
`listPayPlat` first, and a 404 shows the network error and "Payment failed".

- `createOrder` answers `{ "retcode": 0, "message": "OK", "data": { "order_no": "freetopup<unix
  ms>", "session_token": "<the same>", "cluster": "default" } }`. The client refuses an empty
  `session_token` and falls back to `default` for a missing `cluster`.
- The client then opens its payment page in its web view; the patched client sends every web
  view url to us, keeping the path. The live 7.2 client asks for
  `GET /default/payment/global-platform/checkout/index.html` (`CHECKOUT_PATH`, routed to
  `pay_page`). The router's fallback still answers any other `GET` whose path or query holds
  `freetopup` with the same page, `static/free_pay.html`, which sets a
  hidden iframe to `uniwebview://pay_ready` and then `uniwebview://pay_success`, the way the
  client's own injected script reports `close_by_joypad`. Without `pay_ready` the client gives
  up after 32 s; `pay_success` closes the window and reports success to the game. Nothing else is
  requested after that: the success callback makes no sdk call (no `checkOrder` poll on this flow).
- Any other unknown path still gets `unknown`'s logged 404.

```rust
fn order_no(now: UnixMillis) -> String;
fn create_order_body(order_no: &str) -> Value;
fn is_pay_page(method: &Method, uri: &Uri) -> bool;
pub(crate) async fn create_order() -> Json<Value>;
pub(crate) async fn pay_page() -> Response;
pub(crate) async fn pay_page_or_unknown(method: Method, uri: Uri) -> Response;
```

Unit tests: the order number, the golden `createOrder` body, the pay page test both ways, the
page sending ready before success; `tests/http.rs` runs the chain through the router. Whether the
page's messages reach the client and the purchase page closes is an in-game check.

### Announcements (`announce.rs`)

The board comes from config, with long content and images in files next to the stub overrides:

```toml
[sdk.announcements]
timezone = 0                         # hours east of UTC; the board's `timezone` and time strings

[[sdk.announcements.entry]]
id = 1
kind = "system"                      # system (type 2, "System") | activity (type 1, "Activity")
title = "Welcome"
subtitle = "Welcome"
banner = "welcome.jpg"               # a file in <static_dir>/announcement/, or an absolute URL
content_file = "welcome.html"        # a file there; or content = "<p>..</p>" inline
tag_label = ""                       # optional
start = 1763300000                   # unix seconds, as dispatch's windows
end = 1795000000
lang = ""                            # "" for every language, else the client's `lang`
```

```rust
pub struct AnnouncementEntry {
    pub id: u32, pub kind: AnnKind, pub title: String, pub subtitle: String,
    pub banner: String, pub content: String, pub tag_label: String,
    pub start: i64, pub end: i64, pub lang: String,
}

pub struct Announcements { entries: Vec<AnnouncementEntry>, timezone_hours: i8 }

impl Announcements {
    /// Reads `content_file`s; fails on a missing file, a duplicate id or `start >= end`.
    pub fn load(config: &AnnouncementsConfig, static_dir: Option<&Path>) -> Result<Self, AnnError>;
    /// Entries live at `now` matching `lang`, grouped by kind.
    pub fn board(&self, now_s: i64, lang: &str, base: &str) -> serde_json::Value;
    pub fn content(&self, now_s: i64, lang: &str, base: &str) -> serde_json::Value;
}

/// "YYYY-MM-DD HH:MM:SS" at a fixed hour offset; pure, golden-tested.
pub(crate) fn board_time(unix_s: i64, offset_hours: i8) -> String;
```

- `getAnnList` data: `list` (one group per kind with entries: `{ list, type_id, type_label }`),
  `total`, `type_list` (`{ id, name, mi18n_name }` for both kinds), `alert false`, `alert_id 0`,
  `timezone`, `t` (unix ms as text), and empty `pic_list`, `pic_total 0`, `pic_type_list`,
  `pic_alert false`, `pic_alert_id 0`, `static_sign ""`, `banner ""`. Each entry carries the
  fields hk4e-api's `AnnouncementFullObject` lists: `ann_id`, `title`, `subtitle`, `banner`,
  `content ""`, `type_label`, `tag_label`, `tag_icon ""`, `login_alert 0`, `lang`,
  `start_time`, `end_time`, `type`, `remind 0`, `alert 0`, `tag_start_time`, `tag_end_time`,
  `remind_ver 1`, `has_content true`, `extra_remind 0`, `tag_icon_hover ""`.
- `getAnnContent` data: `list` of `{ ann_id, title, subtitle, banner, content, lang }`, `total`,
  empty `pic_list`, `pic_total 0`.
- A banner that is a file name becomes `{base}/announcement/assets/<name>`, `{base}` resolved as
  dispatch does (`X-Forwarded-Proto` and `-Host` when trusted, else `http://` plus `Host`).
- The asset route serves files from `<static_dir>/announcement/` only: one path segment or more,
  each `[A-Za-z0-9_.-]+` and never `..`; content type by extension (`png`, `jpg`, `jpeg`,
  `webp`, `gif`, `html`, `css`), anything else 404.
- No entries configured gives the empty board, which is what the client shows today on a fresh
  install. Content HTML is the operator's and is served as written.
- The 7.2 client opens the board as a web page, `GET /hk4e/announcement/index.html` on the sdk
  host (`PAGE_PATH`, the official `sdk.hoyoverse.com` path; the patched client keeps the path),
  even with `announce_url ""`; a 404 shows "Failed to load Notices". The query is not known: the
  request log drops query strings, and the official one carries `lang`, `game_biz`, `region` and
  the like. `page` answers our own `static/announcement.html` (no official asset), which calls
  `/common/hk4e_global/announcement/api/getAnnList` and `getAnnContent` with the page's own query
  (`location.search`), shows one tab per `type_list` kind with the live entries, and the first
  entry's (or a clicked one's) title, banner and content. Title, subtitle and tab names go in as
  text, the banner only as an `http(s)` image, the content as the operator's HTML. With no
  entries a tab says "No notices."; a failed or refused fetch says the notices are unavailable.
  The page draws no close button: how the official page closes the board is not recovered.

### Gate address (`gate.rs`)

The 7.2 client asks `getGateAddress` (with a `region` query) while it looks for the sdk security
tunnel, and after a failure may dial official tunnel addresses. Human, 11-24-2026: "Answer from
our SDK. Provide it with the gate server's address and port. The connection will fail, but
that's fine." The optional `[sdk] gate_address` (`ip:port`, `[v6]:port` or `name:port`, checked
at load) is listed whatever the region:

```json
{ "retcode": 0, "message": "OK", "data": { "address_list": [{ "ip": "127.0.0.1", "port": 22102 }] } }
```

The envelope and `address_list` are hk4e-api's; the `ip` and `port` entry is the shape another
reference dispatch answers the 7.2 client with (the client copy was not recovered statically: its
sdk plugins carry no `getGateAddress` string). Unset, the path answers 404. Agent picks: a config
key rather than reading `[gate]` (a lone sdk has no gate section; gates of several regions would
need dispatch's table), retcode 0 (hk4e-api sends its fail code beside `"OK"`), the region
ignored. Every shipped compose file sets it: the dev and all-in-one stacks to
`${PUBLIC_IP:-127.0.0.1}:22102`, the deployment's global sdk to the required `GATE_ADDRESS`
(one region's gate, since one sdk serves every region).

### Failure handling

- A handler never panics on client input; every parse failure is a retcode.
- `AccountError::Store` and `Hash` log at `error!` with the request path and answer the system
  error retcode; the client shows a generic failure and may retry.
- Every handler that touches the store has a 10 s overall timeout (`tokio::time::timeout`);
  expiry answers the system error retcode (agent).

## Persistence

None beyond `023_SDK_ACCOUNTS`.

## Events and intents

None.

## Packets

None. These are HTTP JSON endpoints, not game protocol.

## Data

None.

## Tests

Pure functions are unit tests in their files; the handler tests call `router(state)` with
`tower::ServiceExt::oneshot`, in-memory SQLite and the test RSA key from 023, in
`tests/http.rs`, and the login sequence runs end to end over TCP on the all-in-one's merged
listener (`src/open-shen/src/all_in_one/edge.rs`,
`the_client_login_sequence_runs_over_http_on_the_merged_listener`). Names as built:

- `envelope.rs`: `ok_envelope_serialises_retcode_message_and_data`,
  `fail_envelope_serialises_data_as_null`, `account_errors_map_to_each_groups_codes`,
  `a_ban_answer_carries_the_end_and_the_reason`, `a_throttled_answer_names_the_minutes_left`.
- `headers.rs`: `a_device_id_is_1_to_128_url_safe_bytes`, `the_device_id_is_read_from_its_header`.
- `mod.rs`: `prefixed_yields_the_global_and_bare_forms`,
  `the_country_falls_back_to_the_account_then_the_config`,
  `mask_keeps_the_first_and_last_character`.
- `stubs.rs`: `every_stub_body_is_valid_json_after_placeholder_replacement`,
  `no_two_stubs_share_a_name`, `load_config_reflects_the_registration_switch`,
  `an_override_file_replaces_its_stub`, `an_override_that_is_not_json_fails_to_load`,
  `an_override_missing_a_placeholder_fails_to_load`,
  `an_override_quoting_the_price_tiers_fails_to_load`,
  `an_override_file_matching_no_stub_is_ignored`, `a_missing_static_dir_fails_to_load`.
- `geoip.rs`: `local_and_private_addresses_are_local`, `read_reply_takes_the_country_code`,
  `a_failed_status_reads_as_none`, and against a local ip-api stand-in
  `a_zero_x_rl_pauses_lookups_for_x_ttl_seconds`, `a_cached_answer_makes_no_second_call`,
  `a_failed_answer_is_cached_too`, `local_addresses_and_a_disabled_lookup_make_no_call`,
  `an_unreachable_endpoint_reads_as_none`.
- `announce.rs`: `board_time_formats_at_the_configured_offset` (golden strings),
  `the_board_lists_only_entries_live_now_grouped_by_kind`,
  `entries_with_another_lang_are_left_out`, `a_banner_file_name_becomes_an_asset_url`,
  `the_content_body_carries_the_content_file`, `a_duplicate_id_fails_to_load`,
  `a_content_file_without_a_static_dir_fails_to_load`,
  `the_asset_route_refuses_dot_dot_and_unknown_extensions`.
- `price_tier.rs`: `tier_cents_follows_the_usd_ladder`, `a_tier_entry_carries_its_price_in_cents`,
  `tiers_are_distinct_cheapest_first_and_unpriced_ones_are_skipped`, and
  `every_product_tier_of_the_test_pack_has_a_price` (skipped without `OPEN_SHEN_TEST_PACK`).
- `stubs.rs`, added: `the_price_tier_body_carries_the_tiers_it_is_given`.
- `device.rs`: `get_fp_echoes_a_sent_fingerprint`, `get_fp_makes_13_hex_when_none_is_sent`.
- `patch.rs`: `patch_config_carries_both_keys_and_use_sdk_rsa`,
  `rsa_key_xml_matches_the_golden_string`, `check_sign_key_is_the_spki_pem_of_the_server_key`,
  `check_sign_key_matches_the_committed_server_key` (golden PEM of `resources/keys/server.der`,
  so replacing the committed key, which 077's build embeds, fails a test),
  `patch_config_omits_the_password_key_when_none_is_loaded`.
- `tests/http.rs`, routing and stubs: `an_unknown_path_answers_404_with_an_empty_body`,
  `a_known_path_with_an_unregistered_method_answers_404`,
  `every_stub_answers_json_under_each_prefix`,
  `granter_get_config_answers_booleans_where_the_client_parses_them`,
  `get_config_fills_the_country_code_per_request`,
  `a_login_body_over_1_mib_is_rejected_before_the_handler`,
  `a_body_that_is_not_json_answers_the_groups_parameter_error`,
  `the_patch_config_route_answers_404_without_a_server_key`,
  `server_time_and_mi18n_versions_answer`, `an_empty_board_answers_without_entries`,
  `the_board_page_is_html_that_calls_the_board_apis`.
- `tests/http.rs`, ma-passport: `passport_login_with_encrypted_credentials_returns_a_session_token`,
  `passport_login_with_a_wrong_password_answers_3208`,
  `passport_login_with_undecryptable_fields_answers_minus_10`,
  `passport_login_for_a_deleted_account_answers_3203`,
  `passport_login_without_a_device_header_answers_parameter_error`,
  `verify_stoken_answers_both_token_and_tokens`,
  `verify_stoken_with_an_unknown_token_answers_relogin_required`,
  `verify_stoken_with_an_expired_token_answers_relogin_required`,
  `verify_stoken_with_a_mid_that_is_not_an_account_id_resolves_by_the_token`.
- `tests/http.rs`, shield: `shield_login_sends_both_id_and_uid`,
  `shield_login_without_a_device_header_answers_network_at_risk`,
  `shield_verify_accepts_a_live_session_token`, `a_throttled_login_answers_with_the_retry_message`,
  `shield_login_for_a_banned_account_answers_minus_201`, `a_login_stores_the_resolved_country`.
- `tests/http.rs`, granter: `granter_login_returns_a_combo_token_for_a_matching_session`,
  `granter_login_with_a_session_of_another_account_answers_3201`,
  `granter_login_with_data_that_is_not_json_answers_parameter_error`,
  `granter_login_for_a_guest_answers_fail`,
  `granter_login_for_a_banned_account_answers_minus_201_with_the_reason`.
- `gacha.rs`, built: `history_since_subtracts_the_configured_days`,
  `history_since_is_zero_for_zero_days`, `the_compiled_in_page_has_every_placeholder`,
  `an_invalid_authkey_renders_the_expired_page_without_a_dbgate_request`,
  `the_page_asks_the_authkey_regions_dbgate_with_the_uid_and_since` (fake dbgate on the
  in-process broker), `a_missing_dbgate_answers_503`. Built later, in `gacha_items.rs`, `gacha.rs`
  and `gacha_details.rs`:
  `item_label_without_a_pack_is_the_id_only`, `item_label_names_an_avatar_and_its_rarity`,
  `item_label_names_a_weapon_by_its_rank_level`,
  `item_label_names_an_avatar_card_as_a_character`, `item_label_falls_back_to_english_names`,
  `an_unknown_item_id_keeps_the_id`, `page_lang_maps_the_client_codes_and_defaults_to_english`,
  `the_name_cell_escapes_the_name_and_shows_the_stars`,
  `a_wish_2_or_unknown_type_opens_the_character_event_tab`,
  `the_character_event_tab_lists_both_character_event_types`,
  `rows_name_the_item_its_type_and_the_records_own_wish_type`,
  `the_page_renders_tabs_with_the_open_one_marked`,
  `the_details_page_lists_up_items_and_the_pool_by_rarity`,
  `the_details_page_without_a_pack_says_unavailable`,
  `an_unknown_banner_renders_not_available`, `a_banner_query_with_a_second_question_mark_reads_its_digits`,
  `percent_shows_ten_thousandths_with_three_decimals`; built before them:
  `a_wish_2_history_asks_for_the_character_event_records` (now both types).

In-game checks live in `docs/CATALOGUE.md` (14.4, the PLT SDK features) under the feature each
proves:

- `mod.rs`: PLT-40 (the endpoint sweep and plain `http://`), PLT-41 (the guard pings and a
  `shield_load_config.json` override).
- `passport.rs`, `shield.rs`: PLT-20 (a password login), PLT-23 (the cached token), PLT-28 (a
  banned account passes the account login; the ban prompt is the gate's, PLT-255).
- `geoip.rs`: PLT-38.
- `announce.rs`: PLT-43.
- `patch.rs`: PLT-42.
- `gacha.rs`, `gacha_details.rs`: FEA-27 and FEA-29 (the history), PLT-47 (the details).

## References

- hk4e-api (`src/main/java/org/httpsrv/controllers/`): `mdk/Shield.java` (login, verify,
  loadConfig), `combo/GranterLogin.java` (v2 login, beforeVerify), `combo/Granter.java`
  (getConfig, compareProtocolVersion), `combo/Box.java` (sdk/combo, sw/precache),
  `combo/Guard.java` (ping, ping2), `combo/RedDot.java`, `combo/Postman.java`,
  `mdk/Agreement.java`, `mdk/ShopWindow.java`, `DeviceFingerprint.java`,
  `account/Risky.java`, `account/Passport.java`, `common/Announcement.java`, `Log.java`,
  `Miscellaneous.java` (abtest, `_ts`), `Webstatic.java`.
- Starlight (`Source/Starlight.SDK/`): `Http/Endpoints/ShieldEndpoints.cs`,
  `ComboGranterEndpoints.cs`, `PassportEndpoints.cs`, `ComboBoxEndpoints.cs`,
  `AbTestEndpoints.cs`, `DeviceFingerprintEndpoints.cs`, `WebstaticEndpoints.cs`;
  `Http/ApiResponse.cs`; `Common/Retcode.cs`; `Http/Models/ShieldLoginResponse.cs`,
  `ComboGranterLoginResponse.cs`, `MaPassportModels.cs`; `SdkConfig.cs` (every config switch the
  stubs fix).
- AstaPS (`src/main/java/emu/grasscutter/`): `server/http/dispatch/AuthenticationHandler.java`
  (the 7.2 login routes), `auth/MaPassportAuthenticator.java` and `auth/MaPassportError.java`
  (ma-passport shapes and codes), `server/http/handlers/GenericHandler.java` (stubbed config
  routes), `server/http/handlers/LogHandler.java`, `server/http/handlers/AnnouncementsHandler.java`,
  `server/http/objects/ComboTokenReqJson.java`, `ComboTokenResJson.java`, `LoginResultJson.java`.
- Grasscutter: `src/main/java/emu/grasscutter/server/http/dispatch/AuthenticationHandler.java`.
- Starlight (`Source/Starlight.SDK/`): `Services/IpApiGeoIpLookup.cs` (ip-api request, local
  address short circuit, per-address cache, `X-Rl` and `X-Ttl` pause, fallback),
  `SdkConfig.cs` (`IpApiGeoIpConfig`, `DefaultCountryCode`),
  `Http/Endpoints/ShieldEndpoints.cs` and `ComboGranterEndpoints.cs` (lookup, then the account's
  stored country, then the default; the stored value refreshed on login).
- hk4e-api: `src/main/java/org/httpsrv/conf/var/AnnouncementVar.java` (board and content entry
  fields), `controllers/common/Announcement.java` (board envelope fields).
- AstaPS: `src/main/resources/defaults/data/GameAnnouncementList.json` and
  `GameAnnouncement.json` (board grouped by type, HTML content, banner files served by the
  server).
- Starlight (kitkat-multiverse), 7.x evidence: `Source/Starlight.SDK/Http/Endpoints/
  StarlightPatchEndpoints.cs` (patch config fields and key forms),
  `Source/Starlight.SDK/Http/Endpoints/PassportEndpoints.cs` (`HandleVerifySToken`,
  `BuildLoginData`: single `token`, account from `stoken`).

## Tasks

- [x] `envelope.rs` and `headers.rs` with their tests.
- [x] `mod.rs`: `router`, `prefixed`, logging middleware, fallback; tests first.
- [x] `static/*.json` and `stubs.rs` with `StubSet::load`; JSON validity and override tests
  first.
- [x] `passport.rs`, `shield.rs`: handler tests with `todo!()` handlers, watch them fail,
  implement against `Accounts`.
- [x] `geoip.rs`: `is_local` and `read_reply` tests, then the stub-server tests, then `GeoIp`.
- [x] `announce.rs`: `board_time` golden tests and board tests first, then the routes.
- [x] `granter.rs`, `device.rs`, `patch.rs` and `_ts`, tests first.
- [x] `gacha.rs` and `static/gacha_record.html`: `history_since` and page tests first (after 063,
  the build task's ruling; `R.dbgate.gacha.list` is already on main).
- [x] Wire the history page: `[sdk] gacha_history_days` in 023's `SdkConfig`, the broker handed to
  the router, `HistoryPage::router` merged beside `http::router` in `lib.rs`'s `start` (agent:
  `SdkState` stays broker-free) and the `static_dir` override of `gacha_record.html`.
- [x] `WeaponRow.rank_level` in 017 under its rule, tests first. Built:
  `crates/open-shen-resources/src/excel/weapon.rs`, pinned in `tests/load.rs`.
- [x] `item_label`, `page_lang` and the `pack_path` load in `start`, tests first (after
  `WeaponRow.rank_level` and 017's `NameIndex::name`); then `static/gacha_details.html` and the
  details route. Built: `src/http/gacha_items.rs`, `src/http/gacha_details.rs`, `src/lib.rs`,
  with `MaterialRow.rank_level` and the history page's tabs and columns.
- [x] `lib.rs`: `start` building `HttpService` (router plus the sweep task from 023) and `run`.
- [x] `price_tier.rs`, `[sdk] pack_path` and the `{{price_tiers}}` placeholder, tests first.
- [ ] Record the in-game checks in `docs/CATALOGUE.md`; run the endpoint sweep first and
  update the table above from its result. The checks are recorded (CATALOGUE 14.4); the
  sweep is PLT-40's first in-game check and waits on a client run.
- [x] Full gate from `rust.md`.
- [x] In-game fixes (11-23-2026): `luckycat.rs` (`createOrder` and the free pay page fallback) and
  `getAlertAnn` under `/common/hk4eugc_global/`, tests first.
- [x] The free pay page's checkout path routed explicitly, the fallback kept; test
  `the_checkout_path_is_the_pay_page_without_an_order_marker`.
- [x] `gate.rs`: `[sdk] gate_address` and `getGateAddress`, tests first.
- [x] `headers.rs`: `DeviceId::for_login`, the absent-header warning on the four logins; the
  compose files set `[sdk] gate_address` (test `every_sdk_answers_get_gate_address_with_the_gate_it_publishes`).

## Open questions

1. How does the details page learn which `GachaBanner` row to show? Recommended: 063 adds a
   `{banner}` placeholder (the row id) to its URL substitution and seeds `probUrl` as
   `http://localhost:8080/gacha/details?banner={banner}`, so sdk reads the row from the pack and
   needs nothing else. Alternative: the URL carries `{schedule}` and sdk resolves the calendar
   entry's `ref_id` through multi's calendar (036), one broker request per page. Adopted (agent,
   no answer will come): the recommended `{banner}` placeholder, built in 063's substitution.

## Progress

- [11-17-2026] (19:35:45) Human answers applied: the wish pages show item names and rarity from the
  pack named by the new optional `[sdk] pack_path` (024#wish), and the wish details page is endpoint
  38. 063 now seeds `probUrl` with the details URL; open question 1 still decides how it names the
  banner.
- [11-17-2026] (21:33:46) From 025's fix round: the client address rule names bootstrap's
  `HttpConfig::client_ip`, where 023's helper moved.
- [11-17-2026] (22:07:10) Post-merge cleanup: the `pack_path` load names the path-hash index that
  `Area::Avatar` reads (017, human: Avatar and Monster read it from M1), so a pack without
  `Index/PathHash.json` fails sdk's `start`.
- [11-17-2026] (22:21:47) Post-merge cleanup: under 017's rule that each plan adds the rows it
  needs, `WeaponRow.rank_level` is this plan's to add (its own task); only `NameIndex::name` is
  still waited on from 017.
- [11-18-2026] (14:15:54) Built everything but the wish pages (`gacha.rs`, the two pages,
  `WeaponRow.rank_level`, `item_label`, `pack_path`), which wait for 063 (the build task's
  ruling) and 017's `NameIndex::name`; `R.dbgate.gacha.list` is already on main. The 7.2
  client stopped at the title screen on 404s from granter `getConfig` and
  `compareProtocolVersion`; both are stubs now, served on the standalone sdk and on the
  all-in-one's merged listener beside dispatch. Changes from the design, all recorded
  above: unknown paths log at `info!` every time (the build task's ruling), `ClientHeaders`
  became `DeviceId` alone, stubs are named files holding the whole body, the patch config
  answers 404 without a server key instead of failing start, the log sinks need no larger body
  limit, shield sends both `safe_moblie_required` and `safe_mobile_required`, and
  `AccountError::Banned` now carries the reason (023's type) so the ban answer can name it. The
  endpoint sweep and every in-game check are recorded in `src/open-shen-sdk/INDEX.md`, not run.
- [11-18-2026] (15:55:18) Review fixes: a known path called with a method it is not registered for
  now logs `unhandled` and answers 404 like an unknown path, GeoIP caches misses per address,
  ping2 sends `msg: null` as hk4e-api does, and new tests pin the committed server key's PEM, an
  expired stoken and the country a login stores. The Tests list now carries the names as built.
- [11-18-2026] (16:29:02) Second review fix: the wrong-method fallback is set again on the
  assembled routers, so on the merged listener a POST to `/query_region_list` logs `unhandled` and
  answers 404 like the sdk's own routes; the e2e and `run` tests cover it.
- [11-19-2026] (21:59:49) Server-side-only data this plan meets is recorded in 079 entry
  `079#gacha-banners-and-pools`.
- [11-20-2026] (23:18:58) Built `gacha.rs` (`history_since`, `HistoryPage` and its `GET /gacha/record` router)
  and `static/gacha_record.html`: the client's 1-based `page` goes to dbgate 0-based, and the item
  column shows ids until `item_label` lands. Not merged into `router` yet: `SdkState` holds no
  broker and `SdkConfig` no `gacha_history_days` (new task above). Open question 1 adopted
  (agent): 063 fills a `{banner}` placeholder.
- [11-21-2026] (00:21:57) Wired the history page: `gacha_history_days` (default 180) in
  `SdkConfig`, `HistoryPage` built in `start` with the broker and merged beside `http::router`,
  `gacha_record.html` in `static_dir` replacing the page; a 400 history query asks for 301, as 063
  now stores wish-2 records under the character event type.
- [11-21-2026] (09:15:00) Built the recharge price tiers: `[sdk] pack_path` (loading only
  `Area::Shop` so far; the wish pages add their areas), `price_tier.rs` and the `{{price_tiers}}`
  placeholder in `static/price_tier.json`. The shape is the 7.2 client's native sdk's: its
  request builder posts the currency, its parser reads `tiers`, `tier_id` and `t_price`, matches
  each product's `price_tier` and divides the price by 100; V2 is not referenced by it and is
  answered the same. The cents rule (`Tier_N` is N dollars less a cent up to 50, `Tier_60`
  $99.99) is the build task's. 038's compose files still mount no pack in sdk.
- [11-21-2026] (10:35:24) `t_price` is now a one-element array: the 7.2 client's native sdk keeps
  `t_price[0]` and drops a tier whose `t_price` is an object, which had left every recharge product
  unpriced. The client asks for the tiers only after 064's `PlayerRechargeDataNotify`.
- [11-22-2026] (11:05:53) Task boxes synced with main: `WeaponRow.rank_level` ticked
  (`crates/open-shen-resources/src/excel/weapon.rs`). Left open: `item_label`, `page_lang`, the
  `pack_path` load and `static/gacha_details.html` (not built, an M8 task with 063), and the
  endpoint sweep and in-game runs. Docs only.
- [11-22-2026] (22:44:30) Wish pages written (063's wish history task): `gacha_items.rs`
  (`item_label` over avatars, weapons and materials, an avatar card read as a Character, since
  063's records will carry cards; `page_lang`; `name_text` and `name_cell`), the history page's
  official tabs and columns in `gacha.rs` (Character Event Wish asks for 301 and 400, the
  official `init_type` query is read too), `gacha_details.rs` with `static/gacha_details.html`,
  and the pack loaded once in `start` for both pages and the price tiers (`load_tiers` became
  `pack_tiers`). 017 gains `MaterialRow.rank_level`. Agent picks: a details request for a banner
  the pack lacks answers 404, links keep `lang` only when it is a plain code, labels are English.
  Code written without a compile; the gate has not run, so the `item_label` task stays open.
- [11-22-2026] (23:06:16) The wish pages pass the gate's clippy and the sdk tests; the
  `item_label` task is ticked.
- [11-23-2026] (20:40:00) In-game fix agent: answered the free top-up pay chain (`luckycat.rs`,
  design above) and `getAlertAnn` under `/common/hk4eugc_global/`. Recovered from the 7.2 client:
  pay dialog type 3 by default, `createOrder`'s `session_token`/`order_no`/`cluster`, the page's
  `pay_ready`/`pay_success` messages and the 32 s timeout. Not recovered: the payment page's
  path, so the page is found by our order number. Price tiers re-read: the client converts each
  requested product through `tiers` into `countryCode`, `currencyCode`, `currencySymbol`, `price`,
  `priceTier`, `productIdentifier` and `showPrice` (`amount_display` when a tier carries it, else
  `symbol` plus `price` / 100 to two places), the shape we send; its lookup is a dictionary index,
  so a requested product whose tier is missing aborts the whole conversion rather than dropping
  one product. The client holds its own table of the nine tiers the pack uses with two numeric
  arrays beside it, not decoded, so the USD ladder stays an assumption.
- [11-23-2026] (21:30:00) Battle pass discount tiers (064, in-game T2-1): the 7.2 purchase page
  prices its cards only once all five battle pass products have a price, the two discount products
  (`Tier_bp_5`, `Tier_bp_15`) included, and 064 now lists them in `PlayerRechargeDataNotify`.
  `tier_cents` prices `Tier_bp_N` on the `Tier_N` ladder (agent pick: the USD price of the `bp`
  tiers is not recovered), and `tier_list` keeps two ids of one price (`Tier_5` and `Tier_bp_5`),
  ordered by price, then id; before, the second id of a price was dropped. Tests
  `a_battle_pass_discount_tier_follows_the_same_ladder` and
  `two_tiers_of_one_price_are_both_listed`.
- [11-23-2026] (22:28:00) The live 7.2 client opened the free pay page at
  `/default/payment/global-platform/checkout/index.html`; `luckycat::CHECKOUT_PATH` routes it to
  `pay_page`, the `freetopup` fallback stays for any other path. Test
  `the_checkout_path_is_the_pay_page_without_an_order_marker`.
- [11-24-2026] (19:59:15) `getGateAddress` on `fix/round3-answers`, human, 11-24-2026: "Answer
  from our SDK. Provide it with the gate server's address and port. The connection will fail,
  but that's fine." Built as "Gate address" says: `[sdk] gate_address` (`GateEndpoint`, checked
  at load) and `GET /dispatch/dispatch/getGateAddress`, 404 while unset. Tests seen failing on
  `todo!()` first. In-game check on `src/http/gate.rs`, not run.
- [11-25-2026] (18:55:19) L11-7 on `fix/sdk-announcement-page`: the 7.2 client asked for
  `GET /hk4e/announcement/index.html` and got 404 ("Failed to load Notices"). Added endpoint 36a,
  our own board page over `getAnnList` and `getAnnContent`; route test seen failing on `todo!()`
  first. In-game check added, not run. Not built: a close button (the official page's close
  signal is not recovered).
- [11-27-2026] (18:02:05) L22-2 on `fix/sdk-drain-stub-request-body`: on MAIN73 the shop's
  Recommended and Crystal Top-Up tabs popped "Failed to get product information" on both 7.2
  clients. Every `listPriceTier` answered 200, yet the client logged "Failed to receive data" 3 ms
  later, as on `beforeVerify` and `red_dot/list`; all are stubs that never read the request body,
  while the handlers that read it never failed. The stubs, `createOrder` and the `unknown` and pay
  page fallbacks now read the whole body (`Bytes`, under the 1 MiB limit) before answering. Test
  `body_ignoring_posts_answer_only_after_reading_the_whole_body` (a raw request whose body never
  comes is answered 400, not 200) seen failing first. The suspected reset was not captured; PLT-44's
  top-up check is unticked with a FAIL line, PLT-43's carries one too; rerun both.
- [11-28-2026] (09:05:00) Coverage sweep of the open items against main
  (`docs/plan-sweep-049-047-039-027-024-059`). No GAP, so no code changed.
  - STALE, the 14 `**In-game:**` items of the Tests list: copies of the checks `docs/CATALOGUE.md`
    holds under PLT-20, PLT-23, PLT-28, PLT-38, PLT-40 to PLT-43, PLT-47, FEA-27 and FEA-29, where
    their state lives (PLT-20's, PLT-43's board checks and FEA-27's are ticked there; none was
    run here). The list now names the catalogue features per handler. The banned account item
    said the client shows the ban reason at the account login; PLT-28 has it pass there, and the
    prompt is the gate's (PLT-255).
  - DONE in part, kept open: "Record the in-game checks" is done (CATALOGUE 14.4); the endpoint
    sweep is PLT-40's first in-game check and waits on a client run (not run here).
- [12-03-2026] (23:53:24) Split stack logins stalling after `appLoginByPassword` (HTTP 200, no
  combo login): reproduced natively with a proxy that drops underscore headers, which answers
  `-3001` for the password login and refuses the cached `verifySToken` too; the stack's own
  proxy config predated the shipped `Caddyfile`'s `expected_underscore_headers`. Through a proxy
  that passes the header, the shipped `open-shen.compose.toml` split stack and the all-in-one
  example config both log a fresh account in through sdk, dispatch and gate. Added the
  absent-header warning and `gate_address` in every compose file (it was in the example only).
- [12-06-2026] (13:10:00) A-44: `ma-passport/api/logout` (40) answers as hk4e-api does instead
  of 404 (PLT-316); the 7.2 password login never asks the risk check (23), so PLT-247's check is
  reworded.
- [12-12-2026] (15:40:00) Per-region `getGateAddress` on `feat/sdk-region-gate-address`. One sdk
  serves every region, so a fixed `gate_address` sent every region's client to one gate. Design:
  `[sdk] gate_addresses`, a table of region to `GateEndpoint` (`{ na = "203.0.113.7:22103" }`),
  read at load like `gate_address`. The handler reads the optional `region` query: a listed
  region gets its own gate, anything else (unlisted, absent, unreadable query) gets
  `gate_address`, and 404 when that is unset too. Keys are free strings matched trimmed and
  without case, since the value the 7.2 client sends has not been seen. Tests in `tests/http.rs`:
  a listed region (also in other case, padded), an unlisted one with and without the fallback.
  Infra's sdk takes `GATE_ADDRESSES` (default `{}`). New in-game check PLT-361: a client logging
  in against a `gate_addresses` entry, which also settles the `region` value.
