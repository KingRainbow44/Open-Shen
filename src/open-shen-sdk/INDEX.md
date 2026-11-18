# Index of `open-shen-sdk/`

The sdk server: accounts, password logins, session, combo and authkey tokens, runtime settings
and the registration page.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/accounts/authkey.rs`: `Authkey` (`<region>.<uid>.<32 alphanumerics>`), `AuthkeyOwner`.
- `src/accounts/limiter.rs`: `LoginLimiter`, `LimitKey` and the `Reserved` guard, failed logins
  per account and per address (IPv6 per /64) over the 15-minute `LOGIN_WINDOW`; `per_host`.
- `src/accounts/mod.rs`: `Accounts` (password, session and combo logins, auto-create, create,
  permissions, bans, delete and reactivate, authkeys), `AccountError`, `AccountChange`.
  - [ ] **In-game:** with `sdk.auto_create = true`, log in from the 7.2 client with a new name
    and password; the client passes the login screen, and the sdk log shows
    `auto-created account`.
  - [ ] **In-game:** with `sdk.auto_create = false`, log in with a name that does not exist; the
    client shows a wrong account or password message and stays on the login screen.
  - [ ] **In-game:** log in once, quit, start the client again; it logs in without asking for the
    password (cached session token accepted).
  - [ ] **In-game:** after entering the world, disconnect the network for a minute and
    reconnect; the client reconnects without returning to the login screen (the combo token is
    reused).
  - [ ] **In-game:** enter a wrong password six times in a row on the client's login screen; the
    sixth attempt shows the too-many-attempts message, and the right password is refused until
    15 minutes have passed.
  - [ ] **In-game:** grant an account `command.*` through the admin CLI while it is in the world,
    then send a permission-gated chat command; it runs without a relog.
  - [ ] **In-game:** ban an account through the admin CLI, then log in with it; the client shows
    the account frozen message and stays on the login screen.
  - [ ] **In-game:** ban an account through the admin CLI while it is in the world; the client is
    disconnected within a second and cannot log in again.
  - [ ] **In-game:** delete an account through the admin CLI, try to log in (refused), reactivate
    it and log in; the avatar spawns where it stood.
- `src/accounts/name.rs`: `Username` and `Email` parsing, lowercased, `NameError`.
- `src/accounts/password.rs`: `ClientPassword`, `reveal` (RSA PKCS#1 v1.5 under the password key
  or plain, per `sdk.password_transport`), `PasswordPolicy` (8 to 128 characters).
- `src/accounts/standing.rs`: `BanUntil`, `Standing` and `standing`, the ban and delete check;
  `still_shows`, whether a row still carries a queued change.
- `src/accounts/sweep.rs`: `Accounts::sweep` (expired tokens, purge, limiter pruning) and the
  `run_sweep` task (accounts and the audit retention, at start, then hourly).
- `src/accounts/token.rs`: `TokenSecret` (32 alphanumerics from the OS RNG), `TokenHash` (the
  stored SHA-256), `TokenTtl`, `IssuedToken`.
- `src/audit.rs`: `Audit` over the `admin_audit` table: append, list (newest first, limit clamped
  to 1000) and the `audit_keep_days` retention sweep.
- `src/broker.rs`: `serve`, every `G.sdk.*` rpc over `Sdk` (accounts, settings, audit; token
  verifies and the rest each at most 32 at once), the `G.sdk.account.changed` and
  `G.sdk.setting.changed` publishes (drained for up to 5 s at shutdown), `ListenerEnded`, `retcode`
  and `AccountInfo`.
- `src/config.rs`: `[sdk]` (`SdkConfig`, `TurnstileConfig` and its `secret_file`, `[sdk.http]`
  as bootstrap's `HttpConfig`), `load_config` and its checks (it also takes `[crypto] keys_dir`
  and `[broker] heartbeat_interval_ms`), `load_password_key`.
- `src/http/mod.rs`: `health`, the `GET /healthz` router.
- `src/http/register.rs`: `GET` and `POST /account/register` (`Register`), 5 attempts per address
  (IPv6 per /64) per hour through bootstrap's `AddressLimiter`.
  - [ ] **In-game:** with `sdk.registration = "open"` and real Turnstile keys, create an account
    on `/account/register` in a browser after the Turnstile widget passes, then log in with it
    from the client; the avatar spawns.
- `src/http/turnstile.rs`: `Turnstile` siteverify client, `TurnstileError`, `read_siteverify`.
- `src/lib.rs`: `SdkError`, `start` (store, broker listeners, sweep, one node `Presence` per
  `sdk.regions` entry, the registration router; a failing task stops only these) and `run`
  (`start` plus `health()`).
- `src/main.rs`: The binary entry point, bootstrap's `main` over `load_config` and `run`.
- `src/settings.rs`: `SettingKey`, `Settings` over the `setting` table (JSON values, 16 KiB).
- `static/register.html`: The registration form, with `{{message}}` and `{{turnstile_site_key}}`
  placeholders; Turnstile's widget is its only script.
- `tests/accounts.rs`: `Accounts` on in-memory SQLite, the sweep, and the `0002` and `0007`
  migrations applied to an older database file.
- `tests/audit.rs`: `Audit` retention on in-memory SQLite.
- `tests/broker.rs`: Every `G.sdk.*` rpc and both change topics on the in-process broker.
- `tests/fixtures/keys/password.der`: Test-only 2048-bit key from `openssl genpkey` (PKCS#8 DER).
- `tests/fixtures/turnstile.secret`: Test-only Turnstile secret file, with its trailing newline.
- `tests/register.rs`: The registration routes against a local siteverify stand-in.
- `tests/settings.rs`: `Settings` put, list by prefix and delete.
- `tests/start.rs`: `start` registering with each region's node, a superseded presence stopping
  it, `/healthz` only under `run`.
