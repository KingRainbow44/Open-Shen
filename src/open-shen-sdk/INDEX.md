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
  - [x] **In-game:** with `sdk.auto_create = true`, log in from the 7.2 client with a new name
    and password; the client passes the login screen, and the sdk log shows
    `auto-created account`.
  - [ ] **In-game:** with `sdk.auto_create = false`, log in with a name that does not exist; the
    client shows a wrong account or password message and stays on the login screen.
  - [x] **In-game:** log in once, quit, start the client again; it logs in without asking for the
    password (cached session token accepted).
  - [ ] **In-game:** after entering the world, disconnect the network for a minute and
    reconnect; the client reconnects without returning to the login screen (the combo token is
    reused).
  - [ ] **In-game:** enter a wrong password six times in a row on the client's login screen; the
    sixth attempt shows the too-many-attempts message, and the right password is refused until
    15 minutes have passed.
  - [ ] **In-game:** grant an account `command.*` through the admin CLI while it is in the world,
    then send a permission-gated chat command; it runs without a relog.
  - [ ] **In-game:** ban an account through the admin CLI with a reason, then log in with it; the
    account login passes, and entering from the door screen gets the gate's `BLACK_UID`, so the
    client shows its black-uid prompt with the ban's end date and reason.
  - [ ] **In-game:** ban an account through the admin CLI while its client waits on the door
    screen with a combo token, then enter; the gate answers `BLACK_UID` and the client shows its
    black-uid prompt with the ban's end date and reason.
  - [ ] **In-game:** ban an account through the admin CLI while it is in the world; the client is
    disconnected within a second, and the next connection stops at the black-uid prompt.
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
  verifies and the rest each at most 32 at once; a caller kind outside the rpc's list is refused
  with `BadRequest`, as is a game's `setting.put` of any key but its own region's
  `clock/<region>`; multi lists settings for that clock too), the `G.sdk.account.changed` and `G.sdk.setting.changed` publishes (drained
  for up to 5 s at shutdown), `ListenerEnded`, `retcode` and `AccountInfo`.
  - [ ] **In-game:** log in on an existing account with every server up; the avatar reaches the
    world, so gate's token verify and game's account lookup pass the caller check.
- `src/config.rs`: `[sdk]` (`SdkConfig`, `TurnstileConfig` and its `secret_file`, `[sdk.http]`
  as bootstrap's `HttpConfig`, `country`, `[sdk.geoip]`, `static_dir`, `[sdk.announcements]`,
  `gacha_history_days`, `pack_path`, `gate_address`),
  `load_config` and its checks (it also takes `[crypto] keys_dir` and
  `[broker] heartbeat_interval_ms`, and loads the stub overrides and announcement files),
  `load_password_key`.
- `src/http/announce.rs`: `[sdk.announcements]` (`AnnouncementsConfig`, `EntryConfig`, `AnnKind`),
  `Announcements` (`getAnnList` and `getAnnContent` bodies), `board_time`, the
  `/announcement/assets/{*path}` route over `<static_dir>/announcement/`.
  - [ ] **In-game:** with no announcement entries, open the paimon menu announcement board and
    the shop's top-up tab; both open empty without hanging.
  - [ ] **In-game:** configure one system and one activity entry with a banner file and a content
    file; the board shows both under their tabs with the banner, and opening one shows its
    content.
- `src/http/device.rs`: `POST /device-fp/api/getFp` (echo or 13 random hex) and `GET /_ts`.
- `src/http/envelope.rs`: `Api<T>` (`retcode`, `message`, `data`), `ApiRetcode` and
  `PassportRetcode` with the `AccountError` mapping, the ban and throttle answer texts.
- `src/http/gacha.rs`: `HistoryPage` and its `GET /gacha/record` router (authkey verify, a
  store failure answered as unavailable, not expired, then that region's `R.dbgate.gacha.list`,
  20 per page, newest first), the official tabs (`TABS`,
  `tab_of`, `listed_types`: Character Event Wish lists 301 and 400, a wish-2 or `init_type`
  query opens its tab), the rows (item type, name and rarity, `wish_type_name`, UTC time),
  `history_since`, `page_override` (`<static_dir>/<file>` over a compiled-in page).
  - [ ] **In-game:** with more than 20 pulls on one banner, open the history from the wish menu;
    it lists the newest 20 with their UTC times, and Next shows the older ones.
  - [ ] **In-game:** after pulls on Wanderlust Invocation and Ballad in Goblets, open the history
    from the Ballad in Goblets banner; Character Event Wish is the open tab and lists Venti and
    the other characters by name (not id), five-stars in gold with (5-Star); click Standard Wish
    and it lists the Wanderlust pulls, weapons as Weapon by name.
