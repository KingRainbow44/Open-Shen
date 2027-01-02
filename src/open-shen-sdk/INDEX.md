# Index of `open-shen-sdk/`

The sdk server: accounts, password logins, session, combo and authkey tokens, runtime settings
and the registration page.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `openapi.json`: The OpenAPI 3.1 description of `/api/v1`: every operation with its caller as
  `security`, every error code in `x-error-codes`; `api::tests` keep it in sync with the routes.
- `src/accounts/login/game_login.rs`: `GAME_LOGIN_TTL` (120 s), `issue_game_login` (refused for an
  unverified email under the switch) and `login_ticket` (single use, the address limit, the
  password login's delete and email checks, a `Session` token).
- `src/accounts/login/limiter.rs`: `LoginLimiter` and `LimitKey`, failed logins per account (or
  unknown name) and per address (IPv6 per /64) over the 15-minute `LOGIN_WINDOW`, in the
  `LIMITS_BUCKET` KV every sdk shares.
- `src/accounts/login/mod.rs`: Sign-in module list: ticket, web, operator and social logins and
  the login limiter.
- `src/accounts/login/operator.rs`: Operator tokens (`TokenKind::Operator`): `login_operator` (only
  for an account holding a node `SIGNED_NODES` lists), `end_operator`, `verify_operator` (time
  window, HMAC against the account's live operator or combo tokens, nonce in `NONCES_BUCKET`,
  standing), `OperatorRefusal`.
- `src/accounts/login/social.rs`: `social_account` (the linked account, or a new passwordless one
  named `<provider>-<10 of [a-z0-9]>` once `admit` lets it in), `link_identity`, `identities` and
  `unlink_identity`.
- `src/accounts/login/web_login.rs`: `register_web` and `login_web` on `Accounts`: plain password,
  never auto-creates, a deleted account gets no session.
- `src/accounts/login/web_session.rs`: Web sessions (`TokenKind::WebSession`): issue, verify, end
  one, end all.
- `src/accounts/mod.rs`: `Accounts` (password, session and combo logins, auto-create, create,
  one or many reads, permissions, bans, delete and reactivate, authkeys), `AccountError`,
  `AccountChange`.
- `src/accounts/name.rs`: `Username` and `Email` parsing, lowercased, `NameError`.
- `src/accounts/password.rs`: `ClientPassword`, `reveal` (RSA PKCS#1 v1.5 under the password key
  or plain, per `sdk.password_transport`), `PasswordPolicy` (8 to 128 characters).
- `src/accounts/profile/email.rs`: Email verification and change on `Accounts`.
- `src/accounts/profile/mod.rs`: Profile module list: email changes and verification, password
  change and reset, self-service.
- `src/accounts/profile/recovery.rs`: Password change and reset on `Accounts`.
- `src/accounts/profile/self_service.rs`: `rename` (marks the name chosen, sessions stay),
  `delete_web` (the current password unless passwordless), `check_web_password` and `reactivate_web`
  (a pending delete cancelled once the password checked) on `Accounts`.
- `src/accounts/shared.rs`: `Windows` and its `Reserved` guard, sliding windows counted in a
  shared KV bucket (reserved up front or once kept) with this sdk's own count as fallback, the
  `SHARED_TIMEOUT` bound and the `BREAKER_COOLDOWN` after a KV failure; `address_key`.
- `src/accounts/standing.rs`: `BanUntil`, `Standing` and `standing`, the ban and delete check;
  `still_shows`, whether a row still carries a queued change.
- `src/accounts/sweep.rs`: `Accounts::sweep` (expired tokens, purge, limiter pruning) and the
  `run_sweep` task (accounts and the audit retention, at start, then hourly).
- `src/accounts/token/authkey.rs`: `Authkey` (`<region>.<uid>.<32 alphanumerics>`), `AuthkeyOwner`.
- `src/accounts/token/mod.rs`: `TokenSecret` (32 alphanumerics from the OS RNG), `TokenHash` (the
  stored SHA-256), `TokenTtl`, `IssuedToken`.
- `src/accounts/token/one_time.rs`: `OneTimeKind`, `issue_one_time` (bound to an email, replacing
  the earlier token of its kind) and `redeem_one_time` (spent even when expired).
- `src/api/account.rs`: `GET /account`, `PATCH /account/username`, `POST /account/delete` and
  `/account/reactivate`.
- `src/api/auth.rs`: `ApiKeys` (the `key_file` keys and the hashed `api_key` rows, compared in
  constant time; create, list, revoke), `read_key_file`, `ApiKeyCaller`, `WebSession`, the
  per-route `authenticate` layer (a wrong key counts as a failed login from the address).
- `src/api/body.rs`: `Body<T>`, the JSON body extractor answering `bad_request`.
- `src/api/config.rs`: `[sdk.frontend]` (`FrontendConfig`: `frontend_url`, `cors_origins`,
  `key_file`, `require_email_verification`, token TTLs) and its checks.
- `src/api/email.rs`: The email verification and change token and redeem routes.
- `src/api/error.rs`: `ErrorCode` (code, status, game retcode, message), `ApiError` and its
  JSON body, the `AccountError` mapping.
- `src/api/game_login.rs`: `POST /game-login/tickets`, a game login ticket for the forwarded
  web session's account.
- `src/api/limit.rs`: `Limit`, the per-address budgets of the public routes, and their layer,
  counted in the `BUDGETS_BUCKET` KV (`BUDGETS_TTL`) but the per-copy flood guard;
  `admit_rename`, the per-account rename budget.
- `src/api/mod.rs`: `FrontendState`, `Caller`, the route table and `router` (`/api/v1`, CORS,
  JSON 404 and 405), the spec sync tests.
- `src/api/password.rs`: Password change, reset token and reset routes.
- `src/api/session.rs`: `POST /register`, `/login` and `/logout`.
- `src/api/social.rs`: Social sign-in and link, the identity list and unlink.
- `src/api/view.rs`: `AccountView`, `SessionView`, `SignedIn`, the bodies the routes share.
- `src/audit.rs`: `Audit` over the `admin_audit` table: append, list (newest first, limit clamped
  to 1000) and the `audit_keep_days` retention sweep.
- `src/broker.rs`: `serve`, every `G.sdk.*` rpc over `Sdk` (accounts, settings, audit, the
  admin-issued `/api/v1` keys through `ApiKeys`; token verifies and the rest each at most
  `max_requests_in_flight` (32) at once, `account.get_many` at most 4 apart from both; a caller
  kind outside the rpc's list is refused with `BadRequest`, as is a game's `setting.put` of any
  key but its own region's `clock/<region>`; multi lists settings for that clock too; a game's
  `account.get_many` takes at most 100 ids, read in one store query, and leaves unknown ones
  out; a request from another NATS account only from `region_<name>` naming that region, for
  `sdk::REGION_RPCS`, its `setting.put` held to the region's clock and maintenance keys, and for
  `sdk::SIGNED_RPCS` once an operator's signature verified and its account holds the nodes and
  passes the grant guard, audited as `account <id>`), the
  `G.sdk.account.changed` publishes (numbered per sdk incarnation, the last number repeated
  every 5 s) and `G.sdk.setting.changed` publishes (drained for up to 5 s at shutdown),
  `G.sdk.plugin.kv.call` (the global plugin key-value rows, for sdk and dispatch plugin hosts)
  and its `G.sdk.plugin.kv` fan-out, `ListenerEnded`, `retcode` and `AccountInfo`.
- `src/config.rs`: `[sdk]` (`SdkConfig`, `TurnstileConfig` and its `secret_file`, `[sdk.frontend]`, `[sdk.http]`
  as bootstrap's `HttpConfig`, `country`, `cn_android_passwordless`, `[sdk.geoip]`, `static_dir`, `[sdk.announcements]`,
  `gacha_history_days`, `pack_path`, `gate_address`, `gate_addresses`, `public_url`,
  `external_account_pages`, `operator_token_ttl_secs`, `[sdk.socials]` as `Socials`, each link an http(s) URL or left out),
  `load_config` and its checks (it also takes `[crypto] keys_dir`,
  `[broker] heartbeat_interval_ms` and `[dispatch] public_url`, both `public_url`s held to bare
  origins, and loads the stub overrides and announcement files),
  `load_password_key`.
- `src/http/announce.rs`: `[sdk.announcements]` (`AnnouncementsConfig`, `EntryConfig`, `AnnKind`),
  `Announcements` (`getAnnList` and `getAnnContent` bodies), `board_time`, the
  `/announcement/assets/{*path}` route over `<static_dir>/announcement/`, `page` (the board page
  at `PAGE_PATH`, `/hk4e/announcement/index.html`).
- `src/http/device.rs`: `POST /device-fp/api/getFp` (echo or 13 random hex) and `GET /_ts`.
- `src/http/envelope.rs`: `Api<T>` (`retcode`, `message`, `data`), `ApiRetcode` and
  `PassportRetcode` with the `AccountError` mapping, the ban, throttle and unverified email texts.
- `src/http/gacha/details.rs`: `DetailsPage` and its `GET /gacha/details` router (`banner` read
  up to its first non-digit, the pack's banner, prob rule and pool rows: base rates, promotional
  items and share, then the pool by rarity; `up5` and `up4`, read by `item_ids`, replace the
  row's up items), `percent`.
- `src/http/gacha/items.rs`: `ItemLabel` and `item_label` (an avatar, a weapon or a material from
  the pack, an avatar card as a Character, names in the page's language then English),
  `page_lang`, `name_text` and `name_cell` (escaped, coloured and starred by rarity).
- `src/http/gacha/mod.rs`: `HistoryPage` and its `GET /gacha/record` router (authkey verify, a
  store failure answered as unavailable, not expired, then that region's `R.dbgate.gacha.list`,
  20 per page, newest first), the official tabs (`TABS`,
  `tab_of`, `listed_types`: Character Event Wish lists 301 and 400, a wish-2 or `init_type`
  query opens its tab), the rows (item type, name and rarity, `wish_type_name`, UTC time),
  `history_since`, `page_override` (`<static_dir>/<file>` over a compiled-in page).
- `src/http/gate.rs`: `GET /dispatch/dispatch/getGateAddress`, `[sdk] gate_addresses`
  (region to `GateEndpoint`, matched trimmed and ignoring case) or else `[sdk] gate_address` as the
  one `address_list` entry (`ip`, `port`); 404 when neither applies.
- `src/http/geoip.rs`: `[sdk.geoip]` (`GeoIpConfig`), `GeoIp` (ip-api lookup, per-address cache
  that holds misses too, `X-Rl`/`X-Ttl` pause), `is_local`, `read_reply`.
- `src/http/headers.rs`: `DeviceId`, the `x-rpc-device_id` header the login handlers require;
  `for_login` warns (throttled) when it is absent, as behind a proxy that drops it.
- `src/http/login/granter.rs`: `POST {P}/combo/granter/login/v2/login` and `/login`, the session
  token for a combo token.
- `src/http/login/mod.rs`: Login module list: the combo granter, passport and shield logins.
- `src/http/login/passport.rs`: `POST {P}/account/ma-passport/api/appLoginByPassword` (both fields
  RSA), `appLoginByThirdParty` (a game login ticket as `token`, the same answer; a refused ticket
  is -1 with its own text) and `POST {P}/account/ma-passport/token/verifySToken` (`token` and
  `tokens` both sent).
- `src/http/login/shield.rs`: `POST {P}/mdk/shield/api/login` and `verify`, the older logins; the
  account carries both `id` and `uid`; a `/hk4e_cn` login with an `okhttp` user agent skips the
  password check while `sdk.cn_android_passwordless` is on.
- `src/http/luckycat.rs`: `POST {P}/mdk/luckycat/luckycat/createOrder` (a `freetopup<unix ms>` order
  with the same `session_token` and cluster `default`), `pay_page` (`static/pages/free_pay.html` at
  `CHECKOUT_PATH`, the 7.2 client's checkout page) and `pay_page_or_unknown`, the router's fallback
  serving the same page to any other `GET` carrying our order number.
- `src/http/mod.rs`: `SdkState`, `router` (every client route under `/hk4e_global`, bare and
  `/hk4e_cn`, the stubs, 1 MiB body limit, request logging, the `unhandled` info line and 404 for
  unknown paths other than the free pay page, and for unregistered methods), `unknown` (that
  fallback, public so assembled routers reuse it), `prefixed`, `health` (`GET /healthz`), the
  `/admin/mi18n` version answer and CN login panel text.
- `src/http/operator.rs`: `POST /operator/login` and `/operator/logout`, the admin CLI's operator
  token behind the failed-login limiter.
- `src/http/patch.rs`: `GET /starlight/patchConfig` (`sdkKey`, `checkSignKey`, `useSdkRsa`),
  `rsa_key_xml`, `patch_config_body`; `GET /server.json` for the patch's `--server` (`sdkServer`
  from `[sdk] public_url` else the request's origin, 400 when that is no origin;
  `dispatchServer` from `[dispatch] public_url` else the same; `sdkKey`, `dispatchKey`;
  `socials`, only when a link is set; `externalAccountPages` only while
  `external_account_pages` is on; never cached), `ServerKeys`, `server_json_body`, `http_origin`.
- `src/http/price_tier.rs`: `tier_cents` (`Tier_N` and `Tier_bp_N` in USD cents), `tier_list`
  (listPriceTier's `tiers`, each `t_price` a one-element array), `pack_tiers` (the mcoin, card and
  battle pass products' tiers from the `sdk.pack_path` pack, the discounts included).
- `src/http/register/mod.rs`: `GET` and `POST /account/register` (`Register`) and the client's
  register link `/login-platform/index.html`, 5 attempts per address (IPv6 per /64) per hour in
  the shared web budgets; with `frontend_url` all three redirect to `<frontend_url>/register`.
- `src/http/register/turnstile.rs`: `Turnstile` siteverify client, `TurnstileError`,
  `read_siteverify`.
- `src/http/stubs.rs`: `STUBS` (each canned body, its methods and paths; `getAlertAnn` also under
  `/common/hk4eugc_global/`), `StubSet` with the
  `<static_dir>/<name>.json` overrides; the bodies are `static/stubs/<name>.json`;
  `client_registration` (open whenever `frontend_url` is set, for `disable_regist`).
- `src/http/third_party.rs`: `GET {P}/single-page/third-party-oauth.html`, 302 to
  `<frontend_url>/game-login` with the client's query (400 unless `callback` is
  `http://127.0.0.1:<port>/callback/`), the not-offered page without `frontend_url`.
- `src/lib.rs`: `SdkError`, `start` (store, broker listeners, the `pack_path` pack loaded once
  for the price tiers and both wish pages, sweep, one node `Presence` per `sdk.regions` entry, the
  registration router, `http::router`, `/api/v1` with `[sdk.frontend]` and the wish history and details pages; a failing task
  stops only these) and `run` (`start` plus `health()`,
  then `http::unknown` for every route's wrong methods).
- `src/main.rs`: The binary entry point, bootstrap's `main_with` over `load_config` and `run`,
  asking about new plugins first with feature `plugins`.
- `src/plugin.rs`: Feature `plugins`: the `account.login` and `account.register` checks, refused
  with the localized `plugin-refused` line in the client's or the browser's language (or, for
  `/api/v1`, the bare reason, logged escaped), and `account.registered`; `router`, the plugins' `http.route`
  prefixes under `/plugins/<id>/`, with the request body capped, each refusal localized, the
  caller's credentials withheld, cookies dropped and every answer sandboxed.
- `src/settings.rs`: `SettingKey`, `Settings` over the `setting` table (JSON values, 16 KiB).
- `static/pages/announcement.html`: The Notices board page, calling `getAnnList` and `getAnnContent`
  with its own query; titles as text, content as the operator's HTML.
- `static/pages/free_pay.html`: The free top-up pay page, reporting `pay_ready` then `pay_success`
  through a hidden `uniwebview://` iframe.
- `static/pages/gacha_details.html`: The wish details page, with `{{message}}`, `{{rates}}` and
  `{{items}}` placeholders.
- `static/pages/gacha_record.html`: The wish history page, with `{{message}}`, `{{tabs}}`,
  `{{rows}}` and `{{links}}` placeholders.
- `static/pages/login_platform.html`: The client's register link target; a `#...register` hash moves
  on to `/account/register`, anything else says only registration is offered.
- `static/pages/register.html`: The registration form in the site's dark theme over its hero scene,
  with `{{message}}` and `{{turnstile_site_key}}` placeholders; Turnstile's widget is its only
  script.
- `static/pages/third_party_oauth.html`: The page saying the server offers no sign-in with other
  accounts.
- `static/webstatic/zh-cn.json`: The CN client's login panel text, served at `/admin/mi18n`.
- `tests/accounts.rs`: `Accounts` on in-memory SQLite, the sweep, and the `0002` and `0007`
  migrations applied to an older database file.
- `tests/api/`: `/api/v1` through `api::router` on in-memory SQLite: `harness.rs`, the foundation
  checks, one module per endpoint group, and `plugins.rs` (feature `plugins`: the account checks
  and event on registration, web login and social sign-in).
- `tests/audit.rs`: `Audit` retention on in-memory SQLite.
- `tests/broker.rs`: Every `G.sdk.*` rpc and the change topics on the in-process broker.
- `tests/fixtures/frontend.keys`: Test-only `[sdk.frontend] key_file` with the `website` key.
- `tests/fixtures/keys/password.der`: Test-only 2048-bit key from `openssl genpkey` (PKCS#8 DER).
- `tests/fixtures/turnstile.secret`: Test-only Turnstile secret file, with its trailing newline.
- `tests/http.rs`: The client routes through `router` on in-memory SQLite: logins, refusals,
  stubs, body limit, patch config, `/server.json`, board and its page, the free top-up pay chain,
  and the CN Android login.
- `tests/login_limits.rs`: `LoginLimiter`s sharing a JetStream bucket: a combined limit, parallel
  guesses, a full bucket, and one paused through `OPEN_SHEN_TEST_JETSTREAM_CONTAINER`; run with
  `--ignored` and `OPEN_SHEN_TEST_JETSTREAM_URL`.
- `tests/register.rs`: The registration routes against a local siteverify stand-in.
- `tests/settings.rs`: `Settings` put, list by prefix and delete.
- `tests/start.rs`: `start` registering with each region's node, a superseded presence stopping
  it, `/healthz` only under `run`.
