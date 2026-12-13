# Human - Operator signatures for leaf region account calls

Build a new feature in Open Shen, design first. Worktree `/home/kobed/Projects/open-shen-wt/sdk-operator-signatures`, branch `feat/sdk-operator-signatures` (from main 9dc773cf0).

**Problem.** The sdk refuses account-wide RPCs (create/ban/unban/delete/reactivate accounts, permission changes, API keys, other settings, sdk plugins) from a region's NATS account (`region_<name>`, leaf regions). It decides by NATS account only: `src/open-shen-sdk/src/broker.rs` `account_refusal` and `sdk::REGION_RPCS`. So on a leaf region, the admin CLI (via the region's admin server), the game server console and in-game commands can't run them, and the deployment needs a hidden region on the infra host (`ops`) just for admin work. Read `docs/wiki/DEPLOYING.md` "Regional NATS (leaf nodes)" and "Admin calls to another region", `docs/agents/096_NATS_LEAF_NODES.md`, `docs/wiki/ADMINISTRATION.md` (CLI, accounts, permissions, API keys) and the admin crate (`src/open-shen-admin`, `TokenAuth`), game command paths that call sdk account RPCs, and how the sdk issues/stores login tokens.

**Decision (Kobe, binding).** Token validation: the caller's account login token signs the request. The admin server (and the game server for in-game commands) takes the operator's login token, signs the account RPC with it, and passes the signature along; the sdk, which issued and holds that credential, verifies the signature, resolves the account, checks that account's permission nodes for the operation, and only then serves the RPC even though it came from a region account. Unsigned calls from region accounts keep today's rule. The token itself is never sent over NATS, only the signature.

