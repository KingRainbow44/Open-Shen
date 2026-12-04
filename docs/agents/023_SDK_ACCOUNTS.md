# Human - SDK Accounts

"Auto-create switch, admin create, and registration page. Auto-create & admin create are useful.
Registration for production deployments."

"Permissions on accounts + API tokens"

"This has some of the code, but Starlight's SDK is also a good reference."

"Account ban (sdk)"

"Account/player delete"

"Key files under `resources/`, no linking"

- Registration page captcha: "Captcha with Cloudflare Turnstile"

---

# Agent - SDK Accounts

## Scope

Builds the account half of `src/open-shen-sdk`:

- the account model on top of `014_DATA_STORAGE`'s rows;
- account bans (timed or permanent) and account soft delete with a grace period, reactivation and
  the purge;
- how accounts carry permission nodes with wildcards (the type and its rules live in
  `003_TYPES`);
- session and combo tokens: generation, hashing, expiry, sweeping;
- password handling: RSA-encrypted passwords from the client, the password policy, Argon2;
- the failed-login limiter, per account and per client address;
- the three ways an account is created: `sdk.auto_create`, admin create, the registration page;
- the minimal web registration page, guarded by Cloudflare Turnstile and a per-address limit;
- token verification and account and permission lookup served on the broker to gate, game and
  admin, the change notification, and the bulk permission replace;