- `src/http/gacha_details.rs`: `DetailsPage` and its `GET /gacha/details` router (`banner` read
  up to its first non-digit, the pack's banner, prob rule and pool rows: base rates, promotional
  items and share, then the pool by rarity; `up5` and `up4`, read by `item_ids`, replace the
  row's up items), `percent`.
  - [ ] **In-game:** open the details of Ballad in Goblets from the wish menu; the web view shows
    the base rates, Venti as the promotional five-star at 50.000%, and the pool by rarity with
    names. The client appends `lang`, `device_type`, `game_version` and `region` to the url.
  - [ ] **In-game:** on a pack whose details url carries `{up5}` and `{up4}`, set a banner entry
    whose payload overrides the five-star up item, then open its details from the wish menu; the
    promotional five-star is the override, not the row's.
- `src/http/gacha_items.rs`: `ItemLabel` and `item_label` (an avatar, a weapon or a material from
  the pack, an avatar card as a Character, names in the page's language then English),
  `page_lang`, `name_text` and `name_cell` (escaped, coloured and starred by rarity).
- `src/http/gate.rs`: `GET /dispatch/dispatch/getGateAddress`, `[sdk] gate_address`
  (`GateEndpoint`) as the one `address_list` entry (`ip`, `port`); 404 while unset.
  - [ ] **In-game:** with `sdk.gate_address` set to the gate's advertised address and port, start
    the 7.2 client and log in; the sdk debug log shows `GET /dispatch/dispatch/getGateAddress ->
    200 OK` and no `unhandled` line for it, and login reaches the world as before.
- `src/http/geoip.rs`: `[sdk.geoip]` (`GeoIpConfig`), `GeoIp` (ip-api lookup, per-address cache
  that holds misses too, `X-Rl`/`X-Ttl` pause), `is_local`, `read_reply`.
  - [ ] **In-game:** log in from a public address with `sdk.geoip.enabled = true`; the debug log
    shows the looked-up country in the login answer, and the account row's `country` holds it.
- `src/http/granter.rs`: `POST {P}/combo/granter/login/v2/login` and `/login`, the session token
  for a combo token.
- `src/http/headers.rs`: `DeviceId`, the `x-rpc-device_id` header the login handlers require.
- `src/http/luckycat.rs`: `POST {P}/mdk/luckycat/luckycat/createOrder` (a `freetopup<unix ms>`
  order with the same `session_token` and cluster `default`), `pay_page` (`static/free_pay.html`
  at `CHECKOUT_PATH`, the 7.2 client's checkout page) and `pay_page_or_unknown`, the router's
  fallback serving the same page to any other `GET` carrying our order number.
  - [ ] **In-game:** with `[game.shop] free_recharge` on, buy a Genesis Crystal pack; no network
    error or 'Payment failed' appears, the pay window closes on its own, the purchase page
    closes and the crystals arrive. Record the payment page path from the debug log.
  - [ ] **In-game:** with `free_recharge` on, buy the Gnostic Hymn; the same: no 'Payment failed',
    the window and page close, the pass unlocks.
- `src/http/mod.rs`: `SdkState`, `router` (every client route under `/hk4e_global` and bare, the
  stubs, 1 MiB body limit, request logging, the `unhandled` info line and 404 for unknown paths
  other than the free pay page, and for unregistered methods), `unknown` (that fallback, public so assembled routers reuse it),
  `prefixed`, `health` (`GET /healthz`), the `/admin/mi18n` version answer.
  - [ ] **In-game:** with `RUST_LOG=open_shen_sdk=debug`, start the 7.2 client, log in, play for
    5 minutes and log out; collect every `unhandled` line and every logged path, and turn each
    path the client retries or blocks on into a stub.
  - [ ] **In-game:** point the patched client at `http://` (no TLS); login still works.
  - [ ] **In-game:** stay in the world for 10 minutes; no SDK dialog appears and the guard ping
    answers keep coming (debug log).
- `src/http/passport.rs`: `POST {P}/account/ma-passport/api/appLoginByPassword` (both fields RSA)
  and `POST {P}/account/ma-passport/token/verifySToken` (`token` and `tokens` both sent).
  - [x] **In-game:** log in with username and password; the client passes the account screen and
    reaches the server select or door screen without an error dialog.
  - [ ] **In-game:** restart the client; it logs in through the cached token without the password
    screen. Record from the debug log whether the client sent a numeric `mid`, and whether it
    read the `token` or the `tokens` value.
  - [ ] **In-game:** log in with a banned account; the login passes with no ban dialog and the
    client reaches the door screen.
- `src/http/patch.rs`: `GET /starlight/patchConfig` (`sdkKey`, `checkSignKey`, `useSdkRsa`),
  `rsa_key_xml`, `patch_config_body`.
  - [ ] **In-game:** start the patched client against a server whose `crypto.keys_dir` holds a key
    set other than the committed one; the patch log shows the keys fetched from
    `/starlight/patchConfig` and login succeeds.
- `src/http/price_tier.rs`: `tier_cents` (`Tier_N` and `Tier_bp_N` in USD cents), `tier_list`
  (listPriceTier's `tiers`, each `t_price` a one-element array), `pack_tiers` (the mcoin, card and
  battle pass products' tiers from the `sdk.pack_path` pack, the discounts included).
  - [x] **In-game:** with `sdk.pack_path` set to the 7.2 pack, open the mall's crystal top-up tab;
    each crystal pack shows its USD price (the 60 crystal pack $0.99) instead of being hidden.
  - [ ] **In-game:** with `sdk.pack_path` set to the 7.2 pack, open the battle pass purchase page;
    the Gnostic Hymn, the Gnostic Chorus and the upgrade each show `$` and their `Tier_N` price
    (N dollars less a cent), and the crystal top-up tab still shows $0.99 for 60 crystals.
- `src/http/register.rs`: `GET` and `POST /account/register` (`Register`), 5 attempts per address
  (IPv6 per /64) per hour through bootstrap's `AddressLimiter`.
  - [ ] **In-game:** with `sdk.registration = "open"` and real Turnstile keys, create an account
    on `/account/register` in a browser after the Turnstile widget passes, then log in with it
    from the client; the avatar spawns.
- `src/http/shield.rs`: `POST {P}/mdk/shield/api/login` and `verify`, the older logins; the
  account carries both `id` and `uid`.
- `src/http/stubs.rs`: `STUBS` (each canned body, its methods and paths; `getAlertAnn` also under
  `/common/hk4eugc_global/`), `StubSet` with the
  `<static_dir>/<name>.json` overrides; the bodies are `static/<name>.json`.
  - [ ] **In-game:** start the 7.2 client against the all-in-one; it passes the title screen with
    no `FormatException` from `ConfigManager.OnGetComboConfig` in the client log and no
    HoYoPass `NetworkError`.
  - [ ] **In-game:** put an override `shield_load_config.json` with another `name` in
    `sdk.static_dir`, restart sdk; the client's login screen shows the new name.
- `src/http/turnstile.rs`: `Turnstile` siteverify client, `TurnstileError`, `read_siteverify`.
- `src/lib.rs`: `SdkError`, `start` (store, broker listeners, the `pack_path` pack loaded once
  for the price tiers and both wish pages, sweep, one node `Presence` per `sdk.regions` entry, the
  registration router, `http::router` and the wish history and details pages; a failing task
  stops only these) and `run` (`start` plus `health()`,
  then `http::unknown` for every route's wrong methods).
- `src/main.rs`: The binary entry point, bootstrap's `main` over `load_config` and `run`.
- `src/settings.rs`: `SettingKey`, `Settings` over the `setting` table (JSON values, 16 KiB).
- `static/free_pay.html`: The free top-up pay page, reporting `pay_ready` then `pay_success`
  through a hidden `uniwebview://` iframe.
- `static/gacha_details.html`: The wish details page, with `{{message}}`, `{{rates}}` and
  `{{items}}` placeholders.
- `static/gacha_record.html`: The wish history page, with `{{message}}`, `{{tabs}}`, `{{rows}}`
  and `{{links}}` placeholders.
- `static/register.html`: The registration form, with `{{message}}` and `{{turnstile_site_key}}`
  placeholders; Turnstile's widget is its only script.
- `tests/accounts.rs`: `Accounts` on in-memory SQLite, the sweep, and the `0002` and `0007`
  migrations applied to an older database file.
- `tests/audit.rs`: `Audit` retention on in-memory SQLite.
- `tests/broker.rs`: Every `G.sdk.*` rpc and both change topics on the in-process broker.
- `tests/fixtures/keys/password.der`: Test-only 2048-bit key from `openssl genpkey` (PKCS#8 DER).
- `tests/fixtures/turnstile.secret`: Test-only Turnstile secret file, with its trailing newline.
- `tests/http.rs`: The client routes through `router` on in-memory SQLite: logins, refusals,
  stubs, body limit, patch config, board, the free top-up pay chain.
- `tests/register.rs`: The registration routes against a local siteverify stand-in.
- `tests/settings.rs`: `Settings` put, list by prefix and delete.
- `tests/start.rs`: `start` registering with each region's node, a superseded presence stopping
  it, `/healthz` only under `run`.