**Design doc first** (`docs/agents/097_OPERATOR_SIGNATURES.md`, per `docs/agents/README.md` and `.claude/rules/testing.md` step 1). Settle and write down, with real names from the code:
- which token (the account login/session token the sdk issues), how the sdk can verify an HMAC when it may store only a hash (e.g. key = a derivation of the token both sides can compute; say what a DB leak would allow);
- the signed payload: operation, canonical encoding of the request bytes, target region, sender's region, timestamp, nonce; replay protection (time window + nonce cache that works across several sdk copies, e.g. the existing `global_limits` KV or a new bucket); clock skew allowance;
- how the CLI gets a login token (a `cli login` that reads the password from stdin and stores the token locally with 600 perms? via the admin server, which then needs a password-login RPC a region may call?), and how the admin server receives it from the CLI per request (ADMIN_TOKEN still authenticates the CLI to the admin server for region-local commands);
- in-game commands: whether the game server already holds the player's login token or a derived key after gate login, and if not, how it gets one; console commands (no account) stay refused on leaf regions unless the design gives the console a way to act as an account; say which;
- permission check on the sdk side (same nodes as today's `admin.*` / command nodes), audit log entry naming the signing account and the relaying region;
- the honest limit: a compromised region host sees tokens of operators who use it (the admin server holds the token to sign; the game holds in-game sessions), so it can forge calls for those accounts until the token expires or is revoked. Name the token lifetime and revocation (logout, password change, ban) that bound it.
- which parts get unit tests (signature encode/verify golden vector, replay/skew rules, permission resolution, `account_refusal` with a valid/invalid/expired/replayed signature) and which get in-game checks in `docs/CATALOGUE.md` (in-game `ban` from a leaf region; mark unticked).

Stop after the design doc and its commit, and send me (SendMessage to `main`) a 10-line summary of the decisions plus any open question you can't settle from the code. Wait for my go before writing tests and code. After the go: tests first with `todo!()` stubs (watch them fail), then implementation, docs (`ADMINISTRATION.md`, `DEPLOYING.md` leaf sections, `CONFIGURATION.md` for any new keys), CATALOGUE/CHECKLIST lines in sorted position.

Rules: all cargo through `bq run` (build-queue skill), never clippy; gate = `cargo fmt --all --check` + tests of touched crates. No `rm` (python shutil), no docker prune; you may `docker run --rm` your own `nats:2.15-alpine` for JetStream tests. Signed commits (`git commit -S -F <msgfile>`), subjects per `.claude/rules/commits.md`; if the commit hook denies for a trailer, add exactly the line it names. Never push. Comments per `.claude/rules/comments.md`. Never name reference projects or the official server in code, comments or docs. Don't end your turn while a build or test runs.

---

# Agent - Design

## What the code does today

- sdk's `answer` (`src/open-shen-sdk/src/broker.rs`) takes `Request::nats_account`, set only for a
  request that crossed in through a service import (`Nats-Request-Info`). `account_refusal` lets
  `region_<name>` in for its own region and `sdk::REGION_RPCS` only. Inside the `infra` account
  sdk trusts the sender kind column alone: it never knows who the operator is. The admin server
  and the game check permissions before they call.
- The leaf accounts (`infra-leaf.yml`) import only `REGION_RPCS`, `REGION_TOPICS` and the plugin
  messages, so the admin-grade calls get no responders at the NATS level before sdk sees them.
- Account calls a region makes, all through `AdminRouter` (`crates/open-shen-transport/src/admin/router.rs`):
  `create` (`account.create`), `write_permissions` (`account.get`, then
  `account.set_permissions`), `replace` (`account.replace_permissions`), `ban_account` and
  `account_standing` (`account.ban|unban|delete|reactivate`), `issue_api_key`, `list_api_keys`,
  `delete_api_key` (`api_key.*`), `put_maintenance` and `put_clock` (`setting.put`). The admin
  server reaches them through its gRPC methods; the game only through `account_call` in
  `crates/open-shen-command-dispatch/src/dispatch.rs` (`permission set|replace`, chat or
  console). There is no in-game `ban` command: account bans exist only as the CLI's `account ban`.
- Tokens (`src/open-shen-sdk/src/accounts/token.rs`): the client holds `TokenSecret`, 32
  alphanumerics; sdk stores only `TokenHash`, the hex SHA-256, as `account_token.token_key`, with
  an index on `(account_id, kind)`. Kinds in use: `Session` (password login, 30 days), `Combo`
  (gate login, 1 day, reused on reconnect), `WebSession` (`/api/v1`, 7 days), the one-time kinds.
- A password change ends `ENDED_BY_A_NEW_PASSWORD` (sessions, combos, web sessions and more), a
  delete ends `REVOKED_ON_DELETE`, a ban ends only authkeys (the gate refuses the combo instead).
- The gate keeps the combo token in `Issued` for reconnects; the game never sees it. The gate
  opens each game session with `TunnelSessionOpen` over the tunnel (TLS across hosts).

## Token

A new kind, `TokenKind::Operator` (code 10), for the CLI, and the existing `Combo` for in-game
commands. sdk accepts a signature from these two kinds only.

- `Operator` is issued by a new sdk HTTP route (below), lives `[sdk] operator_token_ttl_secs`
  (default 43 200, 12 hours) and is never a game login. A dedicated kind keeps a device's 30-day
  game `Session` from ever signing admin calls, and gives the CLI its own lifetime and logout.
- `Combo` covers in-game commands: the gate already holds it for the whole session.

### Key

`K = SHA-256(token secret)`, 32 raw bytes: the stored `token_key`, hex-decoded. The signer
computes it from the secret, sdk from its row. No new column, no migration but the kind code.

A DB read leak gives every live `K`, so whoever also holds a region's leaf credentials can sign
as any operator or player whose token is live, until it expires. The same leak already exposes
every account row and permission set; a write leak needs no signature at all. Peppering `K` with
an sdk secret would close this, but then only sdk could compute `K` and would have to send it to
the gate for combos, over NATS. Not done.

### Finding the token

The proof names the account and the kind, never the token: anything derived from `token_key`
would leak `K`. sdk lists the account's live rows of that kind (new `Store::tokens(account,
kind)`, served by the existing index, all three backends) and tries each `K` with a constant-time
compare. A forged proof costs one indexed read plus one HMAC per live token, under the existing
in-flight bound.

## Signed payload

On the wire: a new `Envelope` field, `OperatorProof operator = 9`, set by a new
`Broker::request_signed` only. Replies never carry it (`own_header` builds a fresh header), and
`Context` does not hold it, so a handler that forwards a context cannot forward a proof.

```proto
message OperatorProof {
  uint32 account_id = 1;
  uint32 token_kind = 2;   // the store's TokenKind code: 2 combo, 10 operator
  fixed64 issued_at_ms = 3;
  bytes nonce = 4;         // 16 random bytes
  bytes mac = 5;           // 32 bytes, HMAC-SHA256
}
```

The MAC covers a fixed binary layout, so no field can be shifted into another:

```text
"open-shen-operator-v1" 0x00
u16be len, subject          "global.sdk.account.ban": scope, kind and operation
u16be len, sender region    the envelope's sender_region, "eu"
u8  token kind
u32be account id
u64be issued_at_ms
16  nonce
32  SHA-256 of the body     the request's protobuf bytes exactly as sent
mac = HMAC-SHA256(K, input)
```

- Canonical body encoding: the bytes on the wire, not a re-encode. `Service::next` already holds
  the body slice; when a proof is present it hashes it and hands sdk an `OperatorClaim` (the proof
  plus the input above) on `Request::operator`, next to `nats_account`. A protobuf version skew
  between region and sdk cannot break a signature this way.
- Target region: every signed subject is `global.sdk.*`, so the subject is the target. A call
  about a region (`maintenance/<region>`) names it in the body, which the hash covers.
- Sender region: sdk already requires it to equal the account's `region_<name>`; signing it too
  means a captured signature replays from no other region.
- `issued_at_ms` is the wall clock (`UnixMillis::now()`), never a region's shifted
  `clock/<region>` game time.

Code: `crates/open-shen-transport/src/wire/operator.rs` (`OperatorKey` with `K`, account and kind,
redacted `Debug`, zeroized on drop; `signing_input`, `sign`, `OperatorClaim::verify`). `hmac` and
`sha2` are workspace dependencies already.

### Replay and skew

- Window: sdk accepts `|now - issued_at_ms| <= 60 s` (`OPERATOR_SKEW`). NTP keeps hosts well
  inside it; outside it the refusal names the skew.
- Nonce: after the MAC checks, sdk creates `<account>.<nonce hex>` in a new KV bucket
  `global_operator_nonces` (TTL 5 minutes, more than twice the window, capped like the other sdk
  buckets). `Kv::create` fails on an existing key in every sdk copy at once, so a replay is
  refused across copies. A separate bucket keeps a signing flood from filling `global_limits`
  and breaking login throttling.
- Fail closed: no bucket at start, or a KV error, refuses signed calls ("unavailable"); unsigned
  calls are untouched.
- Order: window, MAC, nonce, then standing and permissions. A refused permission still spends
  the nonce.

## Where signing happens

### Admin CLI and admin server

- `open-shen-cli login <username>` reads the password from stdin and posts it to sdk's public
  URL (`--sdk`, `OPEN_SHEN_SDK_URL`), new route `POST /operator/login`
  (`{username, password}` to `{account_id, token, expires_at_ms}`). The route runs the password
  check with the login limiter like `/api/v1/login`, is always on (no `[sdk.frontend]` needed;
  Caddy already sends every non-dispatch path to sdk), and refuses an account that holds none of
  the signed operations' nodes. The password never touches a region host or NATS. The CLI gains
  `reqwest` (workspace) for it.
- The CLI writes `account_id:token` and the expiry to `OPEN_SHEN_OPERATOR_FILE`, default
  `$XDG_CONFIG_HOME/open-shen/operator` (`~/.config/...`), created with mode 0600.
  `OPEN_SHEN_OPERATOR_TOKEN` overrides the file, for the compose `cli` service, which also gets a
  named volume for the file. `open-shen-cli logout` posts `POST /operator/logout` (deletes that
  row) and removes the file.
- Every CLI call with a live token adds gRPC metadata `x-operator-token: <account_id>:<token>`.
  `ADMIN_TOKEN` stays the bearer and still decides what the admin server lets through
  (`TokenAuth` unchanged); an expired file is skipped with a warning.
- The admin server's interceptor parses the header into an `OperatorKey` (hashing the token and
  dropping it), and each method uses `self.router.signed_by(key)`. `AdminRouter` gains
  `operator: Option<Arc<OperatorKey>>`; its sdk asks go through one helper that signs when a key
  is set and the operation is in `sdk::SIGNED_RPCS`. The token lives only for the request.

### In-game commands

- The game holds neither the combo nor a key today. The gate adds `bytes operator_key = 9` (`K`
  of the session's combo) to `TunnelSessionOpen`, region-local over the tunnel, sent again on
  every transfer. The game keeps it on `OnlineEntry`.
- The dispatcher asks a new `Hooks::operator(caller)` for a `Caller::Player` line and runs the
  line's account call on `router.signed_by(key)`.
- A combo is valid for 1 day from issue. A player online past that gets "log in again" on a
  signed call; no refresh path.

### Console

Stays refused on a leaf region: `Caller::Console` has no account. The refusal points at
`open-shen-cli login`. A console that acts as an account would need a token on the game host
anyway, which is what the CLI already does.

## sdk side

`sdk::SIGNED_RPCS` (new, `catalogue.rs`): `account.create`, `account.set_permissions`,
`account.replace_permissions`, `account.ban`, `account.unban`, `account.delete`,
`account.reactivate`, `api_key.create`, `api_key.list`, `api_key.revoke`, `setting.put`.
`infra-leaf.yml`'s accounts script imports `REGION_RPCS` and `SIGNED_RPCS`, so the NATS
boundary no longer stops these; sdk's check is the only gate for them, and the deploy test keeps
the import list equal to the catalogue. `authkey.verify` and `plugin.kv.call` stay unimported:
they are service calls, never an operator's.

`answer` for a request from `region_<name>` (today's region and sender checks first):

1. Unsigned, or the operation outside `SIGNED_RPCS`: today's rule.
2. Signed: window, MAC against the account's live `Operator` or `Combo` rows, nonce, then the
   account's standing (`check_active`: not banned, not deleted).
3. Permissions of the signing account (its stored set), then the sender kind column as today:

| Operation | Needs |
|---|---|
| `account.create` | `admin.account.create`; `check_grant(signer, granted, empty)` |
| `account.set_permissions` | `admin.account.permissions` or `.set`; `check_grant(signer, granted, current)`, current read by sdk |
| `account.replace_permissions` | `admin.account.permissions` or `.replace`; `check_grant(signer, to, from)` |
| `account.ban`, `account.unban` | `admin.account.ban` |
| `account.delete`, `account.reactivate` | `admin.account.delete` |
| `api_key.create` | `admin.api_key.create` and a set covering `*` |
| `api_key.list` | `admin.api_key.read` |
| `api_key.revoke` | `admin.api_key.revoke` |
| `setting.put` | own `clock/` and `maintenance/` unsigned as today; `maintenance/<any region>` with `admin.region.maintenance` |

   The nodes are `AdminNode` and `check_grant` from `crates/open-shen-transport/src/admin/nodes.rs`,
   the same the admin server and the router check, so the two sides never drift. The guard runs
   in sdk against what sdk stores, not against the set the region claims.
4. sdk appends its own audit row for every verified signature, served or refused: caller
   `account <id> (<username>) via <kind> <server id>`, op the operation, region the relaying
   region, outcome. A proof that fails verification gets a throttled `warn!`, not a row, so a
   compromised region cannot flood the audit table. The region's own row (`token ops`, `player
   <uid>`) is still written by the router as today.

Shape: `Listeners::add_signed(operation, callers, rpc, authorize, handle)`, where `authorize`
gets the signer's row and the request and returns the refusal or `None`; the set and replace
guards read the current set there. `account_refusal` gains the verified signer (or the claim's
refusal) as an argument.

## Honest limit

A compromised region host can sign as every operator who uses it, for as long as their token
lives:

- the admin server receives the operator token on every CLI call (and the token file sits on the
  host when the CLI runs there): up to 12 hours (`operator_token_ttl_secs`) per login;
- the gate holds every connected player's combo, the game its `K`: up to 1 day from the combo's
  issue, for players whose accounts hold admin nodes.

It cannot sign for anyone who never used it. Revocation ends it at once, since sdk reads the rows
per call: `open-shen-cli logout` (that operator token), a password change (`Operator` joins
`ENDED_BY_A_NEW_PASSWORD`), a delete (`Operator` joins `REVOKED_ON_DELETE`), a ban (rows stay, but
`check_active` refuses the signer) or removing the account's admin nodes. Today a compromised
leaf region can do none of these calls; after this change it can, within those bounds.

Signing in the CLI instead of the admin server would keep the token off the region host, but the
router builds the sdk requests itself (`write_permissions` reads the current set first), so the
CLI cannot know the bytes. The decision stands: the admin server signs.

## Tests

Unit (tests first, against `todo!()` stubs):

- transport `wire::operator`: `the_signing_input_matches_the_golden_bytes` and
  `the_mac_matches_the_golden_vector` (fixed token, nonce, time, subject, region, body; the
  expected HMAC computed independently with Python's `hmac` when the test is written);
  `a_changed_subject_region_account_kind_time_nonce_or_body_fails_verification`;
  `an_envelope_without_a_proof_keeps_its_golden_bytes`, `a_proof_round_trips_through_the_envelope`;
  `a_reply_never_carries_the_requests_proof`; `the_operator_key_never_shows_in_debug_output`.
- sdk: `a_signature_inside_the_skew_is_accepted_and_one_past_it_refused` (plus and minus 60 s
  and 1 ms past); `a_replayed_nonce_is_refused` (memory KV, two `Accounts` on one bucket for two
  copies); `a_nonce_store_failure_refuses_the_signed_call`;
  `an_expired_logged_out_or_session_kind_token_signs_nothing`; `a_banned_or_deleted_signer_is_refused`;
  `each_signed_operation_needs_its_nodes` (the table above);
  `the_grant_guard_runs_against_the_stored_sets`; `api_key_create_needs_a_signer_holding_every_permission`;
  `account_refusal` with a valid, a bad-MAC, an expired, a replayed and an unsigned request, and
  a signed `plugin.kv.call`; `a_verified_signature_writes_an_audit_row_naming_account_and_region`;
  `operator_login_issues_an_operator_token_and_logout_ends_it`,
  `operator_login_refuses_an_account_without_admin_nodes`;
  `a_password_change_or_delete_ends_operator_tokens`.
- data: `Store::tokens` lists only live rows of the kind (each backend's existing token tests).
- admin: `the_operator_header_becomes_a_signing_key_and_the_token_is_dropped`,
  `a_malformed_operator_header_is_refused`.
- cli: `login_writes_the_token_file_with_mode_0600`, `the_operator_env_var_overrides_the_file`,
  `an_expired_token_file_is_not_sent`.
- open-shen: `every_leaf_region_imports_exactly_what_the_catalogue_says_it_needs` extended to
  `SIGNED_RPCS`.

Wiring with no unit test: the gate's `operator_key`, the game's `OnlineEntry` field and the
dispatcher hook.

In-game, `docs/CATALOGUE.md`, new **PLT-368** under 14.19, all unticked:

- On a leaf region: `open-shen-cli login` as an account holding `admin.account.ban`, then through
  the leaf region's admin `account ban <id>` of an account that is logged in; that player is
  kicked with the ban notice, and `audit list` shows sdk's row naming the signer and the region.
- After `open-shen-cli logout`, the same call is refused.
- On a leaf region, a player holding `admin.account.permissions.set` sends the Server contact
  `permission set <id> command.give`; it succeeds and the target can `give`.
- On a leaf region, the game console's `permission set` is still refused.

PLT-362's second check expects the in-game `permission set` to fail on a leaf region; it is
reworded to the console case above.

## Open questions

1. No in-game `ban` command exists. The in-game check uses the CLI's `account ban` on a leaf
   region (player kicked) and the in-game `permission set`. Should an in-game account `ban` be
   added?
2. sdk plugins (`global.sdk.<id>.plugin.admin`) are served by the plugin host, which has no
   account access, and dispatch's by a process with no token store. Proposed: left out of this
   change, still refused on leaf regions.
3. Login over sdk's public HTTP (new `/operator/login`, CLI gains `reqwest`, the operator machine
   must reach sdk's URL) rather than a password RPC through the admin server, which would put the
   password on the region host and NATS. Proposed: HTTP.
4. A dedicated `Operator` kind with a 12-hour default rather than signing with the 30-day game
   `Session`. Proposed: dedicated.

## Answers (human, 12-12-2026)

1. No in-game `ban` command; the in-game checks use the CLI's `account ban` through a leaf region
   and the in-game `permission set`.
2. sdk and dispatch plugin admin stay out, still refused on leaf regions.
3. Login over sdk's HTTP `/operator/login`, behind the failed-login limiter.
4. A dedicated `Operator` kind.

Also asked: sdk creates the nonce bucket at start, and `deploy_files` pins `SIGNED_RPCS` against
the leaf accounts script as it pins `REGION_RPCS`.

## Built as

- A signature only adds rights. One that fails (window, MAC, nonce, standing) or whose account
  lacks the nodes leaves the request under the unsigned rule, and the refusal text names why. A
  region's own maintenance window therefore still goes through with an expired operator token.
- `setting.put` is signed only for `maintenance/<region>`; any other key stays unsigned.
- sdk's audit row: caller `account <id>` (so `audit list --caller` finds it), region the relaying
  region, line `signed by <name>, relayed by <kind> <id>`.
- An account without an operator node gets the wrong password's answer from `/operator/login`.
- The nonce key is `<account>.<nonce hex>` in `global_operator_nonces`, TTL 5 minutes, opened
  capped by `[sdk] limits_max_bytes` beside the other buckets.
- The CLI keeps `<account>:<token> <expires ms>` in its file; `OPEN_SHEN_OPERATOR_TOKEN` takes
  `<account>:<token>`. The compose `cli` service keeps the file in volume `cli-operator`.
- A combo token signs only `account.set_permissions` and `account.replace_permissions`.

## Progress

- [12-13-2026] (00:52:00) Implemented with tests written first against `todo!()` stubs and seen
  failing for transport, data, sdk accounts and broker, the sdk HTTP routes, admin, CLI and
  `deploy_files`; the gate, game and dispatcher wiring has no unit test of its own beyond the
  gate's `session_open`. In-game checks recorded as PLT-368, unticked.