- the authkey the game asks for on `GetAuthkeyReq`, verified by sdk's web pages (063);
- the global runtime settings table (first user: `025_DISPATCH`'s maintenance windows) and the
  admin audit table, both in sdk's database and served on the broker;
- the `country` column 024's GeoIP lookup refreshes on each login.

Human decisions this plan implements, in the ledger's words: config switch `sdk.auto_create`,
admin API and CLI create, a minimal web registration page served by sdk, passwords hashed with
Argon2; accounts carry a permission set stored by sdk, chat commands check the caller's
permissions per command; an account ban is timed or permanent, refused at sdk login, and kicks
online sessions; an account delete is a soft delete with a grace period and reactivation, then a
purge; the password key is read from `crypto.keys_dir` (default `resources/keys`). Human answer
023#ban-vs-login replaces "refused at sdk login": "Bans are shown when the user tries to connect
to the server, not when they are logging in." A banned account logs in and keeps its session and
combo tokens; the gate refuses its game server connection.

Left to other plans: the client-facing HTTP endpoints that call this module, their JSON shapes and
retcodes, the GeoIP lookup itself (`024_SDK_ENDPOINTS`); the admin side of create, permission
changes, maintenance and audit reads, their gRPC API and the `CreateAccountReq` and
`SetPermissionsReq` fields, and the guard that a caller grants only nodes it holds (`035_ADMIN`);
what dispatch does with a maintenance setting (`025_DISPATCH`); the permission names each
chat command needs (`034_GAME_COMMANDS`); the gate's use of `VerifyTokenRsp` (`027_GATE_ROUTING`);
uid allocation, region (uid) bans and player delete (`029_DBGATE`); config loading
(`022_SERVER_FACADE`).

## Depends on

- `014_DATA_STORAGE`: `Store`, `NewAccount`, `AccountRow`, `TokenRow`, `TokenKind`, `DataError`,
  `create_account`, `account_by_id`, `account_by_username`, `account_by_email`, `update_account`,
  `insert_token`, `token`, `delete_tokens`, `delete_expired_tokens`, `AuditFilter`, and 014's ban and delete
  additions: the `account` columns `banned_until` (NULL none, `BAN_PERMANENT` permanent),
  `ban_reason`, `deleted_at`, `purge_after` on `AccountRow`, and `set_account_ban`,
  `mark_account_deleted`, `reactivate_account`, `purge_due(now)`, every time a `UnixMillis`
  (the columns hold milliseconds). Those columns are in 014's `0001_initial`, so this plan's
  migration `0002_accounts.sql` (014's ledger) adds only `password_changed_at` and 024's
  `country` on `AccountRow`, and its `0007_sdk_settings_audit.sql` the `setting` and
  `admin_audit` tables; it also adds `TokenKind::Authkey` (Persistence below). `TokenKind::Registration`
  is unused here; recommend 014 drops it.
- `011_TRANSPORT_BROKER`: `Broker`, `Region`, `Rpc`, `Topic`, `Delivery::Queue`, `Request`,
  `FailStatus`, catalogue lines `G.sdk.token.verify`, `G.sdk.account.get`, `G.sdk.account.create`,
  `G.sdk.account.set_permissions`, `G.sdk.account.changed`, and the lines this plan adds for 011:
  `G.sdk.account.ban`, `G.sdk.account.unban`, `G.sdk.account.delete`, `G.sdk.account.reactivate`,
  `G.sdk.account.replace_permissions`, `G.sdk.authkey.issue`, `G.sdk.authkey.verify`,
  `G.sdk.setting.list`, `G.sdk.setting.put`, `G.sdk.setting.changed` (fan-out),
  `G.sdk.audit.append`, `G.sdk.audit.list`. sdk registers for listing only with the node of
  every region named in `sdk.regions` and is never addressed by instance (011); every rpc is a
  queue group.
- `028_NODE`: `Presence::start` (with an empty `commands` list) and `Presence::stop`; sdk runs
  one `Presence` per entry of `sdk.regions`, each against that region's node, with its
  `Scope::Global` identity.
- `010_INTERNAL_MESSAGES`: naming and evolution rules for `proto/sdk.proto`, and the checked-in
  lock file of message, field number and type that its test compares the file against.
- `022_SERVER_FACADE`: `ConfigDoc`, `load_config`, `run`, `start`, `HttpService`.
- `024_SDK_ENDPOINTS`: `SdkState` and the router this module's page is merged into.
- `003_TYPES`: `AccountId(u32)`, `Uid`, `UnixMillis`, `Retcode` consts `SUCC`, `FAIL`,
  `TOKEN_ERROR`, `ACCOUNT_NOT_EXIST`, `ACCOUNT_VEIRFY_ERROR` (the official spelling),
  `ACCOUNT_FREEZE`, `PermissionSet` with `parse`, `to_db_string`, `allows`, and `PermissionNode`,
  negated `-node` denials included.
- `004_CRYPTO`: `hash_password`, `verify_password` (Argon2id, PHC strings), `PasswordKey` with
  `load(&Path)` and `decrypt(&str) -> Result<String, CryptoError>`, `CryptoError`, the
  `keys_dir` layout. `022_SERVER_FACADE`: `CryptoConfig { keys_dir }`.
- Names assumed from plans not yet written:
  - `035_ADMIN`: `CreateAccountReq { username, email, password, permissions }` and
    `SetPermissionsReq { account_id, permissions }`; proposed here so sdk can be built first.
- Crates, checked on crates.io 2026-11-16: `sha2` 0.11.1, `base64` 0.23.1, `rand` 0.10.4,
  `axum` 0.8.9 (form extractor), `serde` 1.0.229, `serde_json` 1.0.154, `zeroize` 1.9.1 (a
  direct dependency: `argon2` 0.6.0 enables its own only behind a non-default feature),
  `reqwest` 0.13.5 (default features, which are rustls on 0.13, plus `form` and `json`; the
  Turnstile call here and 024's GeoIP share one `reqwest::Client`).

## Design

### Module layout

```
src/open-shen-sdk/
  Cargo.toml
  build.rs                  none: sdk.proto lives in open-shen-transport (010)
  static/register.html      the registration page, one file; Turnstile's widget is its only script
  src/lib.rs                SdkConfig, SdkError, load_config, start, run
  src/main.rs               three lines (022)
  src/config.rs             SdkConfig and its enums
  src/accounts/mod.rs       Accounts, AccountError, Created
  src/accounts/name.rs      Username, Email, NameError
  src/accounts/password.rs  PasswordPolicy, ClientPassword, PasswordError
  src/accounts/token.rs     TokenSecret, TokenHash, TokenTtl, IssuedToken
  src/accounts/limiter.rs   LoginLimiter, LimitKey
  src/accounts/standing.rs  Standing, bans, delete and reactivate
  src/accounts/authkey.rs   Authkey, issue and verify
  src/accounts/sweep.rs     expired token sweep, account purge, audit retention, limiter pruning
  src/settings.rs           Settings, SettingKey
  src/audit.rs              Audit, AuditEntry
  src/broker.rs             serving G.sdk.*, AccountChangedNotify, SettingChangedNotify
  src/http/mod.rs           health, the GET /healthz router
  src/http/register.rs      GET and POST /account/register, 5 per address an hour
crates/open-shen-bootstrap/src/client_ip.rs   HttpConfig, ProxyRange, client_ip (shared with 025)
crates/open-shen-bootstrap/src/limiter.rs     AddressLimiter, per_host (shared with 025)
  src/http/turnstile.rs     Turnstile, TurnstileError
  src/http/*                024
crates/open-shen-transport/proto/sdk.proto
crates/open-shen-data/migrations/{sqlite,postgres}/0002_accounts.sql
crates/open-shen-data/migrations/{sqlite,postgres}/0007_sdk_settings_audit.sql
```

### Config

```toml
[sdk]
regions = ["dev"]                 # every region whose node lists this sdk (011)
auto_create = false               # human: the dev switch
registration = "closed"           # closed | open
password_transport = "rsa"        # rsa | rsa_or_plain
default_permissions = []          # granted to every new account
session_token_ttl_secs = 2592000  # 30 days
combo_token_ttl_secs = 86400      # 1 day
authkey_ttl_secs = 86400          # 1 day
delete_grace_secs = 604800        # 7 days before a deleted account is purged
login_failures_per_account = 5    # per 15 minutes, then refused until the window passes
login_failures_per_address = 20   # per 15 minutes; IPv6 counted per /64
audit_keep_days = 365             # 0 keeps audit rows forever
max_requests_in_flight = 32       # G.sdk.* rpcs at once, per pool (token.verify, the rest); not 0
[sdk.turnstile]                   # required when registration = "open"
site_key = "0x4AAAAAAA..."
secret_file = "/run/secrets/turnstile.secret"   # human: never inline, like 012's hub secret
[sdk.http]
listen = "0.0.0.0:8080"
trusted_proxies = []              # addresses or CIDR ranges; empty: the peer address is used
trusted_proxy_count = 1           # X-Forwarded-For hops the trusted proxies append
trust_cf_connecting_ip = false    # human: only with Cloudflare really in front
[sdk.database]                    # 014
url = "sqlite://data/accounts.db"
```

```rust
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SdkConfig {
    #[serde(default)]
    pub regions: Vec<String>,
    #[serde(default)]
    pub auto_create: bool,
    #[serde(default)]
    pub registration: Registration,
    #[serde(default)]
    pub password_transport: PasswordTransport,
    #[serde(default)]
    pub default_permissions: Vec<String>,
    #[serde(default = "defaults::session_ttl")]
    pub session_token_ttl_secs: u64,
    #[serde(default = "defaults::combo_ttl")]
    pub combo_token_ttl_secs: u64,
    #[serde(default = "defaults::authkey_ttl")]
    pub authkey_ttl_secs: u64,
    #[serde(default = "defaults::delete_grace")]
    pub delete_grace_secs: u64,
    #[serde(default = "defaults::login_failures_per_account")]
    pub login_failures_per_account: u32,
    #[serde(default = "defaults::login_failures_per_address")]
    pub login_failures_per_address: u32,
    #[serde(default = "defaults::audit_keep_days")]
    pub audit_keep_days: u32,
    #[serde(default = "defaults::max_requests_in_flight")]
    pub max_requests_in_flight: u32,
    pub turnstile: Option<TurnstileConfig>,
    // 024's keys: country, geoip, static_dir, announcements, gacha_history_days, pack_path
    pub http: HttpConfig,                       // bootstrap's, the same `[*.http]` dispatch reads
    pub database: DatabaseConfig,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TurnstileConfig {
    pub site_key: String,
    pub secret_file: PathBuf,       // the file's text minus one trailing `\n`, then one `\r`
}

// open-shen-bootstrap/src/client_ip.rs, feature `http`: sdk and dispatch (025) share it.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HttpConfig {
    pub listen: SocketAddr,
    #[serde(default)]
    pub trusted_proxies: Vec<ProxyRange>,       // an address or a CIDR range, from text
    #[serde(default = "one")]
    pub trusted_proxy_count: NonZeroU32,        // 1
    #[serde(default)]
    pub trust_cf_connecting_ip: bool,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Registration { #[default] Closed, Open }

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PasswordTransport { #[default] Rsa, RsaOrPlain }
```

`regions` only decides where sdk registers for node's listing: sdk serves every region's
players either way, since its subjects are global queue groups. `start` runs one `Presence` per
entry (028's `Presence::start`, passing an empty `commands` list); an empty `regions` list registers nowhere and logs one `warn!`, since the operator then sees no
sdk in any region's server list.

`auto_create` stays a boolean because the human named it as a switch. `load_config` fails when
a `regions` entry fails `Region::new`, is `global` or repeats, when
`password_transport = "rsa"` and the password key in `crypto.keys_dir` (004's layout; the default
`resources/keys` holds the committed community key) is missing or does not parse, when a
`default_permissions` entry does not parse, when a TTL, the grace or a login limit is 0, when
`registration = "open"` has no `[sdk.turnstile]`, when its `secret_file` is missing, unreadable or
empty after one trailing `\n` and then one `\r` are trimmed (012's hub secret trim), when a `trusted_proxies` entry
is neither an address nor a CIDR range, or when `trusted_proxy_count` is 0. Cloudflare's
published test keys (always pass) serve development.

### Client address (`open-shen-bootstrap/src/client_ip.rs`)

The address every limiter, Turnstile's `remoteip` and 024's GeoIP lookup use (human order):

1. The socket peer, IPv4-mapped IPv6 read as IPv4. A peer outside `trusted_proxies` is the
   client, and its `CF-Connecting-IP` and `X-Forwarded-For` are never read.
2. From a trusted peer, and only with `trust_cf_connecting_ip = true` (human, default off),
   exactly one `CF-Connecting-IP` that parses as an address.
3. Else the `X-Forwarded-For` hop `trusted_proxy_count` places from the end, every header line
   read as one comma list split as bytes: each trusted proxy appends the address it saw, so the
   hops a client wrote itself sit to the left and are never decoded. The count assumes every
   request crosses all the trusted proxies; one a client reaches directly lets it pick the hop.
   A hop may carry a port (`198.51.100.2:5555`, `[2001:db8::1]:443`), which is dropped.
4. Else (no header, too few hops, a hop that is not an address) the peer. 022's `serve_http`
   hands every handler the peer (human), so the peer is always the last fallback.

The default trusts nobody, so sdk served directly needs no proxy setting. Behind 038's Caddy,
`trusted_proxies` lists Caddy's address or its network's CIDR. `CF-Connecting-IP` is believed
only with the switch on, since any client reaching a trusted proxy can send it; 038's Caddyfile
strips it as well (`request_header -CF-Connecting-IP`, human). With Cloudflare really in front,
the operator drops that strip, lets Caddy accept only Cloudflare's ranges and turns the switch
on. A trusted entry written IPv4-mapped (`::ffff:10.0.0.2`) never matches; write it as IPv4.

```rust
pub struct ProxyRange(IpNet);       // serde from "10.0.0.2" or "173.245.48.0/20"

impl HttpConfig {
    pub fn client_ip(&self, peer: IpAddr, headers: &HeaderMap) -> IpAddr;
    /// The peer is in `trusted_proxies`; dispatch reads `X-Forwarded-Proto` and `-Host` only then.
    pub fn trusts(&self, peer: IpAddr) -> bool;
}
```

The helper lives in `open-shen-bootstrap` beside `serve_http` (human: one helper and one config
shape for sdk and dispatch), behind its `http` feature, which adds `ipnet`. 001 lists bootstrap
as depending on transport only, and no new workspace crate is needed for it.

### Health (`http/mod.rs`)

`health()` is a router serving `GET /healthz`, 200 with an empty body, as dispatch does (025).
sdk is a global kind, so it answers no broker ping (human answer on 011's global ping). `start`
returns 024's router without it, and only sdk's own `run` merges `health()` before `serve_http`:
the all-in-one merges sdk's and dispatch's `start` routers on one listener, where dispatch's
`/healthz` is the only one mounted (022), since axum panics on a route mounted twice.

### Account model

An account is the 014 row plus one column from migration `0002`: `password_changed_at` (the
`password_time` the client shows). `username` is unique and stored lowercased; `email` is
optional. The ban and delete columns are 014's (Depends on). There are no guest accounts
(agent): no decision asks for them, and 024's endpoint sweep decides whether the 7.2 client ever
calls the guest endpoints.

### Names (`name.rs`)

```rust
/// 3 to 64 bytes of `[a-z0-9_.@+-]` after lowercasing; an email address is a valid username.
pub struct Username(String);
/// Contains exactly one `@` with text on both sides, at most 254 bytes, lowercased.
pub struct Email(String);

impl Username { pub fn parse(raw: &str) -> Result<Self, NameError>; pub fn as_str(&self) -> &str; }
impl Email { pub fn parse(raw: &str) -> Result<Self, NameError>; pub fn as_str(&self) -> &str; }

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum NameError {
    #[error("{0} bytes, expected 3 to 64")]
    Length(usize),
    #[error("character {0:?} is not allowed")]
    Character(char),
    #[error("not an email address")]
    NotEmail,
}
```

A login identifier containing `@` is looked up by email first, then by username; anything else by
username only (agent). Auto-create stores the identifier as the username, so an email-shaped
identifier works on the next login either way.

### Passwords (`password.rs`)

```rust
/// What the client sent; `Encrypted` is base64 of PKCS#1 v1.5 under the password key.
pub enum ClientPassword<'a> { Encrypted(&'a str), Plain(&'a str) }

// PasswordKey is 004's, loaded once from crypto.keys_dir (default resources/keys)

pub struct PasswordPolicy { pub min_chars: usize, pub max_chars: usize }  // 8 and 128 (agent)

#[derive(Debug, thiserror::Error)]
pub enum PasswordError {
    #[error("password does not decrypt: {0}")]
    Decrypt(CryptoError),           // also bad base64 and non-UTF-8 (PasswordKey::decrypt)
    #[error("plain passwords are refused (sdk.password_transport = rsa)")]
    PlainRefused,
    #[error("password has {0} characters, expected 8 to 128")]
    Length(usize),
}

pub(crate) fn reveal(
    sent: ClientPassword<'_>,
    key: Option<&PasswordKey>,
    transport: PasswordTransport,
) -> Result<Zeroizing<String>, PasswordError>;
```

- The client encrypts with the public half the patched client carries; the password key in
  `crypto.keys_dir` is its private half. ma-passport encrypts the account identifier the same
  way (`024_SDK_ENDPOINTS` calls `reveal` for it too).
- The policy applies when a password is set (auto-create, registration, admin create), never on
  login, so an account created under an older policy can still log in (agent).
- Hashing and verifying run in `tokio::task::spawn_blocking`: Argon2 with the default parameters
  takes tens of milliseconds of CPU.
- The revealed password lives in a `Zeroizing<String>` (`zeroize`, a direct dependency) and is
  never logged.

### Tokens (`token.rs`)

```rust
/// 32 characters of `[A-Za-z0-9]` from the OS RNG; what the client holds.
#[derive(Clone, PartialEq, Eq)]
pub struct TokenSecret(String);
/// Lowercase hex SHA-256 of the secret; the only form stored (`account_token.token_key`).
pub struct TokenHash(String);

impl TokenSecret {
    pub fn generate() -> Self;
    /// Rejects anything but 32 alphanumerics, so junk never reaches the database.
    pub fn parse(raw: &str) -> Option<Self>;
    pub fn hash(&self) -> TokenHash;
    pub fn expose(&self) -> &str;
}

pub struct TokenTtl { pub session: Duration, pub combo: Duration }

pub struct IssuedToken { pub secret: TokenSecret, pub expires_at: UnixMillis }
```

- `Session`: issued by password logins (024), proves the account to the sdk, lives
  `session_token_ttl_secs`, many per account (one per device).
- `Combo`: issued by the combo granter login against a live session token, proves the account to
  the gate, lives `combo_token_ttl_secs` (1 day), one per combo login (issuing leaves the
  account's others live, so another device's login does not refuse this one's), and stays
  reusable until it expires, so a reconnect needs no new login. One live game session per
  account is the game's relogin kick, not the token.

Only hashes are stored, so a leaked database holds no live token (agent). A token check is
`store.token(kind, &secret.hash())`, then `row.account_id == claimed && row.expires_at > now`.
Expiry is fixed at issue; using a token does not extend it (agent).

`sweep.rs` runs `delete_expired_tokens(now)` every hour on every sdk instance (deletes are
idempotent) and logs the count at `debug!`.

### The account service (`accounts/mod.rs`)

All operations take `now: UnixMillis`, as 014's store does, so tests control time. The config's
`*_ttl_secs` and `delete_grace_secs` are seconds and convert to milliseconds at the edge
(`now + secs * 1000`), nowhere else.

```rust
#[derive(Clone)]
pub struct Accounts {
    store: Store,
    key: Option<Arc<PasswordKey>>,
    policy: PasswordPolicy,
    transport: PasswordTransport,
    auto_create: bool,
    defaults: PermissionSet,
    ttl: TokenTtl,                              // session, combo and authkey
    delete_grace: Duration,
    limiter: Arc<LoginLimiter>,
    changed: Arc<Mutex<Option<mpsc::UnboundedSender<(AccountRow, AccountChange)>>>>,  // changes()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccountChange { Permissions, Banned, Deleted }

pub enum AccountKey<'a> { Id(AccountId), Username(&'a str) }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Created { Existing, AutoCreated }

pub struct Login { pub account: AccountRow, pub session: IssuedToken, pub created: Created }

pub enum NewAccountSource { AutoCreate, Registration, Admin }

pub struct CreateAccount<'a> {
    pub username: &'a str,
    pub email: Option<&'a str>,
    pub password: &'a str,
    pub permissions: Option<PermissionSet>,   // None: sdk.default_permissions
}

impl Accounts {
    pub async fn login_password(&self, identifier: &str, password: ClientPassword<'_>,
        client: IpAddr, now: UnixMillis) -> Result<Login, AccountError>;
    pub async fn login_session(&self, account: AccountId, session: &str, now: UnixMillis)
        -> Result<AccountRow, AccountError>;
    /// The live session token's account, for 024's verifySToken when `mid` is not an id.
    pub async fn session_owner(&self, session: &str, now: UnixMillis)
        -> Result<AccountId, AccountError>;
    pub async fn issue_combo(&self, account: AccountId, session: &str, now: UnixMillis)
        -> Result<IssuedToken, AccountError>;
    pub async fn verify_combo(&self, account: AccountId, combo: &str, now: UnixMillis)
        -> Result<AccountRow, AccountError>;
    pub async fn create(&self, new: CreateAccount<'_>, source: NewAccountSource, now: UnixMillis)
        -> Result<AccountRow, AccountError>;
    pub async fn get(&self, key: AccountKey<'_>) -> Result<AccountRow, AccountError>;
    pub async fn set_permissions(&self, account: AccountId, set: PermissionSet, now: UnixMillis)
        -> Result<AccountRow, AccountError>;
    /// Every account whose stored set equals `from` gets `to`; returns how many changed.
    pub async fn replace_permissions(&self, from: &PermissionSet, to: &PermissionSet,
        now: UnixMillis) -> Result<u32, AccountError>;
    /// 024 calls it after a lookup that differs from the stored value.
    pub async fn set_country(&self, account: AccountId, country: &str, now: UnixMillis)
        -> Result<(), AccountError>;
    pub async fn ban(&self, account: AccountId, until: BanUntil, reason: &str, now: UnixMillis)
        -> Result<AccountRow, AccountError>;
    pub async fn unban(&self, account: AccountId, now: UnixMillis)
        -> Result<AccountRow, AccountError>;
    pub async fn delete(&self, account: AccountId, now: UnixMillis)
        -> Result<AccountRow, AccountError>;
    pub async fn reactivate(&self, account: AccountId, now: UnixMillis)
        -> Result<AccountRow, AccountError>;
    pub async fn issue_authkey(&self, account: AccountId, uid: Uid, region: &Region,
        now: UnixMillis) -> Result<IssuedToken, AccountError>;
    pub async fn verify_authkey(&self, authkey: &str, now: UnixMillis)
        -> Result<AuthkeyOwner, AccountError>;
}

#[derive(Debug, thiserror::Error)]
pub enum AccountError {
    #[error("name: {0}")]
    Name(#[from] NameError),
    #[error("password: {0}")]
    Password(#[from] PasswordError),
    #[error("no such account")]
    UnknownAccount,
    #[error("wrong password")]
    WrongPassword,
    #[error("too many failed logins, retry in {retry_after_secs} s")]
    Throttled { retry_after_secs: u64 },
    #[error("token is unknown, expired or belongs to another account")]
    TokenRejected,
    #[error("account is banned until {until:?}")]
    Banned { until: BanUntil, reason: String },
    #[error("account is deleted")]
    Deleted,
    #[error("the ban's end has already passed")]
    BanEndPassed,
    #[error("registration is closed")]
    RegistrationClosed,
    #[error("username is taken")]
    UsernameTaken,
    #[error("email is taken")]
    EmailTaken,
    #[error("hash: {0}")]
    Hash(#[from] CryptoError),
    #[error("storage: {0}")]
    Store(DataError),        // DataError::UsernameTaken and EmailTaken map to the variants above
}
```

`login_password`:

1. `limiter.check(LimitKey::Address(client))`: over the limit is `Throttled`, before any
   decryption or hashing work.
2. `reveal` the password (errors are `Password`).
3. Look the identifier up (Names above). Not found and `auto_create` off: `UnknownAccount`, which
   counts one failure against the address.
4. Not found and `auto_create` on: `create(.., AutoCreate)` with the identifier as username. A
   concurrent creator winning (`UsernameTaken`) means re-read and continue at step 5 (the race
   Starlight's `AuthService` handles the same way).
5. Found: `limiter.check(LimitKey::Account(id))` (`Throttled` over the limit), then `verify` on a
   blocking thread; mismatch is `WrongPassword` and counts one failure against both the account
   and the address. A match clears the account's failures.
6. `check_not_deleted(&row)` (below): a deleted account is `Deleted`; a banned one logs in
   (human answer 023#ban-vs-login). The check follows the password check, so a wrong guess
   learns nothing about the delete.
7. Issue a session token: insert `TokenRow { kind: Session, expires_at: now + ttl.session }`.
8. `info!` on auto-create (`auto-created account {id}`); `debug!` on every login. A wrong password
   logs at `debug!` with the account id, never the identifier, so the log is not a username probe;
   a throttled login logs at `info!` with the account id or the address.

### Failed-login limiter (`limiter.rs`)

```rust
#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum LimitKey { Account(AccountId), Address(IpAddr) }   // IPv6 keyed by its /64

pub struct LoginLimiter {
    failures: Mutex<HashMap<LimitKey, VecDeque<UnixMillis>>>,   // std lock, never across await
    per_account: u32,
    per_address: u32,
}

pub const LOGIN_WINDOW: Duration = Duration::from_secs(15 * 60);

impl LoginLimiter {
    /// `Err(retry_after_secs)` once the key holds its limit of failures inside the window.
    pub fn check(&self, key: LimitKey, now: UnixMillis) -> Result<(), u64>;
    pub fn fail(&self, key: LimitKey, now: UnixMillis);
    pub fn clear(&self, key: LimitKey);
    /// Drops keys whose newest failure left the window; run by `sweep.rs`.
    pub fn prune(&self, now: UnixMillis);
}
```

- Limits are `login_failures_per_account` (5) and `login_failures_per_address` (20) per 15
  minutes (agent). A sliding window: the refusal lasts until the oldest counted failure is 15
  minutes old.
- The address is `client_ip`'s (above). An IPv6 address is reduced to its /64, since one host
  commonly holds a whole /64.
- The counters live in memory per sdk instance; several instances behind one proxy each count on
  their own, so the effective limit is the configured one times the instance count (agent).
- Only password logins are limited. Session, combo and authkey checks compare 32 random
  alphanumerics, which no guessing rate reaches.

`login_session` and `issue_combo` run the same `check_not_deleted` after the token check, so a
banned account gets its session and combo tokens; `verify_combo` runs the full `standing` check
(`check_active`), which refuses a ban too. `issue_combo`: `login_session` first, then insert a
fresh one.
The combo granter request carries the session token and the account id; both must match
(`TokenRejected` otherwise).

`verify_combo` (the gate path): parse the secret, look it up, compare account and expiry, then
`account_by_id`. It does not consume the token: the client presents the same combo token again
when it reconnects (reconnect in-game check below). This is where an account ban is refused
(human answer 023#ban-vs-login): a live combo of a banned account is `Banned` with the ban's end
and reason (`ACCOUNT_FREEZE`), which the gate answers 21 with both (027). A token that is
malformed, missing, expired or of another account is `TokenRejected`, whatever the account's
standing; no lookup tells a tokenless caller anything. The earlier standing answer for a missing
token (`combo_refusal`, `BannedUnproven`) existed only because a ban revoked the combo, and is
gone: a ban revokes no combo now, and a deleted account's revoked combo answers `TOKEN_ERROR`,
which the gate answers 12 exactly as it did `ACCOUNT_NOT_EXIST` (agent).

`create` is the single creation path:

1. `RegistrationClosed` when `source` is `Registration` and `sdk.registration` is `closed`.
2. `Username::parse`, `Email::parse` when given, the password policy.
3. Hash, then `store.create_account(NewAccount { .. })`.
4. `info!("account {id} created by {source:?}")`.

`set_permissions` updates the row and sends it on `changed` with `AccountChange::Permissions`,
which `broker.rs` publishes. `replace_permissions` compares `to_db_string` forms in
one statement, 014's `replace_account_permissions(from, to, now)` (`UPDATE ... WHERE permissions =
$from RETURNING *`), and sends one `Permissions` change per returned row. sdk applies no grant guard
itself: the caller's own set is checked by the admin router before either call (035).

### Bans and deletion (`standing.rs`)

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BanUntil { Permanent, At(UnixMillis) } // stored as banned_until, BAN_PERMANENT = Permanent

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Standing {
    Active,
    Banned { until: BanUntil, reason: String },
    Deleted { purge_after: UnixMillis },
}

/// A ban whose time has passed reads as `Active`; deletion wins over a ban.
pub(crate) fn standing(row: &AccountRow, now: UnixMillis) -> Standing;

// In accounts/mod.rs, over `standing`:
/// The logins and `issue_combo`: only a delete refuses, a banned account still logs in.
fn check_not_deleted(row: &AccountRow) -> Result<(), AccountError>;
/// `verify_combo` and the authkeys: a ban or a delete refuses.
fn check_active(row: &AccountRow, now: UnixMillis) -> Result<(), AccountError>;
```

- `ban` writes `set_account_ban(account, Some(at), reason)` (`BanUntil::Permanent` as
  `Some(BAN_PERMANENT)`, `At(t)` as `Some(t)`), deletes the account's authkeys, and sends
  `AccountChange::Banned` on `changed`. Session and combo tokens stay: a banned account keeps
  logging in, and its combo is what the gate's 21 is answered for (human answer
  023#ban-vs-login). Authkeys are still revoked (the earlier human rule), since `issue_authkey`
  and `verify_authkey` still refuse a ban. `unban` clears the columns; nothing is published
  because no game needs to act.
- A permanent ban stays stored as 014's `BAN_PERMANENT` and is sent as `u64::MAX`; the gate turns
  it into an end 50 years after the refusal (human answer 027#permanent-ban-time, 027). Storing
  a real end 50 years out was the alternative; the flag keeps "permanent" readable in
  `AccountInfo` and the admin output, and shares one mapping with dbgate's region bans (agent).
- A ban whose end has already passed (`At(t)` with `t <= now`) is refused with `BanEndPassed`
  (human, an invalid argument): the existing ban, if any, stays as it was, nothing is revoked or
  sent. `standing` still reads an expired stored ban as none.
- `ban` and `delete` send their change even when revoking the tokens fails, then return that
  error; the write already took effect and the games must kick (agent).
- Every token insert re-reads the account afterwards and, when its kind is now refused (a
  session or combo of a deleted account, an authkey of a banned or deleted one), deletes the
  account's tokens of that kind and returns `Deleted` or `Banned` (agent). A login that passed its
  check before a delete's write would otherwise insert after the delete's revoke, and its token
  would work again after `reactivate`.
- `delete` writes `mark_account_deleted(account, now, now + delete_grace)`, deletes the session,
  combo and authkey tokens (human) and sends `AccountChange::Deleted`. The account's player data
  stays untouched until the purge.
- `reactivate` within the grace clears `deleted_at` and `purge_after`; after the purge the
  account is gone and the call is `UnknownAccount`. Only admin (035) reactivates (agent).
- `sweep.rs` also runs `purge_due(now)` every hour, which removes accounts whose `purge_after`
  has passed together with their tokens, and logs each purged id at `info!`. Player blobs in each
  region are purged by dbgate (029) on its own `player_uid` schedule.
- The kick: each game kicks every online uid of the account on `AccountChangedNotify` with
  `Banned` or `Deleted` (031). Gate, game and node keep no ban state of their own.
- A deleted account keeps the earlier behaviour (014, 035): refused at login with `Deleted`, every
  session, combo and authkey revoked, and refused at the gate with 12.

### Authkeys (`authkey.rs`)

The game asks for one on `GetAuthkeyReq` (065, 063); sdk's history pages verify it (024).

```rust
/// `<region>.<uid>.<32 alphanumerics>`; only the SHA-256 of the whole string is stored.
pub struct Authkey(String);

pub struct AuthkeyOwner { pub account: AccountId, pub uid: Uid, pub region: Region }
```

`issue_authkey` refuses a banned or deleted account, inserts `TokenRow { kind: Authkey,
expires_at: now + authkey_ttl_secs }` and keeps older authkeys (several regions may hold one).
A ban or a delete revokes them all, so none works again after `unban` or `reactivate`.
`verify_authkey` parses region and uid out of the string, checks the hash and expiry, then the
account's standing.

### Permission nodes

`003_TYPES` owns `PermissionNode`, `PermissionSet` and their matching rules: dotted lowercase
words, a trailing `.*` granting everything below it, `*` alone granting everything, a leading `-`
denying a node or a subtree (`*,-admin.*` is everything except admin), stored with
`to_db_string`. A negation always wins, whatever the order or specificity of the grants beside it
(003's rule). This plan only uses them:

- `allows(node)` is the only check; sdk never interprets a node itself.
- The empty set allows nothing. There is no implicit default set at check time; defaults are
  copied into the row at creation, so what an operator sees in the database is what applies.
  Changing `sdk.default_permissions` therefore leaves existing accounts alone; the admin CLI moves
  every account still on the old set to a new one with `replace_permissions` (035).
- `set_permissions` replaces the whole set; there is no merge operation.
- Node names sdk and the registration page assign: none. Commands (034) and admin (035) name
  theirs, and `sdk.default_permissions` (default `""`) lists what a new account gets, denials
  included.

### Broker operations (`broker.rs`, `proto/sdk.proto`)

`sdk` serves every rpc with `Delivery::Queue(sdk)`; instances share the database and hold no
state of their own, so any instance answers.

Each rpc answers only the service kinds 011's caller column names for it (human): `token.verify`
gate; `account.get` game and admin; `account.set_permissions` and `account.replace_permissions`
game and admin (assumed, recommended, 023#permissions-from-game: 034's `permission` command and
035's `R.game.{id}.admin.run` send them from the game); `authkey.issue` game; `authkey.verify`
game and sdk; `setting.list` dispatch, game, multi and admin (multi follows `clock/<region>`,
036); `setting.put` game and admin (agent, for 034's `time`, which the game's router writes as
`clock/<region>`; a game may write only `clock/<its region>`, its scope's region, any other key
refused like a caller outside the column); `audit.append` admin and game;
every other rpc admin alone. Any
other kind is refused before the handler runs with `FailStatus::BadRequest` and the text
`"<kind> may not call <operation>"` (for example `game may not call account.ban`), logged at
`warn!`, exactly as dbgate refuses (029). The kind is the sender identity the broker carries.

```proto
syntax = "proto3";
package open_shen.transport;

message AccountInfo {
  uint32 account_id = 1;
  string username = 2;
  reserved 3;
  string permissions = 4;     // PermissionSet::to_db_string
  uint64 created_at_ms = 5;
  uint64 banned_until_ms = 6; // 0: not banned, u64::MAX: permanent
  string ban_reason = 7;
  uint64 deleted_at_ms = 8;   // 0: not deleted
  uint64 updated_at_ms = 9;   // the last write; receivers drop a notify older than they hold
}

message VerifyTokenReq {      // G.sdk.token.verify, gate -> sdk
  uint32 account_id = 1;      // GetPlayerTokenReq.account_uid, parsed by the gate
  string combo_token = 2;
}
message VerifyTokenRsp {
  int32 retcode = 1;          // SUCC, TOKEN_ERROR, ACCOUNT_NOT_EXIST, ACCOUNT_FREEZE
  AccountInfo account = 2;    // set on SUCC
  uint64 banned_until_ms = 3; // set with ACCOUNT_FREEZE, u64::MAX: permanent
  string ban_reason = 4;      // set with ACCOUNT_FREEZE
}

message GetAccountReq {       // G.sdk.account.get, game and admin -> sdk
  oneof key {
    uint32 account_id = 1;
    string username = 2;      // 035 looks accounts up by name
  }
}
message GetAccountRsp {
  int32 retcode = 1;          // SUCC, ACCOUNT_NOT_EXIST
  AccountInfo account = 2;
}

enum AccountChange {
  ACCOUNT_CHANGE_NONE = 0;
  ACCOUNT_CHANGE_PERMISSIONS = 1;
  ACCOUNT_CHANGE_BANNED = 2;
  ACCOUNT_CHANGE_DELETED = 3;
}

message AccountChangedNotify { // G.sdk.account.changed, sdk -> every game, fan-out
  AccountInfo account = 1;
  AccountChange change = 2;   // BANNED and DELETED: the game kicks (031)
}

message IssueAuthkeyReq {     // G.sdk.authkey.issue, game -> sdk
  uint32 account_id = 1;
  uint32 uid = 2;
  string region = 3;
}
message IssueAuthkeyRsp {
  int32 retcode = 1;          // SUCC, ACCOUNT_NOT_EXIST, ACCOUNT_FREEZE
  string authkey = 2;
  uint64 expires_at_ms = 3;
}
message VerifyAuthkeyReq {    // G.sdk.authkey.verify, sdk web pages and game -> sdk
  string authkey = 1;
}
message VerifyAuthkeyRsp {
  int32 retcode = 1;          // SUCC, TOKEN_ERROR, ACCOUNT_FREEZE
  uint32 account_id = 2;
  uint32 uid = 3;
  string region = 4;
}
```

Served by sdk for `035_ADMIN`:

```proto
message CreateAccountReq {    // G.sdk.account.create
  string username = 1;
  string email = 2;           // empty: none
  string password = 3;        // plain; the admin channel is not the client
  string permissions = 4;     // empty: sdk.default_permissions
}
message CreateAccountRsp {
  int32 retcode = 1;          // SUCC, FAIL
  AccountInfo account = 2;
  string reason = 3;          // why, set with FAIL
}
message SetPermissionsReq {   // G.sdk.account.set_permissions
  uint32 account_id = 1;
  string permissions = 2;
}
message SetPermissionsRsp {
  int32 retcode = 1;
  AccountInfo account = 2;
}
message BanAccountReq {       // G.sdk.account.ban
  uint32 account_id = 1;
  uint64 until_ms = 2;        // 0: permanent
  string reason = 3;
}
message AccountIdReq {        // G.sdk.account.unban, .delete, .reactivate
  uint32 account_id = 1;
}
message AccountRsp {          // reply to ban, unban, delete, reactivate
  int32 retcode = 1;          // SUCC, ACCOUNT_NOT_EXIST, FAIL (a ban whose end has passed)
  AccountInfo account = 2;
  string reason = 3;          // the FAIL text
}
message ReplacePermissionsReq { // G.sdk.account.replace_permissions
  string from = 1;            // to_db_string of the set to look for; "" matches empty sets
  string to = 2;
}
message ReplacePermissionsRsp {
  int32 retcode = 1;          // SUCC, FAIL when either set does not parse
  uint32 changed = 2;
}

message Setting {
  string key = 1;             // "maintenance/<region>" (025)
  string value_json = 2;
  uint64 updated_at_ms = 3;
  string updated_by = 4;      // the caller's audit form (035)
}
message ListSettingsReq {     // G.sdk.setting.list, dispatch, game and admin -> sdk
  string prefix = 1;          // "" lists every setting
}
message ListSettingsRsp {
  int32 retcode = 1;
  repeated Setting settings = 2;
}
message PutSettingReq {       // G.sdk.setting.put, game and admin -> sdk
  string key = 1;
  string value_json = 2;      // empty deletes the setting
  string updated_by = 3;
}
message PutSettingRsp {
  int32 retcode = 1;          // SUCC, FAIL (bad key, value not JSON or over 16 KiB)
}
message SettingChangedNotify { // G.sdk.setting.changed, sdk -> every subscriber, fan-out
  Setting setting = 1;        // value_json empty: deleted
}

message AuditEntry {
  uint64 id = 1;
  uint64 at_ms = 2;
  string caller = 3;          // "player 100000001", "console 1", "token ops"
  string op = 4;
  string region = 5;
  uint32 target_uid = 6;      // 0: none
  string outcome = 7;         // "ok" or the error text
}
message AppendAuditReq {      // G.sdk.audit.append, admin router -> sdk
  AuditEntry entry = 1;       // id ignored
}
message AppendAuditRsp { int32 retcode = 1; }
message ListAuditReq {        // G.sdk.audit.list, admin -> sdk
  uint64 since_ms = 1;        // 0: no lower bound
  uint64 until_ms = 2;        // 0: no upper bound
  string caller = 3;          // "": any
  uint32 target_uid = 4;      // 0: any
  uint32 limit = 5;           // 0: 100, at most 1000; newest first
}
message ListAuditRsp {
  int32 retcode = 1;
  repeated AuditEntry entries = 2;
}
```

Failure mapping: a request that does not decode is answered by the broker (`BAD_REQUEST`), and
so are a `GetAccountReq` without a key and an `AppendAuditReq` without an entry; an
`AccountError::Store` or `Hash` is `Request::fail(FailStatus::Internal, ..)` with a fixed text,
the detail only in sdk's log; every other error is an OK reply with the retcode in the table, and
text only in a `reason` field (011, human):

| Error | Retcode |
|---|---|
| `TokenRejected`, unparsable token | `TOKEN_ERROR` |
| `UnknownAccount`, `Deleted` | `ACCOUNT_NOT_EXIST` |
| `Banned` | `ACCOUNT_FREEZE` |
| `Name`, `Password`, `UsernameTaken`, `EmailTaken` | `FAIL`, the error text in `reason` |
| `BanEndPassed` | `FAIL`, the error text in `reason`; 035 reads it as an invalid argument |

`Throttled` comes only from `login_password`, which is HTTP (024), so no broker reply carries it.

The game caches each online player's `PermissionSet` from `GetAccountRsp` at login and replaces it
on `AccountChangedNotify` (a cached fact; `034_GAME_COMMANDS` owns the cache), and kicks on
`BANNED` or `DELETED` (`031_GAME_LOGIN_SAVE`). The gate needs only `VerifyTokenRsp.account`,
and on `ACCOUNT_FREEZE` the ban's `banned_until_ms` and `ban_reason`, which it sends with its 21
(`027_GATE_ROUTING`, human answer 027#ban-details); only a live combo of the account reaches
`ACCOUNT_FREEZE`.

Each account write that publishes (permissions, replace, ban, delete) queues its change with the
row it committed, and unban and reactivate take the same lock, so one sdk instance publishes its
changes in commit order. A `BANNED` or `DELETED` is queued only while its row still shows the ban
or the deletion, since gate and game kick on the kind alone. Instances do not order their
publishes against each other, so `AccountInfo.updated_at_ms` orders them for the receivers
(human, open question 2): it is the row's `updated_at`. Every account write, `set_country` and
014's `update_account` included, stores `GREATEST(updated_at + 1, now)` (MongoDB: a pipeline
update with `$max`), so
the stamp never moves back on a row, whatever clock or lock order wrote it (agent); the writes
that hold the write lock take their stamp from the clock once they hold it (014's
`set_account_ban`, `mark_account_deleted` and `reactivate_account` take one). A receiver keeps
the stamp of what it last applied for each player and drops an older notify: the gate per
session, from `VerifyTokenRsp.account` (027), kicking only sessions whose verified stamp is not
newer; the game per login attempt and online player, from `GetAccountRsp` at login and from each
notify it applies, for the permission cache (034) and the ban and delete kicks (031). An equal
stamp is applied, and a 0 stamp is an sdk from before the field, so it is always applied. Any
notify a receiver applies whose row is banned or deleted kicks too, whatever its kind, so a ban
whose own notify lost the race to a later permissions change still closes the player (agent).
025 subscribes to no account notify.

### Runtime settings (`settings.rs`)

Settings an operator changes while running live in sdk's database, the one global database
(`022_SERVER_FACADE`'s rule). sdk stores and serves them without interpreting a value:

```rust
/// `[a-z0-9_.-]+` segments joined by `/`, at most 128 bytes.
pub struct SettingKey(String);
impl SettingKey { pub fn parse(raw: &str) -> Option<Self>; }

#[derive(Clone)]
pub struct Settings { store: Store }

impl Settings {
    pub async fn list(&self, prefix: &str) -> Result<Vec<SettingRow>, DataError>;
    /// `value` must parse as JSON and be at most 16 KiB; the row comes back with its stored stamp.
    pub async fn put(&self, key: &SettingKey, value: &str, by: &str, now: UnixMillis)
        -> Result<SettingRow, SettingError>;
    /// The stored stamp, never below the row's last; `None` when no such setting was stored.
    pub async fn delete(&self, key: &SettingKey, by: &str, now: UnixMillis)
        -> Result<Option<UnixMillis>, DataError>;
}
```

Every successful put, and every delete that removed a setting, publishes `SettingChangedNotify` on
`G.sdk.setting.changed`. Within one sdk instance puts are serialised from commit to publish, and
the clock is read once that lock is held, so that instance's last notify for a key carries its
stored value. Notifies from two instances can arrive out of commit order, so `updated_at_ms` is
the row's `updated_at` as stored, which like the account stamp never moves back on a row: 014's
`put_setting` stores `GREATEST(updated_at + 1, now)` on every backend, and `delete_setting`
keeps the row with an empty value under a stamp taken the same way, so a put after a delete still
stamps past it (agent: a removed row would restart the stamp from the writer's clock). Every
receiver keeps the stamp it last applied for each key and drops a notify older than it; an equal
stamp is applied, and a 0 stamp is unstamped: every sdk has sent `updated_at_ms`, so only a
hand-built notify carries 0, and it is always applied. A list answer is applied whatever its
stamps, since it is the heal for a lost or misordered notify, and raises each listed key's held
stamp: 025 per `maintenance/<region>`, 011's `follow_clock` for `clock/<region>` (030, 036). Both
share transport's `SettingStamp`. During a rolling upgrade an older sdk on the same database lists
a deleted row with its empty value (receivers read that as no window and offset 0), deletes rows
outright, and stamps a put with its own clock, which can move a row's stamp back; a receiver may
then drop newer notifies until the stamps pass what it holds, and the 60 s list heals the value
meanwhile. The ordering holds once every sdk runs with these stamps. The
key families defined today are `maintenance/<region>` (`025_DISPATCH`: the value is its
stop-server window; the admin maintenance command writes it, 035) and `clock/<region>` (`{"offset_ms":
<i64>}`, the region's admin clock offset; 034's `time` writes it through 035's router, every game
and multi of the region follows it, 030 and 036).

### Audit (`audit.rs`)

```rust
#[derive(Clone)]
pub struct Audit { store: Store, keep: Option<Duration> }   // audit_keep_days, 0 = None

impl Audit {
    pub async fn append(&self, entry: &AuditEntry) -> Result<u64, DataError>;
    pub async fn list(&self, filter: &AuditFilter) -> Result<Vec<AuditEntry>, DataError>;
}
```

The admin router writes one row per operation, chat and console commands included (035); sdk only
stores them, with `caller` as the router wrote it, and stamps an `at_ms` of 0 or past its own clock
with the time it stores the row. `G.sdk.audit.list` maps `ListAuditReq` onto 014's
`AuditFilter`: a 0 `since_ms`,
`until_ms` or `target_uid` and an empty `caller` become `None`, and `limit` is clamped (0 becomes
100, at most 1000) before `list` is called. `sweep.rs` deletes rows older than `audit_keep_days` every hour.

### Registration page (`http/register.rs`)

```
GET  /account/register     the form: username, email (optional), password, password again, and
                           the Turnstile widget
POST /account/register     application/x-www-form-urlencoded, same fields plus
                           cf-turnstile-response
```

```rust
#[derive(Deserialize)]
pub struct RegisterForm {
    pub username: String,
    #[serde(default)]
    pub email: String,
    pub password: String,
    pub password_again: String,
    #[serde(rename = "cf-turnstile-response", default)]
    pub turnstile: String,
}

// open-shen-bootstrap/src/limiter.rs, shared with 025's `GET /query_cur_region` limit.
pub struct AddressLimiter {
    limit: usize,
    window_ms: u64,
    recent: Mutex<HashMap<IpAddr, VecDeque<u64>>>,   // std lock
}

impl AddressLimiter {
    pub fn new(limit: NonZeroU32, window: Duration) -> Self;
    /// Counts the attempt when admitted, IPv6 per /64; prunes entries older than the window.
    pub fn admit(&self, ip: IpAddr, now_ms: u64) -> bool;
}
// Register holds AddressLimiter::new(5, one hour) (agent) and passes `UnixMillis::now().0`.
```

- With `registration = "closed"` both routes answer 404, so a closed server shows nothing.
- The page is `static/register.html` (024's override directory may replace it) with two
  placeholders: `{{message}}`, replaced by a fixed, HTML-escaped message chosen by the outcome
  ("Account created. You can log in from the game.", "That username is taken.", and so on), and
  `{{turnstile_site_key}}`, the configured site key, HTML-escaped. User input is never echoed back
  (agent).
- The page loads `https://challenges.cloudflare.com/turnstile/v0/api.js` and holds one
  `<div class="cf-turnstile" data-sitekey="{{turnstile_site_key}}">` inside the form; the widget
  adds the `cf-turnstile-response` field.
- POST order: the address limiter (cheapest), then Turnstile, then the form checks and `create`. A
  failed or missing captcha re-renders the form with HTTP 400 and "The captcha check failed.
  Please try again."; it counts against the address limit like any other attempt.
- No cookies and no session, so there is nothing for a cross-site request to ride on; no CSRF
  token is needed (agent).
- The address is `client_ip`'s (Client address, above).
- Mismatched passwords and policy failures re-render the form with HTTP 400; success with 201.
- The form posts the password in plain text, so production serves it over HTTPS at the proxy
  (`038_COMPOSE_DEPLOY`).

### Turnstile (`http/turnstile.rs`)

```rust
pub const SITEVERIFY_URL: &str = "https://challenges.cloudflare.com/turnstile/v0/siteverify";

#[derive(Clone)]
pub struct Turnstile {
    client: reqwest::Client,
    url: Arc<str>,                   // SITEVERIFY_URL; tests point it at a local stub
    site_key: Arc<str>,
    secret: Arc<Zeroizing<String>>,
}

#[derive(Debug, thiserror::Error)]
pub enum TurnstileError {
    #[error("no captcha token, or one over 2048 bytes")]
    Missing,
    #[error("rejected: {0:?}")]
    Rejected(Vec<String>),           // Cloudflare's error-codes
    #[error("siteverify unreachable: {0}")]
    Unreachable(String),
}

impl Turnstile {
    /// POSTs `secret`, `response` and `remoteip` as a form, 5 s timeout.
    pub async fn verify(&self, token: &str, client_ip: IpAddr) -> Result<(), TurnstileError>;
}

/// The JSON reply's `success` and `error-codes`; pure, so tested without the network.
pub(crate) fn read_siteverify(body: &[u8]) -> Result<(), TurnstileError>;
```

- An empty token or one over 2048 bytes (Cloudflare's maximum) is `Missing` without a call.
- Fail closed: a timeout, a non-2xx answer or a body that does not parse refuses the
  registration and logs at `warn!`; tokens are single use, so nothing is retried.
- The secret never appears in a log line or an error text.

## Persistence

Migration `0002_accounts.sql`, SQLite (Postgres identical with `BIGINT` for `INTEGER`):

```sql
ALTER TABLE account ADD COLUMN password_changed_at INTEGER NOT NULL DEFAULT 0;
ALTER TABLE account ADD COLUMN country TEXT NOT NULL DEFAULT '';   -- ISO 3166 alpha-2, '' unknown
```

Migration `0007_sdk_settings_audit.sql` (014's ledger), the runtime settings `025_DISPATCH` reads
and the audit rows `035_ADMIN` writes, both in sdk's database:

```sql
CREATE TABLE setting (
    key        TEXT    PRIMARY KEY,        -- SettingKey
    value      TEXT    NOT NULL,           -- JSON, at most 16 KiB
    updated_at INTEGER NOT NULL,
    updated_by TEXT    NOT NULL
);

CREATE TABLE admin_audit (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    at         INTEGER NOT NULL,
    caller     TEXT    NOT NULL,
    op         TEXT    NOT NULL,
    region     TEXT    NOT NULL,
    target_uid INTEGER,                    -- NULL: no target
    outcome    TEXT    NOT NULL
);
CREATE INDEX admin_audit_at ON admin_audit (at);
```

Additions to `014_DATA_STORAGE`'s types and store:

```rust
pub struct AccountRow {
    /* 014 fields, ban and delete columns included */
    pub password_changed_at: UnixMillis,
    pub country: String,
}
pub enum TokenKind { /* 014 kinds */ Authkey = 4 }
pub struct SettingRow { pub key: String, pub value: String, pub updated_at: UnixMillis,
                        pub updated_by: String }   // value "": deleted, never listed
pub struct AuditRow { pub id: u64, pub at: UnixMillis, pub caller: String, pub op: String,
                      pub region: String, pub target_uid: Option<Uid>, pub outcome: String }

impl Store {
    pub async fn replace_account_permissions(&self, from: &str, to: &str, now: UnixMillis)
        -> Result<Vec<AccountRow>, DataError>;
    pub async fn list_settings(&self, prefix: &str) -> Result<Vec<SettingRow>, DataError>;
    pub async fn put_setting(&self, row: &SettingRow) -> Result<UnixMillis, DataError>;
    pub async fn delete_setting(&self, key: &str, by: &str, now: UnixMillis)
        -> Result<Option<UnixMillis>, DataError>;
    pub async fn append_audit(&self, row: &AuditRow) -> Result<u64, DataError>;
    pub async fn list_audit(&self, filter: &AuditFilter) -> Result<Vec<AuditRow>, DataError>;
    pub async fn delete_audit_before(&self, at: UnixMillis) -> Result<u64, DataError>;
}
```

`token_key` holds `TokenHash`, or the hash of the whole `Authkey` string. The ban and delete
columns and their operations are 014's. An email-shaped name names one account in the database
too (human): 014's `0009_account_name.sql` makes every username and every email that differs from
it a key of `account_name`, so two concurrent creates cannot both claim one; the insert that loses
maps to `UsernameTaken` or `EmailTaken`. `create` still checks first, to skip Argon2 for a taken
name. Like every table, `setting` and `admin_audit` exist in
dbgate's databases too and stay empty there (014's one-schema rule).

## Events and intents

None inside the game. Broker topics, above: `G.sdk.account.changed`, published on a permission
change (one per account on a bulk replace), a ban and a delete; `G.sdk.setting.changed`, published
on every setting put, and every delete that removed a setting.

## Packets

None. Client HTTP is `024_SDK_ENDPOINTS`; `GetPlayerTokenReq` is `027_GATE_ROUTING`.

## Data

None. No resource pack table is read.

## Tests

Unit tests:

- `name.rs`: `usernames_are_lowercased_and_limited_to_the_allowed_characters`,
  `an_email_address_is_a_valid_username`, `email_needs_exactly_one_at_with_text_on_both_sides`.
- `standing.rs`: `an_expired_ban_reads_as_active`, `a_permanent_ban_never_expires`,
  `deletion_wins_over_a_ban`.
- `authkey.rs`: `an_authkey_carries_its_region_and_uid`,
  `an_authkey_with_a_malformed_prefix_is_rejected`.
- `password.rs` (with a 2048-bit test key under `tests/fixtures/`):
  `an_encrypted_password_is_revealed_with_the_password_key_file`,
  `a_plain_password_is_refused_under_the_rsa_transport`,
  `a_plain_password_is_accepted_under_rsa_or_plain`,
  `a_password_that_is_not_base64_is_rejected`,
  `the_policy_rejects_passwords_shorter_than_8_or_longer_than_128_characters`.
- `token.rs`: `generated_tokens_are_32_alphanumerics`,
  `token_parse_rejects_anything_but_32_alphanumerics`,
  `the_stored_hash_is_the_lowercase_hex_sha256_of_the_secret`.
- Permission matching tests belong to `003_TYPES`.
- `register.rs`: `the_message_placeholder_is_html_escaped`,
  `the_site_key_placeholder_is_html_escaped`.
- `limiter.rs` in `open-shen-bootstrap`: `the_limiter_admits_its_limit_per_address_per_window`,
  `the_limiter_forgets_attempts_older_than_the_window`,
  `ipv6_addresses_in_one_slash_64_share_the_limit`.
- `limiter.rs`: `an_address_is_refused_after_its_failure_limit_until_the_window_passes`,
  `an_account_is_refused_after_five_failures_in_fifteen_minutes`,
  `a_successful_login_clears_the_account_failures`,
  `ipv6_addresses_in_one_slash_64_share_a_counter`, `prune_drops_keys_outside_the_window`.
- `turnstile.rs`: `a_success_reply_passes`, `a_failure_reply_carries_the_error_codes`,
  `a_reply_that_is_not_json_is_unreachable`, `an_empty_or_oversized_token_is_missing`.
- `client_ip.rs` (in `open-shen-bootstrap`): `proxy_ranges_take_an_address_or_a_cidr_range`,
  `only_a_peer_inside_a_trusted_range_is_a_proxy`,
  `forwarding_headers_from_an_untrusted_peer_are_ignored`,
  `cloudflare_connecting_ip_wins_from_a_trusted_proxy`,
  `the_forwarded_hop_is_counted_from_the_right`, `forwarded_for_lines_are_read_as_one_list`,
  `a_short_or_unparsable_forwarded_list_falls_back_to_the_peer`,
  `cloudflare_connecting_ip_is_ignored_unless_switched_on`, `a_forwarded_hop_may_carry_a_port`,
  `a_non_utf8_hop_the_client_wrote_does_not_hide_the_counted_hop`,
  `an_ipv4_mapped_peer_reads_as_ipv4`.
- `settings.rs`: `setting_keys_accept_slash_separated_segments_only`,
  `a_value_that_is_not_json_or_over_16_kib_is_refused`.
- `standing.rs` also: `only_a_row_that_still_carries_a_ban_or_delete_shows_it`.
- `broker.rs`: `account_info_sends_no_ban_as_0_and_a_permanent_one_as_u64_max`,
  `account_info_sends_an_expired_ban_as_not_banned`, `a_hash_failure_answers_internal`,
  `changes_queued_when_the_listeners_end_are_published_with_their_committed_rows`,
  `the_shutdown_drain_gives_up_on_a_hub_that_went_away`.
- `config.rs`: `open_registration_without_turnstile_fails_to_load`,
  `the_turnstile_secret_is_read_from_secret_file_without_its_newline`,
  `a_missing_or_empty_turnstile_secret_file_fails_to_load`, `an_inline_turnstile_secret_is_refused`,
  `trusted_proxies_load_as_addresses_or_ranges_with_a_nonzero_count`.

Integration tests in `src/open-shen-sdk/tests/` (`accounts.rs`, `audit.rs`, `broker.rs`,
`register.rs`, `settings.rs`, `start.rs`) on in-memory SQLite and the in-process broker:

- `password_login_with_auto_create_off_rejects_an_unknown_account`
- `repeated_wrong_passwords_throttle_the_account_before_the_password_is_checked`
- `password_login_with_auto_create_on_creates_the_account_once`
- `two_concurrent_auto_creates_of_one_name_yield_one_account`
- `a_wrong_password_is_rejected_and_issues_no_token`
- `a_session_token_logs_in_until_it_expires`
- `session_owner_finds_the_account_of_a_live_session_token`
- `another_devices_combo_login_leaves_this_devices_combo_live`
- `a_combo_token_of_another_account_is_rejected`
- `verify_token_over_the_broker_returns_the_account_with_its_permissions`
- `verify_token_with_an_expired_combo_answers_token_error`
- `get_account_by_username_returns_the_same_account_as_by_id`
- `a_banned_account_logs_in_with_a_password_a_session_and_a_combo_login`
- `banning_keeps_the_session_and_combo_tokens`
- `a_ban_whose_end_has_passed_is_refused_and_leaves_the_standing_ban`
- `a_login_racing_a_delete_leaves_no_token_behind`
- `an_authkey_racing_a_ban_leaves_the_session_and_combo_but_no_authkey`
- `banning_and_deleting_revoke_authkeys`
- `a_banned_account_is_refused_at_verify_token_with_account_freeze`
- `a_bad_combo_answers_token_error_whatever_the_accounts_standing`
- `a_banned_accounts_combo_learns_the_ban_end_and_reason_and_a_guess_does_not`
- `banning_an_online_account_publishes_account_changed_with_banned`
- `a_deleted_account_is_refused_and_reactivation_restores_it`
- `password_logins_for_a_banned_account_succeed`,
  `granter_login_for_a_banned_account_returns_a_combo_token` (024's `tests/http.rs`)
- `the_purge_removes_accounts_past_the_grace_period`
- `an_issued_authkey_verifies_to_its_account_uid_and_region`
- `an_expired_authkey_answers_token_error`
- `registration_while_closed_answers_404`
- `registration_creates_an_account_with_the_default_permissions` (Turnstile replaced by a local
  stub server whose URL the test passes in)
- `registration_with_a_rejected_captcha_answers_400_and_creates_nothing`
- `registration_fails_closed_when_siteverify_is_unreachable`
- `setting_permissions_publishes_account_changed`
- `replace_permissions_changes_only_accounts_holding_the_old_set` (asked as game)
- `a_setting_put_is_listed_by_prefix_and_published_as_changed`
- `a_setting_change_carries_the_row_s_stamp_past_a_later_stamped_write`
- `an_empty_setting_value_deletes_it`
- `audit_entries_list_newest_first_with_the_filters_applied`
- `the_sweep_deletes_audit_rows_older_than_the_retention`
- `the_sweep_deletes_only_expired_tokens`
- `migration_0002_adds_its_columns_to_an_existing_database`
- `migration_0007_adds_the_setting_and_audit_tables`
- `load_config_rejects_a_region_named_global_or_listed_twice`
- `sdk_registers_with_the_node_of_each_configured_region` (fake nodes on the in-process broker)
- `a_second_changes_call_gets_none_and_leaves_the_first_receiver_fed`
- `get_account_without_a_key_answers_bad_request`
- `an_rpc_from_a_kind_outside_its_caller_column_is_refused_with_bad_request`
- `a_game_puts_only_its_own_region_s_clock_and_multi_lists_it`
- `create_account_answers_fail_with_the_reason_for_a_taken_name`
- `a_ban_whose_end_has_passed_answers_fail_with_its_reason`
- `a_setting_with_a_bad_key_or_value_answers_fail`
- `deleting_a_missing_setting_publishes_nothing`
- `a_store_failure_answers_internal_without_the_store_error`
- `a_bulk_replace_over_1024_accounts_publishes_every_change`
- `a_banned_account_is_refused_an_authkey_with_account_freeze`
- `an_audit_append_without_an_entry_answers_bad_request`
- `an_audit_entry_at_0_or_in_the_future_is_stamped_with_sdks_clock`
- `serving_ends_cleanly_once_shutdown_is_cancelled`
- `start_leaves_healthz_out_and_run_serves_it`
- `a_superseded_sdk_ends_once_its_listeners_have_stopped_and_leaves_shutdown_alone`

In-game checks live in `docs/CATALOGUE.md` (14, Platform) under the feature each proves:

- `src/accounts/mod.rs`: PLT-22, PLT-23, PLT-24, PLT-26, PLT-29, PLT-30, PLT-31, PLT-241, and
  ACC-7 and PLT-255 for a banned account's login.
- `src/http/register.rs`: PLT-27.
- `src/broker.rs`: PLT-34.

## References

- Cloudflare Turnstile documentation, server-side validation (`siteverify` form fields,
  `success` and `error-codes`, 2048-byte tokens, single use, published test keys).
- Starlight: `Source/Starlight.SDK/Services/AuthService.cs` (two-step session then combo token,
  Argon2, RSA password decrypt, auto-create race handling),
  `Source/Starlight.SDK/Database/Models/Account.cs`, `SdkConfig.cs` (`AllowAccountAutoCreate`,
  `SkipRsaDecryption`, `MinPasswordLength`).
- hk4e-api: `src/main/java/org/httpsrv/controllers/mdk/Shield.java` (password login, RSA,
  token issue), `src/main/java/org/httpsrv/database/entity/Account.java`, `Ticket.java`,
  `src/main/java/org/httpsrv/algorithms/RSA.java` (`DecryptPassword`, PKCS#1 v1.5).
- AstaPS: `src/main/java/emu/grasscutter/auth/MaPassportAuthenticator.java` (7.2 ma-passport
  login with RSA-encrypted account and password, auto-create),
  `src/main/java/emu/grasscutter/auth/DefaultAuthenticators.java` (`SessionKeyAuthenticator`:
  combo token issued only for a matching session key).
- Grasscutter: `src/main/java/emu/grasscutter/game/Account.java` (`hasPermission`,
  `permissionMatchesWildcard`, `-` denials, default permissions merged at check time).
- hk4e-sources (under `data/jenkins/jenkins_hk4e/workspace/hk4e_3.4_dev/`):
  `gateserver/src/service/account_sdk_mgr.cpp` (the gate asks the account service to
  check a combo token before forwarding `GetPlayerTokenReq`; the broker verify replaces it).

## Tasks

- [x] `0002_accounts.sql` and `0007_sdk_settings_audit.sql` for both backends and their `014`
  ledger rows, `TokenKind` and store additions, with both migration tests.
- [x] `name.rs`, `token.rs`, `password.rs`: tests with `todo!()` bodies, watch them fail,
  implement; add the test RSA key fixture.
- [x] `config.rs` and `load_config` validation; one `Presence` per `sdk.regions` entry in
  `start`.
- [x] `standing.rs`, `authkey.rs` and `limiter.rs`: unit tests first, then implementation.
- [x] `accounts/mod.rs`: write the integration tests above that need neither the broker nor the
  audit table, then `Accounts`, including ban, delete, reactivate and the authkey.
- [x] `settings.rs` and `audit.rs`: key and value tests first, then the broker tests.
- [x] `sweep.rs` with its tests (token sweep, purge, audit retention, limiter pruning), through
  `Accounts::sweep(now)` at explicit times rather than on paused time (11-16-2026 entry).
- [x] `proto/sdk.proto` in `open-shen-transport`, its lock file entries (010), the catalogue
  constants for the `G.sdk.*` lines, `broker.rs` with the broker integration tests.
- [x] `http/turnstile.rs`: `read_siteverify` tests first, then `verify`.
- [x] `http/register.rs` and `static/register.html`; limiter and captcha tests first.
- [x] Create `src/open-shen-sdk/INDEX.md` with the in-game checks above.
- [x] `http/client_ip.rs` and the `trusted_proxies` keys, tests first; `register.rs` reads it.
- [x] Turnstile `secret_file` in place of `secret` and `secret_env`, config tests first.
- [x] A ban with a passed end is refused (`BanEndPassed`); ban and delete revoke authkeys;
  integration tests first.
- [x] `health()` with `GET /healthz`.
- [x] `trust_cf_connecting_ip` and forwarded hops with a port, tests first; `client_ip` is
  `pub(crate)`.
- [x] Token inserts re-check standing; ban and delete send their change even when revoking fails;
  race test first.
- [x] `client_ip` and the `[sdk.http]` struct moved to `open-shen-bootstrap` as `HttpConfig`,
  the registration limiter as `AddressLimiter` (025's question 4).
- [x] `run` merges `health()`; `start` leaves it out (with `start`).
- [x] Caller kind check on every `G.sdk.*` rpc (human answer); integration test first.
- [x] `verify_combo` answers a revoked token with the account's ban or delete (superseded by the
  023#ban-vs-login item below, which removed it); game may set and replace permissions (both
  assumed, recommended); tests first.
- [x] A ban refuses at the gate, not at login (human answer 023#ban-vs-login): logins check only
  a delete, `ban` revokes only authkeys, `combo_refusal` and `BannedUnproven` removed; tests first.
- [x] Setting stamps (open question 2's follow-up): `Setting.updated_at_ms` from the stored row,
  a delete keeps an empty-value row, receivers drop an older notify; store, sdk and receiver tests
  first.

## Open questions

- How many `G.sdk.*` rpcs may sdk answer at once? Built: `MAX_IN_FLIGHT` (32) for
  `G.sdk.token.verify` and another 32 shared by every other rpc, so writes waiting on a lock cannot
  starve logins. Past the bound a request waits in its subscription buffer
  (`subscription_capacity` under `[broker]`, 4096 by default), which drops what overflows, and that
  caller times out; a request that waited past its caller's timeout still runs, since the broker
  context carries no deadline. Recommended: keep the constants. Alternative: an
  `sdk.max_requests_in_flight` key, or the database pool size, which 014 does not expose.
  Answered (human, 11-28-2026): "Config key". `[sdk] max_requests_in_flight` (32 by default, 0
  refused at load) replaces `MAX_IN_FLIGHT`: `broker::serve` takes it and sizes both pools,
  `G.sdk.token.verify`'s and the one every other rpc shares, from it.
- With several sdk instances, account and setting notifies are ordered per instance only, so a
  receiver can see an older notify after a newer one. `Setting.updated_at_ms` exists but is each
  instance's own clock; `AccountInfo` has no version. Recommended: add an `updated_at_ms` (or a
  version the store bumps) to `AccountInfo` and have 025, 027, 031 and 034 drop a notify older
  than what they hold. Alternative: document that sdk runs as a single instance.
  Answered (human, 11-28-2026): "Add updated_at/version to AccountInfo (recommended)". Built as
  `updated_at_ms` from the row's `updated_at` (Broker operations, above). Follow-up for settings,
  answered (coordinator, 11-28-2026): "yes", order setting notifies by a row-derived stamp the same
  way. Built: `Setting.updated_at_ms` is the stored row's stamp, which never moves back, and 025
  and 011's `follow_clock` drop an older notify (Runtime settings, above).

## Progress

- [11-16-2026] (11:27:18) M1 slice, broker-independent part. Built `name.rs`, `token.rs`,
  `password.rs` (with `tests/fixtures/keys/password.der`), `standing.rs`, `authkey.rs`,
  `limiter.rs`, `config.rs` with `load_config`, `accounts/mod.rs`, `sweep.rs`, `settings.rs`,
  `http/turnstile.rs`, `http/register.rs` with `static/register.html`, `broker::retcode` and
  `INDEX.md` with the in-game checks. Every listed unit and integration test that does not need
  the broker was seen failing on `todo!()` first, except the two migration tests: 014 had
  already shipped `0002`, `0007`, `TokenKind::Authkey` and the store additions, so those pass on
  arrival. Gate passed for this slice; the gate task stays open until the broker tasks land.
- Deviations: `PasswordError::NoKey` (an encrypted password while no key is loaded, possible
  under `rsa_or_plain`); `TokenTtl` carries `authkey`; `issue_authkey` returns
  `(Authkey, UnixMillis)`, since an authkey is not a 32-character `TokenSecret`; `Authkey` keeps
  its parsed region and uid; `Accounts` holds `Arc<Store>` (`Store` is not `Clone`), built with
  `Accounts::new(store, &config, key)`, changes read from `Accounts::changes`; `SettingError`
  is `NotJson`, `TooLarge`, `Store`; `load_password_key` takes `password.pem` or `password.der`
  and refuses both. `http/register.rs` has its own `Register` state and `router()` until 024's
  `SdkState` exists, and holds `client_ip`.
- Test changes: the sweep is tested through `Accounts::sweep(now)` with explicit times; a
  paused-clock test of `run_sweep` was dropped because tokio's auto-advance fires sqlx's pool
  acquire timeout (`PoolTimedOut`).
  `a_banned_account_is_refused_at_verify_token_with_account_freeze` bans through the store,
  since `Accounts::ban` revokes the combo token first and verify then answers `TOKEN_ERROR`.
  Without a broker, `banning_an_account_sends_account_changed_with_banned`,
  `setting_permissions_sends_account_changed` and `a_setting_put_is_listed_by_prefix` check the
  `changes()` channel or the store instead of a publish.
- Not built: `start`, `run`, `SdkError` and one `Presence` per region (028's `Presence`, 011's
  `Broker`, 022's `run`); `proto/sdk.proto`, its lock lines, the `G.sdk.*` catalogue constants and
  the rpc handlers (011's `Broker` and `catalogue.rs` are not on this branch);
  `verify_token_over_the_broker_returns_the_account_with_its_permissions` and
  `sdk_registers_with_the_node_of_each_configured_region`; `audit.rs`, its tests and the sweep's
  audit retention (the roadmap puts the audit table in M6 with 035).
- Found: bootstrap's `serve_http` serves the router without `ConnectInfo`, so
  `/account/register` (and 024's client address) needs it served through
  `into_make_service_with_connect_info::<SocketAddr>`. `create_account` leaves
  `password_changed_at` at 0; this plan does not say whether a new account sets it.
- [11-16-2026] (11:44:39) Review fixes. `set_permissions` and `set_country` now write one column
  each through 014's new `set_account_permissions` and `set_account_country`, so they cannot
  undo each other. Logins reserve their limiter slot (`LoginLimiter::reserve`, a `Reserved`
  guard) before the password check, so parallel guesses no longer outrun the limits;
  `LoginLimiter::new` takes `NonZeroU32`. Throttled-login `info!` lines use the power-of-two gate
  from `rust.md`. A repeat `delete` keeps the first grace and sends nothing; `reactivate` past
  `purge_after` is `UnknownAccount` even before the sweep. `/account/register` 404s whenever
  `sdk.registration` is closed, Turnstile or not. `RegisterLimiter` counts IPv6 per /64, like
  the login limiter. `TurnstileConfig`'s `Debug` hides the secret. `run_sweep` sweeps at start,
  then hourly. Rejected: counting malformed registration POSTs (axum's `Form` rejects them before
  any siteverify or Argon2 work), and the `expect`s in `Accounts::new` (config invariants
  `load_config` checks, now named in its doc). Gate passed.
- [11-16-2026] (12:07:10) Cross-branch critique. `create` now refuses an email that is another
  account's username (`EmailTaken`) and an `@` username that is another account's email
  (`UsernameTaken`), since `find` tries an `@` identifier as an email first and a registrant could
  otherwise shadow an email-shaped username; the check runs before the insert, so two concurrent
  creates can still race past it. `trust_forwarded_for`'s doc now says the proxy must replace the
  header. Rejected: switching `client_ip` to the last hop (this plan, 024 and 025 all say first
  hop, and 038's Caddy replaces the header) and moving the Turnstile secret to a file (this plan
  allows it inline); both are open questions. No action for the shared `Cargo.toml` and
  `Cargo.lock` merge, which the critique found clean. Gate passed.
- [11-16-2026] (12:29:01) From 011's agent, on the human's answer to the reply-error conflict:
  `CreateAccountRsp` gains `string reason = 3` and the failure mapping puts the `FAIL` text there,
  never in the envelope error. No sdk code built those replies yet, so no code changed.
- [11-17-2026] (16:13:09) Human answers on the client IP, the Turnstile secret, the email-shaped
  name rule, past bans and revocation, and 011's global ping. Built `http/client_ip.rs`
  (`ProxyRange`, `client_ip`) with `sdk.http.trusted_proxies` and `trusted_proxy_count` in place
  of `trust_forwarded_for`; `[sdk.turnstile] secret_file` in place of `secret` and `secret_env`;
  `ban` with a passed end runs `unban`; ban and delete also revoke authkeys; `http::health()` with
  `GET /healthz`. Every new test was seen failing on `todo!()` or on the old code first, except
  `an_inline_turnstile_secret_is_refused`, which `deny_unknown_fields` passes as soon as the keys
  leave the struct. The database unique key was already built by 014 (`0009_account_name.sql`),
  so nothing changed for it. Deviation: the resolved address is IPv4 when the peer or the hop is
  an IPv4-mapped IPv6 address, so sdk listening on `[::]` keeps IPv4 clients apart in the /64
  limiters. Not built: `start` (still the `Presence` task), so `health()` is merged nowhere yet.
  Gate passed.
- [11-17-2026] (16:17:31) Review fixes. `X-Forwarded-For` hops are split as bytes and only the
  counted one is decoded, so a non-UTF-8 hop a client wrote behind an appending proxy no longer
  makes sdk fall back to the proxy's address (test seen failing first). The secret trim matches the hub's:
  one `\n`, then one `\r`. `an_inline_turnstile_secret_is_refused` now carries a valid
  `secret_file`, so it fails if `secret` returns, and checks the error never shows the secret.
  `ProxyRange::contains` is `pub(crate)`; unused `Display` and equality derives dropped; `ban`
  documents that a passed end unbans. The Client address section now says Caddy without
  Cloudflare must strip `CF-Connecting-IP`, and names the counted model's limit. Gate passed.
- [11-17-2026] (19:30:52) Second review fixes and human answers. `CF-Connecting-IP` is believed
  only with `sdk.http.trust_cf_connecting_ip` (default off, human); a forwarded hop may carry a
  port; `client_ip` is `pub(crate)`. A ban whose end has passed is now refused with
  `BanEndPassed` and leaves any standing ban (human), replacing the unban. Every token insert
  re-checks standing and revokes on a ban that landed meanwhile; the race test
  `a_login_racing_a_ban_leaves_no_token_behind` saw a token survive the ban before the fix (the
  login reads its row before Argon2). `ban` and `delete` send their change even when revoking
  fails (no test: the store has no failure hook). 022's `serve_http` now serves with connect
  info, so registration no longer answers 500 under it. Design: only one `/healthz` in the
  all-in-one (dispatch's); sdk's `run` mounts `health()`. The secret file comment names the `\r`
  trim. 035 still has to map ban's `FAIL` to `InvalidArgument` and read `AccountRsp.reason`. Not
  ticked: the plan's full gate task, which stays open until the broker tasks land (progress of
  11-16-2026). Gate passed on this branch.
- [11-17-2026] (20:37:31) From 025's branch, on the human's answer to 025's question 4: one client
  address helper and one config shape for sdk and dispatch. `http/client_ip.rs` moved to
  `open-shen-bootstrap/src/client_ip.rs`, where `serve_http` lives; `SdkHttpConfig` became
  bootstrap's `HttpConfig` (same keys, still `[sdk.http]`), gaining `trusts` for dispatch's
  forwarded origin. `RegisterLimiter` and `per_host` moved to `open-shen-bootstrap/src/limiter.rs`
  as `AddressLimiter` (limit and window given, time as `now_ms`), which dispatch reuses; the
  login limiter now takes `per_host` from there. No behaviour change in sdk; its tests moved with
  the code.
- [11-17-2026] (21:33:46) From 025's fix round: `SdkConfig`'s note of 024's keys names
  `pack_path`; an empty code block after the client address helper is gone. Bootstrap's
  `AddressLimiter` now remembers at most 65,536 attempts (the oldest forgotten first);
  registration's 5 an hour is unchanged below that.
- [11-18-2026] (01:23:43) Broker slice. Built `proto/sdk.proto` in `open-shen-transport` with its
  blessed lock entries, `catalogue::sdk` (every `G.sdk.*` line of 011's table, pinned by
  `sdk_subjects_match_the_catalogue_table_in_the_global_scope`), `audit.rs`, `broker.rs` serving
  every rpc and both change topics, `start` (store, listeners, sweep, one `Presence` per
  `sdk.regions` entry, the registration router), `run` (`start` plus `health()`) and `main`.
  The broker, audit, start and config tests were seen failing on `todo!()` first; 011's sdk
  `/healthz` task is ticked there.
- Deviations: `broker::serve(&Broker, Sdk, shutdown)` returns its listener tasks, `Sdk` holding
  `Accounts`, `Settings` and `Audit`; each request runs on its own task. `Audit` is
  `new(store, audit_keep_days)`, `append(&AuditRow)`, `list(AuditFilter)` (clamps the limit) and
  `sweep(now)`; `run_sweep` takes the `Audit` too. `load_config` needs `[broker]` (every server
  has one) for `heartbeat_interval` and keeps `[crypto] keys_dir`; `start` loads the password key
  again, and under `rsa_or_plain` a missing key only leaves RSA logins refused. `VerifyTokenRsp`
  also answers `ACCOUNT_FREEZE` (the mapping table already said so). `GetAccountReq` without a
  key answers `ACCOUNT_NOT_EXIST`. `AccountInfo` carries the stored ban columns, so an expired
  ban still shows its end. Sdk registers with node without endpoints and with the default load.
  A `Superseded` presence ends `run` with `SdkError::Superseded`.
- Not built: a paused-clock test of `run_sweep`, for the reason in the 11-16-2026 entry (sqlx's
  acquire timeout fires under auto-advance), so the sweep task stays open; the open question's
  test; caller kind checks on the rpcs, which 011's table lists but this plan does not ask for.
- [11-18-2026] (01:46:01) Review fixes. Account changes go through an unbounded `mpsc` taken by
  `Accounts::changes` (a later call takes them over) in place of the 1024-slot `broadcast`, so a
  replace over 1024 accounts publishes every change
  (`a_bulk_replace_over_1024_accounts_publishes_every_change` saw the publisher lag first). `serve`
  returns a future that publishes until every listener has ended, then drains what their last rpcs
  queued, and publishes each account as read at publish time, so the last notify carries the
  committed row; a listener ending before shutdown cancels `shutdown` and ends it with
  `ListenerEnded`. A superseded presence cancels `shutdown` before returning, so `serve_http` drains
  the listeners instead of aborting them; `run` hands `start` a child token. At most 32 rpcs run at
  once (open question). Setting puts hold one lock from commit to publish; a delete of a missing key
  publishes nothing (`Settings::delete` returns whether a row went). `AccountInfo` sends an expired
  ban as 0 with no reason. `GetAccountReq` without a key and `AppendAuditReq` without an entry
  answer `BAD_REQUEST`; an audit `at_ms` of 0 or in the future is stamped now. `AccountError::Hash`
  is internal, and an internal failure answers `sdk internal error` with the detail only logged.
  `[broker] heartbeat_interval_ms = 0` fails to load. A missing password key under `rsa_or_plain`
  warns. Tests seen failing first, on the old code or `todo!()`: the bulk replace, the drain and
  re-read unit test, no-key and no-entry bad requests, the audit stamp, the missing-setting delete,
  the internal text, the expired ban, the hash retcode, the zero heartbeat and the superseded drain.
  `a_banned_account_is_refused_an_authkey_with_account_freeze` covers `ACCOUNT_FREEZE` over the
  broker without the open question's path and passed on arrival. The settings ordering lock, the
  in-flight bound and the early listener end have no test (neither interleaving nor a closed
  `Service` can be forced from a test). The audit retention sweep test lives in `tests/audit.rs`.
  Full gate run on the whole workspace: fmt, clippy and test passed.
- [11-18-2026] (02:12:56) Second review fixes. `Accounts::changes` returns `Option`: the first
  call gets the receiver, a later one `None` (`serve` expects a fresh `Accounts`). The publisher no
  longer re-reads an account at publish time: every account write that publishes, plus unban and
  reactivate, holds one per-instance write lock from the write to its queued change, so the queue
  is this instance's commit order and the queued row is sent as is; `standing::still_shows` drops
  a `BANNED` or `DELETED` whose row no longer carries it (another instance undid it first). This
  replaces the 01:46:01 entry's re-read, whose "last notify carries the committed row" held only
  within one instance (open question on cross-instance order). The supervisor polls the listeners
  first, so a change queued as the last listener ends goes through the drain, and the drain gives
  up after 5 s (`DRAIN_FOR`), logging how many changes it dropped, since a hub that went away never
  takes them. `G.sdk.token.verify` has its own 32 permits. A setting put reads its clock once it
  holds the setting lock. `start` cancels a child of the caller's token and hands back one
  background task that ends once every sdk task has, so a superseded presence or an early
  listener end stops sdk alone and still drains it; `run` passes its token through. Tests seen
  failing first: the second `changes` call (`todo!()`), the queued-row unit test (the re-read sent
  `command.*` and a cleared ban), `still_shows` (`todo!()`), the hub drain (hung until the test's
  timeout) and the superseded start test (the caller's token was cancelled). The drain test now
  waits with a timeout and failed with the drain removed. No test for the separate verify permits
  or the put clock: neither interleaving can be forced from a test. Full gate run on the whole
  workspace: fmt, clippy and test passed.
- Known limits, outside this crate: bootstrap's `serve_http` drains its background tasks only when
  its own token is cancelled, so an axum serve error, or a background error or panic in another
  service, still aborts sdk's tasks without the drain; `[broker] heartbeat_interval_ms = 0` is
  refused by sdk's `load_config`, but the check belongs in transport's `BrokerConfig`. Not built:
  dropping a request whose caller already timed out, since the broker context has no deadline.
- [11-18-2026] (14:15:54) From 024's build: `AccountError::Banned` carries the ban `reason`
  beside `until`, so the sdk login answers can show it; `Accounts` gained the crate-only
  `has_password_key` and `reveal` for ma-passport's encrypted `account` field, and `start` builds
  one `reqwest::Client` shared by Turnstile and 024's GeoIP lookup.
- [11-18-2026] (17:06:29) Human answer on caller kinds applied: every `G.sdk.*` rpc refuses a
  kind outside 011's caller column with `FailStatus::BadRequest` and `"<kind> may not call
  <operation>"`, as dbgate does (Broker operations), so the earlier "not built" caller kind
  checks are built and the open question is gone. `Listeners::add` takes the operation name and
  its kinds. The broker tests now ask as the kind each rpc allows (gate, game, dispatch or admin)
  in place of one gate client. `an_rpc_from_a_kind_outside_its_caller_column_is_refused_with_bad_request`
  was seen failing first (a game's ban went through). One new in-game check on `src/broker.rs`.
  Full gate run on the whole workspace: fmt, clippy and test passed.
- [11-18-2026] (17:21:18) Review fix: 011's caller column gives `account.set_permissions` and
  `account.replace_permissions` to admin alone, while 034 and 035 send them from the game, so the
  conflict is a new open question; the listeners keep admin alone until it is answered.
- [11-18-2026] (17:42:21) Two assumed, recommended answers built on `feat/sdk-ban-standing`.
  027#account-ban-21: `verify_combo` turns a rejected combo lookup into the requested account's
  standing (`Accounts::combo_refusal`), `Banned` or `Deleted`, else `TokenRejected`; a token of
  another account skips the lookup. This also settles the open question on
  `a_banned_account_is_refused_at_verify_token_with_account_freeze`: the store-written ban stays
  as the race case and `a_revoked_combo_of_a_banned_or_deleted_account_answers_its_standing`
  goes through `Accounts::ban` and `delete`. 023#permissions-from-game:
  `account.set_permissions` and `account.replace_permissions` listen with `GAME_OR_ADMIN`; their
  broker tests ask as game. Seen failing first: the new accounts test and four broker tests
  (`ACCOUNT_FREEZE` and `ACCOUNT_NOT_EXIST` after a ban and delete, game refused on both
  permission rpcs). One new in-game check on `src/accounts/mod.rs`, unticked.
- [11-18-2026] (18:17:57) From human answer 027#ban-details: `VerifyTokenRsp` gains
  `banned_until_ms` (`u64::MAX` permanent) and `ban_reason`, filled from `AccountError::Banned`
  on an `ACCOUNT_FREEZE` reply, for the gate's 21. Built on `feat/gate-ban-details`. Test:
  `a_banned_accounts_token_check_carries_the_ban_end_and_reason`, and the online ban broker test
  checks the permanent end. The door screen ban in-game check now expects the end date and reason
  on the prompt, unticked.
- [11-18-2026] (18:34:18) Review fix on `feat/gate-ban-details`: a revoked, missing or expired
  combo of a banned account now answers `AccountError::BannedUnproven` (`ACCOUNT_FREEZE` with no
  end or reason), so a tokenless caller no longer reads any account's ban end and reason; only a
  live combo gets `Banned` with both. The test is renamed
  `only_a_live_combo_of_a_banned_account_learns_the_ban_end_and_reason` and sets the ban past
  `Accounts::ban`; the online ban broker test expects a bare `ACCOUNT_FREEZE` for the revoked
  combo. New open question on keeping revoked combo rows. The door screen ban in-game check now
  expects no end date or reason, unticked. The `AccountError` listing, the failure mapping table
  and the `VerifyTokenRsp` field comments now name `BannedUnproven` (second review fix).
- [11-18-2026] (19:02:51) Human answer 023#ban-vs-login built on `feat/sdk-ban-at-connect`. An
  account ban no longer refuses sdk login: `login_password`, `login_session` and `issue_combo`
  refuse only a deleted account (`check_not_deleted`), and `ban` revokes only authkeys, so the combo
  token reaches the gate and `verify_combo` answers it `Banned` with the end and reason (21 at the
  gate). Removed `combo_refusal` and `BannedUnproven`: they existed only because the ban revoked the
  combo; a deleted account's revoked combo now answers `TOKEN_ERROR`, which the gate answers 12 as
  it did `ACCOUNT_NOT_EXIST`. Kept: the delete's full revoke and login refusal (as 014 and 035
  describe it), the authkey refusal and revoke on a ban (agent: the earlier human revoke rule,
  narrowed to what a ban still refuses), the token insert re-check, now per token kind, and the
  `BANNED` kick. Permanent bans stay `BAN_PERMANENT` (agent, 027#permanent-ban-time). The open
  question on revoked combo rows is answered by it and removed. Tests:
  `a_banned_account_logs_in_with_a_password_a_session_and_a_combo_login`,
  `banning_keeps_the_session_and_combo_tokens`, `a_login_racing_a_delete_leaves_no_token_behind`,
  `an_authkey_racing_a_ban_leaves_no_authkey_behind`,
  `a_bad_combo_answers_token_error_whatever_the_accounts_standing`,
  `a_banned_accounts_combo_learns_the_ban_end_and_reason_and_a_guess_does_not`,
  `password_logins_for_a_banned_account_succeed`,
  `granter_login_for_a_banned_account_returns_a_combo_token`; the online ban broker test expects the
  end and reason. The new tests failed on the old code; the authkey race test passed on it, since
  the authkey re-check is unchanged in effect. 024's mapping table and test names still name
  `BannedUnproven` and the -201 login answers, which no login reaches now (024's owner). Ban in-game
  checks reworded, unticked; not run.
- [11-18-2026] (19:16:54) Review fixes on `feat/sdk-ban-at-connect`: the authkey race test is
  renamed `an_authkey_racing_a_ban_leaves_the_session_and_combo_but_no_authkey`; it now holds a
  session and a combo, and fails when the authkey refusal revokes every token kind. Plan 027's
  dependency line and this plan say a deleted account's revoked combo answers `TOKEN_ERROR`; the
  old revoked-token task is marked superseded. Plan 031's in-world ban check expects the gate's
  black-uid prompt. Plan 040 lists the empty vision overlay with the bad rows in its open
  question. The sdk index sort commit is reverted (another agent's entry).
- [11-23-2026] (12:37:42) Design on `feat/game-admin-clock-and-gm-commands`: `setting.list` also
  answers game and `setting.put` game too, for the `clock/<region>` key family (034's `time`, 035's
  router in the game, 030's follower). A game could already set any account's permissions, so
  this widens nothing an attacker on the broker lacks (agent).
- [11-23-2026] (13:09:19) Built on `feat/game-admin-clock-and-gm-commands`: the game's
  `setting.list` and `setting.put` grants in `broker.rs`; gate green.
- [11-23-2026] (16:12:55) Integration R review fix on `fix/game-integration-r-review`: a game's `setting.put` is
  limited to `clock/<its region>` (`may_put`, checked with the caller column), and multi may call
  `setting.list` for the region clock (036). Test in `tests/broker.rs`; failed first and passed the
  gate.
- [11-28-2026] (09:08:20) Coverage sweep of the 14 open items against main
  (`docs/plan-sweep-046-042-026-023-058-053-044`). No GAP, so no code changed.
  - STALE, the 12 `**In-game:**` items of the Tests list: copies of the checks `docs/CATALOGUE.md`
    holds under PLT-22 to PLT-34, PLT-241, PLT-255 and ACC-7, where their state lives (none was
    run in this task). The list now names the catalogue features per file.
  - DONE, `sweep.rs`: `src/open-shen-sdk/src/accounts/sweep.rs`, tests
    `the_sweep_deletes_only_expired_tokens`, `the_purge_removes_accounts_past_the_grace_period`,
    `the_sweep_prunes_the_login_limiter` (`tests/accounts.rs`) and
    `the_sweep_deletes_audit_rows_older_than_the_retention` (`tests/audit.rs`). The paused-time
    wording is dropped: tokio's auto-advance fires sqlx's acquire timeout, so `run_sweep` stays
    untested wiring.
  - STALE, removed: the plan-wide "Full gate" task; every change merged to main runs the gate
    (AGENTS.md), so it marks nothing left to build.
- [12-04-2026] (10:10:00) A-22 on `fix/sdk-relogin-token`: a client kicked by another device's
  login, back at the title, was refused `GetPlayerTokenReq` with 12 until a restart. The gate
  sends the client's `account_token`, the combo token, to `verify_combo`; `issue_combo` deleted
  every combo of the account, so the other device's own granter login at the title revoked the
  kicked client's fresh one, which that client keeps presenting. `issue_combo` no longer deletes:
  each combo lives its TTL, a ban, delete or expiry still refuses it (`TOKEN_ERROR`, 12 at the
  gate), and the game's relogin kick keeps one live session. Test
  `another_devices_combo_login_leaves_this_devices_combo_live` replaces
  `issuing_a_combo_token_revokes_the_previous_one`.
