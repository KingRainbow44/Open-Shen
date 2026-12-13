# Human - SDK frontend API

The task as the workflow handed it over, with this machine's absolute paths cut to repository
paths:

> Repository: Open Shen Rust game server; the SDK server is src/open-shen-sdk (read its INDEX.md
> and docs/agents/023_SDK_ACCOUNTS.md, 024_SDK_ENDPOINTS.md, 035_ADMIN.md). Shared worktree for
> this whole job: .claude/worktrees/sdk-frontend on branch feat/sdk-frontend-api. Several agents
> may work there at once on DIFFERENT files: only edit files your package owns, stage by name
> (never git add -A), retry on index.lock.
>
> Human decisions (final, do not revisit):
>
> - Callers: public endpoints the user's browser calls (CORS allowlist from config, captcha on
>   register using the existing Turnstile support, rate limits per address like the existing
>   limiters) plus privileged endpoints the frontend's own server calls with an operator API key.
> - API keys: BOTH a config key file (like the Turnstile secret_file) AND keys managed through the
>   existing admin API and CLI (stored hashed, named, listable, revocable without restart).
> - Password reset, email verification and email change: the SDK issues short-lived single-use
>   tokens to the API-key caller; the frontend emails them with its own provider; the user redeems
>   them through public endpoints. No SMTP or mail sending in the server.
> - Email verification: operator config switch, off by default; when on, an unverified account
>   cannot log into the game (with a distinct error code).
> - Social login: the frontend runs OAuth with any provider; the SDK links (provider, subject) to
>   an account via an API-key call; an unknown identity ALWAYS auto-creates a new passwordless
>   account; returns a web session (and whatever the frontend needs). Users can list and unlink
>   identities (never unlink the last way to sign in).
> - Website sign-in: separate revocable SDK web session tokens (not the game's session/combo
>   tokens); stored hashed like existing tokens.
> - Errors: every error has a stable snake_case string code, a fitting HTTP status, the matching
>   game retcode where one exists, an English message, and structured details (e.g.
>   retry_after_secs, ban end). All endpoints, schemas and error codes are listed in a published
>   OpenAPI 3.1 spec checked into the repo; a test keeps code and spec in sync.
> - Scope: register, login, logout; password change and reset; email verify and change; account
>   status (ban/deletion state), delete request and reactivate; list/unlink social identities; API
>   key management (admin API + CLI).
> - Built-in registration page stays the default; a frontend_url setting makes the client's
>   register link and the built-in register routes redirect to the custom frontend.
> - Served on the existing SDK HTTP listener under /api/v1; game-client routes unchanged.
>
> You design the frontend API and lay the shared foundation so that several builders can then
> work in parallel without touching the same files.
>
> 1. Create the worktree and its submodules.
> 2. Write docs/agents/094_SDK_FRONTEND_API.md: auth model (API key header, web session
>    header/cookie guidance, CORS), every endpoint (method, path under /api/v1, caller: public /
>    session / api-key), token kinds and lifetimes, storage changes, the full error code catalog
>    (code, HTTP status, game retcode if any, message, details), config keys, and how the OpenAPI
>    spec is kept in sync. Include which parts get unit/integration tests and which need an
>    in-game check (the game login refusal for unverified email, the client register-link
>    redirect).
> 3. Foundation, committed: the error type and its JSON body + mapping from AccountError; API key
>    auth (config file + DB keys, hashed, constant-time) and web session auth extractors; CORS
>    layer; all migrations for the new tables/columns; config parsing; the OpenAPI spec file with
>    every endpoint and error code; the /api/v1 router with every route registered to a stub
>    handler that returns a not-implemented error, each stub in the file its package will own; a
>    test that every route in the router appears in the spec and every error code in code appears
>    in the spec.
> 4. Split the remaining work into 4-7 packages with DISJOINT owned files. Each package's goal,
>    files, endpoints, error codes and tests must be concrete enough for a builder who only reads
>    the plan doc.
> 5. Gate: cargo fmt --all --check, cargo test -p open-shen-sdk (and any crate touched).

---

# Agent - SDK frontend API

## What it is

A JSON API under `/api/v1` on the sdk's HTTP listener, for an operator's own account website.
Two callers:

- **The player's browser** calls the public and session routes. CORS allows only the origins in
  `[sdk.frontend] cors_origins`; every such route has a per-address budget.
- **The website's own server** calls the api-key routes with `X-Api-Key`. It runs OAuth, mails
  the single-use tokens the sdk hands it, and forwards the player's web session when it acts for
  them.

The game-client routes, the built-in registration page and every `G.sdk.*` rpc stay as they are.
`/api/v1` is served only when `[sdk.frontend]` is present.

## Auth model

| Caller (`api::Caller`) | Header | Checked by |
|---|---|---|
| `Public` | none | nothing; the route's `Limit` |
| `Session` | `Authorization: Bearer <web session>` | the route's auth layer -> `WebSession` |
| `ApiKey` | `X-Api-Key: <key>` | the route's auth layer -> `ApiKeyCaller` |
| `ApiKeyAndSession` | both; the key is checked first | both extractors |

- The route table in `src/api/mod.rs` names each route's `Caller` and `Limit`. A per-route layer
  (`api::auth::authenticate`) checks the caller before the handler runs and stores
  `ApiKeyCaller` and `WebSession` in the request; handlers take them as extractors. A handler that
  asks for one its route never checks gets `internal` and an `error!` line, so the table stays the
  single truth.
- **API keys.** Two sources, checked in this order:
  1. `[sdk.frontend] key_file`: `<name> <key>` per line, `#` comments, names `[a-z0-9_-]{1,64}`,
     keys 32 to 256 bytes without spaces, no repeats. Read at load (a bad file fails the load);
     only SHA-256 digests stay in memory, compared against the presented key's digest with a
     constant-time fold over every entry.
  2. The `api_key` table: admin-issued keys, `osk_` plus 40 alphanumerics from the OS RNG, stored
     only as lowercase hex SHA-256 and looked up by that hash on every call, so a revoke takes
     effect on the next call without a restart. An admin key can't take a file key's name.
  A missing, unknown or revoked key all answer `invalid_api_key`.
- **Web sessions.** `TokenKind::WebSession` rows in `account_token`, the 32-alphanumeric secret
  hashed like the game's tokens, `web_session_ttl_secs` (7 days), fixed at issue. Separate from
  the game's session and combo tokens: neither opens the other. A banned account keeps its web
  session (the ban shows in `GET /account`); a delete ends all of them.
- **Cookie guidance.** The sdk reads the bearer header only and never sets a cookie, so there is
  no CSRF surface and CORS stays credential-free. A website that wants a cookie keeps the token in
  an `HttpOnly; Secure; SameSite=Lax` cookie on its own domain and has its server add the header.
- **CORS.** `tower-http`'s `CorsLayer` over `/api/v1`: the listed origins only, methods `GET`,
  `POST`, `PATCH`, `DELETE`, request headers `authorization` and `content-type` (never `x-api-key`, so a
  browser can't call an api-key route cross-origin), `Retry-After` exposed, preflight cached an
  hour, no credentials. An empty list allows no cross-origin call.
- **Rate limits.** `api::limit::Limit` per route, one bootstrap `AddressLimiter` per limit
  (client address from `[sdk.http]`'s proxy rules, IPv6 per /64): `Register` 5 per hour, `SignIn`
  20 per 15 minutes, `Redeem` 10 per 15 minutes, `Rename` 10 per hour, `General` 120 per
  minute. Every public and
  session route has one; api-key routes have none (a test pins that), but a missing or wrong key
  counts as a failed login from the address in the `LoginLimiter`, checked before the key, so a
  guessing address gets `rate_limited` before it reaches the store. Password sign-ins also go
  through the `LoginLimiter` (failures per account and per address); an unknown account counts
  against a key of its own with the per-account budget and runs argon2 against a decoy hash, so
  neither the time taken nor `rate_limited` tells it from a real one.

## Endpoints

Paths are under `/api/v1`. "Package" is the builder that owns the handler.

| Method and path | Caller | Limit | Package | Success |
|---|---|---|---|---|
| `GET /openapi.json` | Public | General | foundation | 200, the spec |
| `POST /register` | Public | Register | A | 201 `SignedIn` |
| `POST /login` | Public | SignIn | A | 200 `SignedIn` |
| `POST /logout` | Session | General | A | 204 |
| `GET /account` | Session | General | D | 200 `Account` |
| `PATCH /account/username` | Session | Rename | game login | 200 `Account` |
| `POST /account/delete` | Session | General | D | 202 `Account` |
| `POST /account/reactivate` | Public | SignIn | D | 200 `SignedIn` |
| `POST /account/password` | Session | General | B | 200 `SessionOnly` |
| `POST /password-reset/tokens` | ApiKey | none | B | 201 `OneTimeToken` |
| `POST /password-reset` | Public | Redeem | B | 204 |
| `POST /email/verification-tokens` | ApiKeyAndSession | none | C | 201 `OneTimeToken` |
| `POST /email/verify` | Public | Redeem | C | 204 |
| `POST /email/change-tokens` | ApiKeyAndSession | none | C | 201 `OneTimeToken` |
| `POST /email/change` | Public | Redeem | C | 204 |
| `POST /social/sign-in` | ApiKey | none | E | 200 `SocialSignedIn` |
| `POST /social/link` | ApiKeyAndSession | none | E | 201 `Identity` |
| `GET /account/identities` | Session | General | E | 200 `IdentityList` |
| `DELETE /account/identities/{provider}/{subject}` | Session | General | E | 204 |

Request and response bodies are in `src/open-shen-sdk/openapi.json`; `src/api/view.rs` holds
`AccountView` (`Account`), `SessionView` (`Session`) and `SignedIn`. Each operation's
`x-error-codes` lists the codes it may answer, besides `not_found` and `method_not_allowed`.

## Tokens

| Kind (`TokenKind`) | Number | Lifetime (config key, default) | Bound to | Ends when |
|---|---|---|---|---|
| `WebSession` | 5 | `web_session_ttl_secs`, 7 days | account | logout, password change or reset, delete, expiry |
| `PasswordReset` | 6 | `password_reset_ttl_secs`, 1 hour | account and email (`detail`) | redeemed, replaced, password change or reset, delete, expiry |
| `EmailVerify` | 7 | `email_verification_ttl_secs`, 24 hours | account and email (`detail`) | redeemed, replaced, email change, delete, expiry |
| `EmailChange` | 8 | `email_change_ttl_secs`, 1 hour | account and new email (`detail`) | redeemed, replaced, password change or reset, delete, expiry |

- All live in `account_token`, hashed (SHA-256 of the 32-alphanumeric secret); the hourly sweep
  deletes expired rows like the game's tokens.
- `Accounts::issue_one_time(account, kind, email, now)` deletes the account's earlier token of
  that kind first, so only the newest mail works. `Accounts::redeem_one_time(kind, secret, now)`
  takes the row with `Store::take_token`, an atomic delete, so racing redeems get it once, and an
  expired token is spent and refused alike (`invalid_token`). A redeemer re-checks `detail`
  against the account's current email, so a token mailed to an old address never applies.
- The single-use token goes to the api-key caller only; it never appears in a log line.

## Storage (migration `0014_sdk_frontend.sql`, MongoDB schema 14)

- `account.email_verified_at` (nullable millis): set by verification, email change and a
  password reset that proves the address; `AccountRow::email_verified_at`.
- `account_token.detail` (nullable text): the email a one-time token is bound to;
  `TokenRow::detail`.
- `api_key (name PK, key_hash UNIQUE, created_at, created_by)`; `ApiKeyRow`.
- `account_identity (provider, subject, account_id, created_at, PK (provider, subject))`, index
  on `account_id`; `IdentityRow`; purged with its account.
- A passwordless account has `password_hash = ''`. Every password check treats it as a wrong
  password (`check_password`), so no password, the empty one included, opens it.
- New `Store` operations, on all four backends: `take_token`, `set_account_password` (stamps
  `password_changed_at`), `set_account_email` (with `email_verified_at`; a taken address is
  `EmailTaken`), `insert_api_key` (`ApiKeyTaken`), `api_key_by_hash`, `list_api_keys`,
  `delete_api_key`, `link_identity` (`IdentityTaken`), `identity`, `identities`,
  `unlink_identity`. Tested in `crates/open-shen-data/tests/store.rs` (SQLite here; Postgres,
  MySQL and MongoDB when their `OPEN_SHEN_TEST_*_URL` is set).

## Config (`[sdk.frontend]`, `api::config::FrontendConfig`)

```toml
[sdk.frontend]                        # present: /api/v1 is served
frontend_url = "https://account.example.com"   # unset: built-in page stays; trailing / dropped
cors_origins = ["https://account.example.com"] # bare origins only
key_file = "/run/secrets/frontend.keys"        # optional; `<name> <key>` per line
require_email_verification = false    # true needs frontend_url
web_session_ttl_secs = 604800
password_reset_ttl_secs = 3600
email_verification_ttl_secs = 86400
email_change_ttl_secs = 3600
```

`load_config` refuses a `frontend_url` that is not http(s) or carries a query or fragment, a
`cors_origins` entry that is not a bare origin, an unreadable or malformed key file, a zero TTL,
and `require_email_verification` without `frontend_url` (only a frontend can mail the tokens).
`Accounts` reads the TTLs and the switch (`requires_email_verification`); the defaults apply
when the section is absent.

## Errors

Body: `{ "code", "message", "retcode"?, "details"? }` with the code's HTTP status; `retcode` is
the game's `Retcode` where one fits, `details` an object. `rate_limited` also sets `Retry-After`.
`src/api/error.rs` (`ErrorCode`) is the catalog; `openapi.json`'s `x-error-codes` and the
`Error.code` enum list the same set.

| Code | HTTP | Retcode | Message | Details |
|---|---|---|---|---|
| `bad_request` | 400 | | The request is not valid. | `reason` |
| `not_found` | 404 | | There is no such endpoint. | |
| `method_not_allowed` | 405 | | The endpoint does not take this method. | (`Allow` header) |
| `internal` | 500 | 1 `SVR_ERROR` | Something went wrong. Please try again later. | |
| `unavailable` | 503 | 6 `SYSTEM_BUSY` | The account service did not answer in time. | |
| `invalid_api_key` | 401 | | The API key is missing or not valid. | |
| `invalid_session` | 401 | 16 `TOKEN_ERROR` | The session is missing, expired or signed out. | |
| `invalid_token` | 400 | 16 `TOKEN_ERROR` | The token is unknown, expired or already used. | |
| `rate_limited` | 429 | 3 `FREQUENT` | Too many requests. Please try again later. | `retry_after_secs` |
| `captcha_failed` | 400 | | The captcha check failed. | |
| `registration_closed` | 403 | 10 `STOP_REGISTER` | Registration is closed. | |
| `invalid_username` | 400 | | Usernames are 3 to 64 letters, digits or _.@+- characters. | `reason` |
| `invalid_email` | 400 | | That email address is not valid. | |
| `invalid_password` | 400 | | Passwords are 8 to 128 characters long. | `min_chars`, `max_chars` |
| `email_required` | 400 | | An email address is required. | |
| `username_taken` | 409 | | That username is taken. | |
| `email_taken` | 409 | | That email address is already registered. | |
| `invalid_credentials` | 401 | 12 `ACCOUNT_VEIRFY_ERROR` | Wrong account or password. | |
| `wrong_password` | 403 | 12 `ACCOUNT_VEIRFY_ERROR` | The current password is wrong. | |
| `account_not_found` | 404 | 17 `ACCOUNT_NOT_EXIST` | There is no such account. | |
| `account_banned` | 403 | 13 `ACCOUNT_FREEZE` | This account is banned. | `permanent`, `until_ms`, `reason` |
| `account_deleted` | 403 | 17 `ACCOUNT_NOT_EXIST` | This account is deleted. | `purge_after_ms` |
| `email_unverified` | 403 | | The email address is not verified. | |
| `no_email` | 409 | | The account has no email address. | |
| `email_already_verified` | 409 | | The email address is already verified. | |
| `invalid_identity` | 400 | | The provider or subject is not valid. | `reason` |
| `identity_taken` | 409 | | That sign-in is linked to another account. | |
| `identity_not_found` | 404 | | That sign-in is not linked to this account. | |
| `last_sign_in_method` | 409 | | The account's last way to sign in cannot be removed. | |
| `plugin_refused` | 403 | | A server plugin refused this. | `reason` |

`From<AccountError> for ApiError` maps every variant: an unknown account and a wrong password
both become `invalid_credentials` with the same body (no enumeration at sign-in);
`CurrentPasswordWrong` is `wrong_password`; `Throttled` is `rate_limited`; `Store`, `Hash` and
`BanEndPassed` are `internal` with an `error!` line. Where a route needs another code for the
same variant (`account_not_found` on the reset token route), the handler builds it explicitly.
`From<Refused>` maps the 10 s store timeout of `http::bounded` to `unavailable`. `account_banned`
and `email_unverified` exist for the mapping's sake; no `/api/v1` route refuses on them (a ban
and an unverified email both still sign in on the website).

Account enumeration: `/register` answers `username_taken` and `email_taken` as the built-in page
already does (allowed); sign-in and reactivate never tell an unknown account from a wrong
password; `account_deleted` comes only after the right password; the api-key token routes may
say `account_not_found`, since only the trusted website sees it, and the website must answer its
user the same either way.

## Keeping the spec in sync

`src/open-shen-sdk/openapi.json` is the published OpenAPI 3.1 file, served at
`GET /api/v1/openapi.json` and compiled in with `include_str!`. Tests in `src/api/mod.rs`:

- `every_route_is_in_the_spec_and_every_spec_operation_is_routed`: the route table and the
  spec's `(method, path)` set are equal.
- `every_operation_declares_its_routes_caller_as_its_security`: `security` is `[]`,
  `[{webSession}]`, `[{apiKey}]` or `[{apiKey, webSession}]` per `Caller`.
- `every_error_code_is_in_the_spec_with_its_status_retcode_and_message`: `x-error-codes` and the
  `Error.code` enum match `ErrorCode::ALL`, field by field.
- `every_operations_error_codes_match_its_error_responses`: each code an operation lists sits
  under the response of its status, and no response names a code the operation leaves out.
- `only_api_key_routes_skip_the_address_limit`.

Two HTTP tests in `tests/api/foundation.rs` check the bodies: every success body is the schema
the spec documents for it (`harness::assert_documented`, field by field, nested objects
included), and a request carrying every field its schema lists is never refused for an unknown
or missing field. Which codes a handler can reach is not checked; review keeps `x-error-codes`
honest there.

A builder who changes a request or response body edits that operation's entry in
`openapi.json` by hand, and only that entry. Adding a route or an error code means editing
`src/api/mod.rs` or `src/api/error.rs`, which the foundation owns: ask the coordinator.

## Tests and in-game checks

- Unit tests: the error body and mapping (`api/error.rs`), the body extractor (`api/body.rs`),
  key names, generation and constant-time compare (`api/auth.rs`), config checks
  (`api/config.rs`, `config.rs`), the spec sync tests.
- Integration tests: `tests/api/` (one binary; `harness.rs` serves `api::router` on in-memory
  SQLite with the fixture key file, Turnstile on a stand-in that fails only `BAD_CAPTCHA`, and
  `ORIGIN` allowed). `foundation.rs` covers auth, CORS, limits, 404/405, one-time tokens, web
  sessions and passwordless accounts; each package adds its own module. `tests/start.rs` checks
  `run` mounts `/api/v1` only with `[sdk.frontend]`. Store operations in `open-shen-data`'s
  `tests/store.rs`.
- In-game checks (package G records them in `docs/CATALOGUE.md`, unticked until run):
  1. With `require_email_verification = true` and an account whose email is unverified, log in
     by password in the 7.2 client; the login panel shows "Verify your email address before you
     log in." and stays on the login screen. Verify through `/api/v1/email/verify`, log in again;
     the client passes to the door screen.
  2. With `frontend_url` set, press "Register now" in the client's login panel; the in-game
     browser opens `<frontend_url>/register`.
  Nothing else here is client-visible: the API is tested over HTTP.

## Foundation (done, committed)

- `crates/open-shen-data`: migration 0014 on SQLite, Postgres and MySQL, MongoDB schema 14 with
  its indexes, the new rows, `DataError::ApiKeyTaken` and `IdentityTaken`, the store operations
  above and their tests; ledger row in `014_DATA_STORAGE.md`.
- `src/open-shen-sdk`: `[sdk.frontend]` parsing; `Accounts` TTLs, switch, new `AccountError`
  variants (`EmailUnverified`, `EmailRequired`, `NoEmail`, `EmailAlreadyVerified`,
  `CurrentPasswordWrong`, `InvalidIdentity`, `IdentityTaken`, `UnknownIdentity`,
  `LastSignInMethod`), the passwordless guard, a delete ending web sessions and one-time tokens;
  `accounts/web_session.rs`, `accounts/one_time.rs`; `src/api/` (state, route table, auth,
  limits, CORS, errors, views, body extractor, stubs); `ApiKeys` in the broker's `Sdk` services;
  `start` merging `/api/v1`; `openapi.json`; `tests/api/`; INDEX entries.
- `tower-http` 0.6.11 (already in the lockfile through reqwest) added to the workspace with its
  `cors` feature, for the sdk.

## Packages

Rules for every package:

- Edit only the files your package owns (below). The foundation's files are `src/api/mod.rs`,
  `auth.rs`, `body.rs`, `config.rs`, `error.rs`, `limit.rs`, `view.rs`,
  `src/accounts/web_session.rs`, `one_time.rs`, `tests/api/main.rs`, `harness.rs`,
  `foundation.rs`, and everything in `open-shen-data`. Need a change there: report it.
- Shared files: add your own lines only, in sorted position: `src/open-shen-sdk/INDEX.md`
  (reword only your files' entries), `openapi.json` (only your operations' entries),
  `docs/CATALOGUE.md`, `docs/CHECKLIST.md`, this file (progress lines at the end only).
- Your `accounts/<file>.rs` holds an `impl Accounts` block; child modules see the private
  helpers of `accounts/mod.rs` (`self.store`, `self.limiter`, `self.policy`, `self.defaults`,
  `self.writes`, `find`, `issue`, `insert_token`, `check_password`, `live_token`, `get`,
  `check_not_deleted`, `check_active`, `hash`, `verify`) without edits to it.
- Handlers wrap store work in `http::bounded(...)` and answer `Result<_, ApiError>`; `?` maps
  `AccountError` and the timeout. Read bodies with `api::body::Body<T>`
  (`#[serde(deny_unknown_fields)]` on request structs). Callers come from `WebSession` and
  `ApiKeyCaller`. Use `UnixMillis::now()` at the edge and pass `now` down.
- Never log a password, a token, a key or an email address; account ids and key names are fine.
  An api-key route that issues something logs `info!("<what> for account {id} by key {name}")`.
- Tests: an HTTP test per behaviour in your `tests/api/<module>.rs` with `crate::harness`
  (`harness()`, `harness_with(sdk_lines, frontend_lines)`, `account`, `session`, `answer`,
  `error_code`, `FILE_KEY`, `BAD_CAPTCHA`, `PASSWORD`); time-dependent rules (expiry) as unit
  tests on your `accounts` file with an in-memory store. Write the tests first and watch them
  fail against the stub (`testing.md`).
- Gate: `bq run -- cargo fmt --all --check` and `bq run -- cargo test -p open-shen-sdk` (plus
  each crate you touch). Commit signed, in the repository's style, your files only.

### A. `session`: register, login, logout

- **Owns:** `src/api/session.rs`, `src/accounts/web_login.rs`, `tests/api/session.rs`.
- **`POST /register`** `{username, email?, password, captcha?}` -> 201 `SignedIn`.
  1. `registration_closed` unless `accounts.registration_open()`.
  2. Captcha through `state.turnstile` with the client address (`state.client_ip`); a missing
     `captcha` or a failed or unreachable siteverify is `captcha_failed` (`warn!` when
     unreachable, as `http/register` does).
  3. `Accounts::register_web(new, now) -> (AccountRow, IssuedToken)` in `web_login.rs`:
     `EmailRequired` when `requires_email_verification()` and no email, then
     `create(.., NewAccountSource::Registration, ..)`, then `issue_web_session`.
  Codes: `bad_request`, `rate_limited`, `captcha_failed`, `registration_closed`,
  `invalid_username`, `invalid_email`, `invalid_password`, `email_required`, `username_taken`,
  `email_taken`, `internal`, `unavailable`.
- **`POST /login`** `{identifier, password}` -> 200 `SignedIn`.
  `Accounts::login_web(identifier, password, client, now)`: the address and account
  `LoginLimiter` reservations exactly as `login_password` does, `find`, `check_password` (plain
  password, no RSA), never auto-creates, then `check_not_deleted`, then `issue_web_session`.
  A deleted account answers `account_deleted` with `purge_after_ms`. Codes: `bad_request`,
  `rate_limited`, `invalid_credentials`, `account_deleted`, `internal`, `unavailable`.
- **`POST /logout`** -> 204: `end_web_session(&session.secret)`.
- **Tests:** register creates the account with the default permissions and its session opens
  `accounts.web_session`; a `BAD_CAPTCHA` creates nothing; closed registration
  (`harness_with("registration = \"closed\"", "")`); `email_required` under
  `require_email_verification = true` with `frontend_url` set; taken username; a 7-character
  password answers `invalid_password` with `min_chars` 8 and `max_chars` 128; login by username
  and by email; an unknown account and a wrong password give byte-equal bodies; the sixth wrong
  password for one account is `rate_limited` with `retry_after_secs`; a deleted account with the
  right password is `account_deleted`; `auto_create = true` still never creates on `/login`;
  logout ends that session and leaves another of the same account live.

### B. `password`: change, reset tokens, reset

- **Owns:** `src/api/password.rs`, `src/accounts/recovery.rs`, `tests/api/password.rs`.
- **`POST /account/password`** `{current_password?, new_password}` -> 200 `SessionOnly`.
  `Accounts::change_password(account, current, new, now) -> IssuedToken`: an account with a
  password needs `current_password`, checked through the account `LoginLimiter` key
  (`CurrentPasswordWrong` when missing or wrong, `Throttled` past the limit); a passwordless one
  sets its first password without it. Policy check, `hash`, `store.set_account_password`, then
  end every web session, the `Session`, `Combo` and `Authkey` tokens and the pending
  `PasswordReset` and `EmailChange` tokens, then issue a new web session.
  Codes: `bad_request`, `rate_limited`, `invalid_session`, `wrong_password`, `invalid_password`,
  `internal`, `unavailable`.
- **`POST /password-reset/tokens`** `{email}` -> 201 `OneTimeToken`
  (`{account_id, email, token, expires_at_ms}`). `Email::parse` (`invalid_email`), look up by
  email only; none is `account_not_found` (built explicitly, not via `UnknownAccount`'s mapping);
  deleted is `account_deleted`; else `issue_one_time(PasswordReset, email)`. Codes:
  `bad_request`, `invalid_api_key`, `invalid_email`, `account_not_found`, `account_deleted`,
  `internal`, `unavailable`.
- **`POST /password-reset`** `{token, new_password}` -> 204. Check the policy and hash before
  redeeming, so a bad password or a timeout doesn't spend the token.
  `redeem_one_time(PasswordReset)`; under `self.writes`, the account must exist, not be deleted,
  and still have the email in `detail` (else `invalid_token`); set the password; set
  `email_verified_at` if it was unset; end the same tokens as a change. Codes: `bad_request`,
  `rate_limited`, `invalid_token`, `invalid_password`, `internal`, `unavailable`.
- **Tests:** change with the right and a wrong current password; a passwordless account sets
  one without `current_password` and then logs in with it (`accounts.login_password`); a change
  ends the account's other web sessions and its game session token and returns a working session;
  reset token for an unknown email and for a deleted account; a token resets once, then
  `invalid_token`; an expired token (unit test with `now`); a token issued before an email change
  is `invalid_token`; a reset marks the email verified; a short new password leaves the token
  usable.

### C. `email`: verification and change

- **Owns:** `src/api/email.rs`, `src/accounts/email.rs`, `tests/api/email.rs`.
- **`POST /email/verification-tokens`** (no body) -> 201 `OneTimeToken`. `NoEmail` without an
  email, `EmailAlreadyVerified` when verified, else `issue_one_time(EmailVerify, email)`. Codes:
  `invalid_api_key`, `invalid_session`, `no_email`, `email_already_verified`, `internal`,
  `unavailable`.
- **`POST /email/verify`** `{token}` -> 204. Redeem; the account's current email must equal
  `detail` (else `invalid_token`); `set_account_email(email, Some(now))`. Codes: `bad_request`,
  `rate_limited`, `invalid_token`, `internal`, `unavailable`.
- **`POST /email/change-tokens`** `{new_email, current_password?}` -> 201 `OneTimeToken` with
  `email` = the new address. Re-auth as in package B; `Email::parse`; `EmailTaken` when another
  account holds the address as its email or username (the `find` rule); then
  `issue_one_time(EmailChange, new_email)`. Codes: `bad_request`, `invalid_api_key`,
  `invalid_session`, `wrong_password`, `invalid_email`, `email_taken`, `internal`,
  `unavailable`.
- **`POST /email/change`** `{token}` -> 204. Redeem; `set_account_email(detail, Some(now))`
  (`email_taken` if someone took it since); delete the account's `EmailVerify` tokens. Codes:
  `bad_request`, `rate_limited`, `invalid_token`, `email_taken`, `internal`, `unavailable`.
- **Tests:** each code path above; a verify token stops working after an email change; a change
  token is single-use and sets the address verified; the old address no longer finds the account
  and the new one logs in.

### D. `account`: status, delete, reactivate

- **Owns:** `src/api/account.rs`, `src/accounts/self_service.rs`, `tests/api/account.rs`.
- **`GET /account`** -> 200 `AccountView::new(&session.account, now)`.
- **`POST /account/delete`** `{current_password?}` -> 202 `Account` (with `deletion`). Re-auth
  as in package B for password accounts; then `Accounts::delete`, which ends every session and
  token. Codes: `bad_request`, `rate_limited`, `invalid_session`, `wrong_password`, `internal`,
  `unavailable`.
- **`POST /account/reactivate`** `{identifier, password}` -> 200 `SignedIn`.
  `Accounts::reactivate_web(identifier, password, client, now)`: the `login_web` checks (limiter,
  `find`, `check_password`, generic `invalid_credentials`), then `reactivate` when deleted (past
  the grace it is `UnknownAccount`, so `invalid_credentials`), then `issue_web_session`. A live
  account just signs in. Codes: `bad_request`, `rate_limited`, `invalid_credentials`,
  `internal`, `unavailable`.
- **Tests:** status shows a timed ban (`until_ms`, reason), a permanent one, none after it ends,
  and `email_verified`; delete needs the password, ends the session, and the account then
  answers `account_deleted` on `/login` (once package A lands; until then check
  `accounts.login_password`); reactivate within the grace restores sign-in; past the grace it is
  `invalid_credentials`; reactivate with a wrong password changes nothing.

### E. `social`: sign-in, link, list, unlink

- **Owns:** `src/api/social.rs`, `src/accounts/social.rs`, `tests/api/social.rs`.
- **Identity rules:** provider `[a-z0-9_-]{1,64}`, subject 1 to 255 bytes without control
  characters; anything else is `InvalidIdentity(reason)`.
- **`POST /social/sign-in`** `{provider, subject, reactivate?}` -> 200
  `{created, account, session}`.
  1. A linked pair: its account. Deleted: `account_deleted` with `purge_after_ms`, unless
     `reactivate` is true, then `reactivate` first. Banned accounts sign in.
  2. An unknown pair always creates a passwordless account: username `<provider>-<10 lowercase
     alphanumerics>` (cut to 64 bytes, retried on `UsernameTaken` up to 3 times), no email,
     `password_hash` empty, `self.defaults` permissions, through `store.create_account`, then
     `link_identity`. If the link loses a race (`IdentityTaken`), mark the new account deleted
     with `purge_after = now` (`store.mark_account_deleted`) and sign in the winner's account.
  3. `issue_web_session`. Log `info!` with the account id and provider, never the subject.
  A pair whose account was purged without it is unlinked and signs in as an unknown pair.
  Codes: `bad_request`, `invalid_api_key`, `invalid_identity`, `account_deleted`,
  `identity_taken` (the winner of a link race unlinked the pair again), `internal`,
  `unavailable`. Every api-key route may also answer `rate_limited` (see Rate limits).
- **`POST /social/link`** `{provider, subject}` -> 201 `Identity`. Linked to this account
  already: 201 again; to another: `identity_taken`. Codes: `bad_request`, `invalid_api_key`,
  `invalid_session`, `invalid_identity`, `identity_taken`, `internal`, `unavailable`.
- **`GET /account/identities`** -> `{identities: [{provider, subject, linked_at_ms}]}`, oldest
  first.
- **`DELETE /account/identities/{provider}/{subject}`** -> 204. Under `self.writes`: the pair
  must be the account's (`UnknownIdentity`); refuse `LastSignInMethod` when the account has no
  password and this is its only identity; then `unlink_identity`. The lock covers one sdk
  instance; two sdks racing two unlinks of a passwordless account can still leave it with none.
  Codes: `rate_limited`, `invalid_session`, `identity_not_found`, `last_sign_in_method`,
  `internal`, `unavailable`.
- **Tests:** a new pair creates one passwordless account (`has_password` false) and a second
  sign-in returns it with `created` false; two concurrent first sign-ins of one pair end with one
  live account; a deleted account with and without `reactivate`; bad provider and subject; link
  and `identity_taken`; list order; unlink of the last identity of a passwordless account is
  refused, allowed once a password is set (`set_account_password` in the test) or a second
  identity is linked; a percent-encoded subject (`a/b`) unlinks. Use
  `harness.client.delete(harness.url(..))` for `DELETE`.

### F. `api-keys`: admin API and CLI

- **Goal:** operators create, list and revoke `/api/v1` keys without a restart.
- **Owns:** `crates/open-shen-admin-api/proto/admin_api.proto`;
  `crates/open-shen-transport/proto/sdk.proto`, `proto/schema.lock`, `src/catalogue.rs`,
  `src/admin/router.rs` (and any other transport file the new subjects need);
  `src/open-shen-sdk/src/broker.rs`, `src/open-shen-sdk/tests/broker.rs`;
  `src/open-shen-admin/src/service/` (`mod.rs`, `convert.rs`, `tree.rs` as needed);
  `src/open-shen-cli/src/` (`args.rs`, `main.rs`, `output.rs`, `shell.rs` as needed); the
  `INDEX.md` entries of those files; `docs/wiki/ADMINISTRATION.md` (one short section).
- **Rpcs:** `G.sdk.api_key.create {name, created_by}` -> `{name, key, created_at}` (the key only
  here, once), `G.sdk.api_key.list` -> `[{name, created_at, created_by}]` (never the hash),
  `G.sdk.api_key.revoke {name}` -> `{revoked}`; served from `Sdk.keys` (`ApiKeys::create`,
  `list`, `revoke`, already built), callable by admin only. `ApiKeyError::InvalidName` and
  `NameTaken` are refusals the CLI shows.
- **Admin gRPC:** `CreateApiKey`, `ListApiKeys`, `RevokeApiKey`, each permission-checked like
  the account ops (nodes named the way 035 names them), each writing an audit row
  (`create_api_key <name>`, never the key); `created_by` is the admin token's name.
- **CLI:** `api-key create <name>`, `api-key list`, `api-key revoke <name>`, text and JSON
  output. The create prints the key once with a short plain line; keep new text minimal (the
  `feat/i18n-fluent` branch is localizing CLI text in parallel).
- **Tests:** the three rpcs on the in-process broker (`tests/broker.rs`): a created key verifies
  through `ApiKeys::verify`, the list never carries a hash or key, revoke stops it, a taken or
  bad name is refused; the admin service's permission and audit tests in its own suite; CLI
  argument parsing tests where the CLI has them.

### G. `game-and-pages`: unverified login refusal, register redirect

- **Owns:** `src/open-shen-sdk/src/accounts/mod.rs`, `src/http/envelope.rs`,
  `src/http/register/mod.rs`, `src/http/stubs.rs`, `src/http/mod.rs`, `src/config.rs` (the
  `StubSet` call only), the one `Register::new` call in `src/lib.rs`,
  `static/pages/login_platform.html`, `tests/http.rs`, `tests/register.rs`, `tests/accounts.rs`,
  the PLT entries in `docs/CATALOGUE.md` and `docs/CHECKLIST.md`, `docs/wiki/DEPLOYING.md` (the
  registration snippet), `docs/wiki/CONFIGURATION.md` (a `[sdk.frontend]` section).
- **Game refusal:** with `require_email_verification` on, an account without a verified email
  (no email, or no `email_verified_at`) is refused with `AccountError::EmailUnverified` in
  `login_password` (after the password and delete checks, so a wrong guess learns nothing), in
  `issue_combo` and in `verify_combo` (so a session or combo from before the switch can't reach
  the gate). `load_config` refuses `auto_create` with the switch on. `envelope.rs`: shield and
  granter answer `ApiRetcode::LoginFailed` (-111), ma-passport `PassportRetcode::InvalidRequest`
  (-1), both with the text "Verify your email address before you log in." through
  `refusal_text`, the path the throttle message already takes in the client.
- **Register redirect:** with `frontend_url` set, `GET /account/register` answers 302 and `POST`
  303 to `<frontend_url>/register`, and `/login-platform/index.html` 302 to the same (the browser
  keeps the client's `#/email-register` fragment), whether or not registration is open or
  Turnstile is set; the client's register button is shown (`disable_regist` off in the stub)
  whenever `frontend_url` is set. Without it nothing changes.
- **Tests:** `tests/accounts.rs`: refusal on password login and combo issue with the switch on,
  none with it off, refusal for an account without an email, none after verification;
  `tests/http.rs`: the passport and shield answers carry the code and text; `tests/register.rs`:
  the three redirects and their `Location`; the stub flag.
- **In-game checks:** the two in "Tests and in-game checks", as new PLT features (next free
  numbers) under 14.3 Accounts and the account login, plus a line in `docs/CHECKLIST.md`.

## Game login through the website

The login panel's Google, X and Facebook buttons open the player's own browser on
`<web_host>/single-page/third-party-oauth.html?route=..&client_id=..&scope=..&callback=http://127.0.0.1:<port>/callback/&callback_method=fetch&lang=..`
(the client patch moves that URL onto the sdk origin), then wait for
`GET <callback>?token=<value>` on the loopback port and post the value to
`{P}/account/ma-passport/api/appLoginByThirdParty`. The value is a game login ticket the website
fetches for its signed-in player.

- **`GET {P}/single-page/third-party-oauth.html`** (`http/third_party.rs`): with `frontend_url`,
  302 to `<frontend_url>/game-login?<the same query>`; a `callback` that is not
  `http://127.0.0.1:<1-65535>/callback/` answers 400 first. Without `frontend_url`, 200 with a
  page saying the server offers no such sign-in (`static/pages/third_party_oauth.html`).
- **Token kind `GameLogin` = 9**: 32 alphanumerics, stored hashed like the rest, bound to the
  account, single use (`take_token`), `GAME_LOGIN_TTL` 120 s (a constant, not a config key).
  Ended by a delete and a new password; several may be live at once.
- **`POST /api/v1/game-login/tickets`**, `ApiKeyAndSession`, no body: the website can only mint
  a ticket for a player signed in on it. 201 `GameLoginTicket {ticket, expires_at_ms}`. Codes:
  `invalid_api_key`, `invalid_session`, `email_unverified` (only with
  `require_email_verification`, so the website can say so before the game does), `rate_limited`,
  `internal`, `unavailable`. Logged as `game login ticket for account <id> by key <name>`.
- **`POST {P}/account/ma-passport/api/appLoginByThirdParty`** (`http/login/passport.rs`): body
  `{thirdparty_type, token, login_only}`, every field defaulted; `thirdparty_type` and
  `login_only` are ignored. No device header or an empty token: -3001. Then
  `Accounts::login_ticket(ticket, client, now)` (`accounts/game_login.rs`): the address
  reservation as in `login_password` (kept on a refused ticket, so guessing throttles), take the
  ticket, `check_not_deleted`, `check_email_verified`, issue a `Session` token. A ban still logs
  in, as with a password. The answer is `appLoginByPassword`'s `login_data`.
- **Refused ticket** (unknown, expired, used): `PassportRetcode::InvalidRequest` (-1) with
  "This sign-in has expired or was already used. Please try again.". -1 is the code whose message
  the 7.2 client already shows verbatim on this host (throttle, unverified email); -101, which
  `TokenRejected` maps to elsewhere, is the stale-`stoken` answer that drops a cached login.
- **Tests:** data: a `GameLogin` row round-trips through `take_token`. `tests/accounts.rs`: a
  ticket logs in once, an expired one is refused, a refused ticket counts against the address,
  deleted and unverified accounts are refused. `tests/api/game_login.rs`: key and session both
  required, the documented 201 body, `email_unverified`. `tests/http.rs`: the redirect keeps the
  query under both prefixes, a bad callback is 400, no `frontend_url` shows the page, a ticket
  answers the password login's `data` keys, a reused ticket answers -1 with the text, a missing
  token or device header -3001.
- **In-game** (PLT, unticked until run): press Google in the client, sign in with Discord on the
  website, the client reaches the door logged in; a reused ticket is refused with the text.
- **Buttons.** `passport_switch_status.json` enables `google_login`, `twitter_login` and
  `facebook_login` (`apple_login` stays off) and `shield_load_config.json` lists `thirdparty`
  `["gl", "tw", "fb"]`. The client draws its Discord button on its own; it opens the same page.
- **Return to title.** The client's auto-login for a third-party account re-sends its cached
  third-party token to `appLoginByThirdParty` (our spent ticket, so -1) unless
  `shield_load_config.json`'s `thirdparty_login_configs` names that provider with
  `token_type: "TK_GAME_TOKEN"` and the account's last sign-in is younger than
  `game_token_expires_in` seconds; then it uses the cached `verifySToken` login like a password
  account. The stub sets `gl`, `tw`, `fb` and `dc` to `TK_GAME_TOKEN` for 2592000 s, the default
  session TTL, a literal so existing overrides keep loading. Tickets stay single use; the cached
  session is the same exposure a password login already leaves on the device. Test (stubs):
  `a_third_party_login_returns_to_title_on_its_session_token`.
- **Password changes.** The ticket route and the redeem both issue through
  `issue_for_password` against the row they read, so a new password racing either ends the
  ticket or its session (`invalid_session` on the route, -1 at the client).

## Username rename

Social sign-ins name new accounts `<provider>-<10 of [a-z0-9]>`, which nobody types at the
game's password login.

- **Storage.** Migration 0015 (MongoDB schema 15): `account.username_chosen`, 1 by default, 0 for
  an account linked to an identity whose name has the generated shape. `NewAccount` and
  `AccountRow` carry it; the social sign-in creates with `false`. `Store::set_account_username`
  writes the lowercased name and `username_chosen = 1` and answers the new row (`None` for no
  account, `UsernameTaken` when another account holds the name as a username or an email).
- **`PATCH /api/v1/account/username`**, `Session`, `Limit::Rename` (10 per hour per address),
  body `{username}` -> 200 `Account`. `Username::parse` first (`invalid_username` with
  `reason`), then 5 renames per account a day (`rate_limited`, `retry_after_secs` the whole
  day), then `Accounts::rename`. Every web and game session stays; an account purged since the
  session check is `invalid_session`. Codes: `bad_request`, `rate_limited`, `invalid_session`,
  `invalid_username`, `username_taken`, `internal`, `unavailable`.
- **`Account.username_chosen`** in every `Account` body.
- **Tests:** data: the write marks the name chosen and refuses a taken one, and the migration
  marks only generated social names (all four backends). api: the rename keeps the session and
  marks the name, the new name logs into the game and the old one is gone, taken and malformed
  names are refused, and the sixth rename of a day is `rate_limited` while another account still
  renames.
- **In-game** (PLT, unticked until run): rename a Discord account on the website, set a password
  on the account page, log into the game with the new name and that password.

## Progress

- [12-11-2026] (18:45:00) Foundation committed on `feat/sdk-frontend-api`: data layer, config,
  auth, limits, CORS, errors, router with stubs, spec and its sync tests. Packages A to G open.
