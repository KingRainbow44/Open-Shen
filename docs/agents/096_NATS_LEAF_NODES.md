# Human - Regional NATS leaf nodes

Writer task in Open Shen (/home/kobed/Projects/open-shen). Human approved (2026-12-12): a regional NATS leaf-node option so each region's internal broker traffic (dbgate saves, node logins/heartbeats, multi, tunnel.open) stays in the region instead of crossing to the central infra NATS, and a region keeps working (for region-local subjects) if the link to infra drops. A code review found subjects are already region-prefixed (src/open-shen*/.../subject.rs:20,37,56: verify), so this should need no server code, only NATS config + compose + docs. Today: one `nats` service in resources/compose/infra-deploy.yml:71, every region points at it (region-deploy.yml:29, `NATS_URL`); the servers' broker config takes only `urls`, `credentials_file`, `token` (config.rs:49-53), TLS only via `tls://` URLs with system-trusted CAs.
Design first (short note in docs/agents/ per docs/agents/README.md, next free number): which subjects must reach infra (sdk/dispatch ⇄ node registration, account lookups, cross-region anything) vs stay local; leaf-node config (infra NATS gets a `leafnodes` listener; each region runs its own `nats` with a `leafnodes.remotes` to infra over TLS, servers connect to the local one); auth (token/credentials for the leaf link); what happens when the leaf link is down (which features fail: logins need sdk token verify via infra, so say so honestly); and whether subject exports/imports or JetStream domains are needed (probably not). Verify subject routing in code: grep the subject builders and every publish/subscribe.
Implement: an opt-in override, e.g. resources/compose/region-leaf.yml (region-side local nats + NATS_URL to it) and infra-leaf.yml (leafnodes listener, published only when asked), keeping the default single-NATS layout unchanged. Docs: a DEPLOYING.md section (formal register, no contractions) after "A region on another host", explaining when to use it and the TLS requirement for the leaf link (the leaf link crosses hosts; plain is unsafe). Validate locally with docker compose: an infra + one region on this host using the leaf option, confirm the region's servers register and a test login path works over the leaf (or at least `nats` shows the leaf connection and region subjects stay local: `nats sub`/server logs), without touching the running dev server on :8080 (use other ports/project names; check `docker ps` first; `docker compose down` your own projects only, `docker image prune -f` only). NOTE: other writers are editing resources/Dockerfile, image.yml, compose image names (feat/per-server-images) and DEPLOYING.md small sections; keep your changes additive. Worktree `git worktree add -b feat/nats-leaf-nodes ../open-shen-wt/nats-leaf-nodes main`. Signed commits per .claude/rules/commits.md (`git commit -S -F <file>`; Co-authored-by only if a hook names one). No `rm`, never clippy, cargo only via `bq run`, don't merge or push. Report design summary, commits, validation, and what fails when the leaf link is down. Under 300 words.

---

# Agent - Design

## Subject routing (verified in code)

`Subject::any`, `instance` and `partition` (`open-shen-transport/src/address/subject.rs`) put the
scope first: `<region>.<kind>...` for every regional kind, `global.<kind>...` for sdk and dispatch
(`ServiceKind::is_global`, `check_scope` refuses any other pairing). The NATS backend
(`broker/nats.rs`) publishes, requests and subscribes only on a `Subject`; replies go to the client
library's own `_INBOX`. There are no wildcard subscriptions, and no server uses JetStream or KV yet.

What crosses the link:

- region to infra: `global.sdk.*` (token verify, account get, audit, settings, authkeys, plugin KV)
  and the replies to infra's requests;
- infra to region: sdk's and dispatch's presence with each region's node
  (`<region>.node.server.register` and `.heartbeat`), dispatch's gate poll
  (`<region>.node.server.list`, every 5 s), sdk's gacha history (`<region>.dbgate.gacha.list`), the
  `global.sdk.account.changed` and `global.sdk.setting.changed` fanouts;
- region to region: admin's `--region` calls, refused for a leaf region by its permissions.

Everything else stays in the region: dbgate, node logins and heartbeats of the region's own servers,
multi, `game.*`, `tunnel.open`. Infra's own clients subscribe to no regional subject but
`<region>.node.started`.

## Layout

- Broker login: `[broker.nats]` takes `user` and `password` besides `token` and
  `credentials_file`, at most one of the three (none for an open NATS). Every shipped stack logs
  in as `open_shen` with `NATS_TOKEN` as the password; the variable keeps its name so env files
  carry over, but a server image older than this change refuses the new keys.
- `resources/compose/infra-deploy.yml`: infra's `nats` puts that user in account `infra`, the
  single-NATS default as well.
- `resources/compose/infra-leaf.yml`: infra's `nats` starts through a script that writes
  `leaf-accounts.conf` from `NATS_LEAF_USERS`, then loads `leaf.conf`: `nats.conf`, the generated
  accounts (NATS keeps the last `accounts` block, so it replaces the one in `nats.conf`) and a
  `leafnodes` listener on 7422 with TLS (`NATS_LEAF_TLS` folder, `cert.pem` and `key.pem`),
  `no_advertise`, published on `NATS_LEAF_BIND:NATS_LEAF_PORT`. No second NATS process, no extra
  hop.
- `resources/compose/region-leaf.yml`: service `leaf` (NATS, region network only, so no other
  region's leaf answers to the name), same 10 MiB payload as infra, user `open_shen` with the
  region's own `NATS_TOKEN`, one remote `tls://leaf_<REGION>:<NATS_LEAF_PASSWORD>@<NATS_HUB>`
  verified against `NATS_HUB_CA`. The servers reach it through `NATS_URL=nats://leaf:4222`, which
  copies made with `extends` inherit too. `node` waits for it to be healthy.
- Only NATS speaks TLS across hosts, so a private CA works.

## Leaf auth

One user per region, `leaf_<region>`, with its own password, set on infra as `NATS_LEAF_USERS`
(`REGION:PASSWORD,...`) and on the region as `NATS_LEAF_PASSWORD`. Passwords are lowercase hex,
32 characters or more, since they sit unquoted in the NATS config and in the remote URL. The start
script refuses a bad pair (region not a word, `global`, `hub` or `infra`, password not hex or
short). The listener has no `authorization` of its own, so a leaf logs in with an account user.

NATS 2.15 refuses `permissions` on users of a `leafnodes { authorization }` block ("unknown field
permissions", tested), so the limits are account boundaries instead (human, 2026-12-12: broker
user and password rather than a second NATS):

- `infra`: sdk, dispatch and every server on infra's NATS. `jetstream: enabled`. Exports as
  services the sdk calls in `catalogue::sdk::REGION_RPCS` (`token.verify`, `account.get`,
  `account.get_many`, `authkey.issue`, `setting.list`, `setting.put`, `audit.append`,
  `audit.list`) under
  `global.sdk.`, and `global.<sdk|dispatch>.plugin.msg`, `.plugin.cast` and `.*.plugin.msg`.
  Exports `sdk::REGION_TOPICS` (`global.sdk.account.changed`, `global.sdk.setting.changed`) as
  streams. Imports from each region `<region>.>` as a service and
  a stream, and `$JS.<region>.API.>` as a service.
- `region_<region>`: the leaf user only. Exports `<region>.>` (service and stream) and
  `$JS.<region>.API.>` to `infra` alone; imports every export of `infra` above. Left out: the
  admin-grade sdk calls (account create, permissions, bans, deletes, API keys), sdk's and
  dispatch's `plugin.admin`, the `plugin.kv` fanout, `authkey.verify` and `plugin.kv.call`. No JetStream
  at the hub: the region's JetStream is its leaf's, and an enabled account would let the region
  fill infra's disk.

Replies ride the service imports' own reply mapping, so no `_INBOX` import is needed. A region
therefore cannot send to or read another region, forge a fanout or answer sdk's calls.

sdk checks too, so a hand-edited import list cannot open the rest: NATS stamps a request that
crosses into `infra` through a service import with `Nats-Request-Info` (`acc`), replacing any
copy the leaf sent (2.15 `processServiceImport`). sdk refuses a request carrying one unless the
account is `region_<name>`, the envelope's scope is that region and the rpc is in
`REGION_RPCS`; its `setting.put` writes only `clock/<name>` and `maintenance/<name>`. Requests
within one account carry no header, so the single-NATS layout and the all-in-one are unchanged.
A leaf region's admin and in-game permission commands lose the admin-grade calls; DEPLOYING
points them at a region on infra's host. The admin CLI's `--region` to another region reaches
nothing from a leaf region; DEPLOYING says to use the target's own admin or one on infra's host,
whose `infra` account imports every leaf region.

## Exposure

`NATS_LEAF_BIND` defaults to `0.0.0.0`: the listener exists for regions on other hosts, so a
loopback default would make the override do nothing until set, and TLS plus per-region passwords
guard it. Docker's published ports skip ufw and firewalld; DEPLOYING says so and points to the
bind address or a provider firewall.

## JetStream

Enabled for the scale-out plan (095, 3.0 and 3.11); no server uses it yet, and the broker's
`jetstream_domain` option belongs to that work.

- Infra's `nats` (also the default single-NATS layout): `jetstream { domain: hub, store_dir:
  /data }` in volume `nats-js`. Each region's `leaf`: domain `<REGION>` in volume `leaf-js`.
  Both capped by `NATS_JS_MAX_FILE` (`10G`) and `NATS_JS_MAX_MEMORY` (`512M`).
  Health checks use `/healthz?js-enabled-only=true`.
- Region buckets (node, multi, leases) live in the region's domain on its leaf; global buckets
  (`global_limits` and later ones) in `hub`, used by sdk and dispatch. A region never opens a
  bucket in another domain, so its account imports no `$JS.hub.API.>`. Infra reaches a region's
  domain through the `$JS.<region>.API.>` import.
- A single-NATS deployment has one domain, `hub`, for both: every bucket of every region, kept
  apart by the region in the bucket name.

## Link down

The region keeps running on its leaf: saves, node, multi, tunnels, players already in the game.
What fails:

- every login: dispatch loses the region's gates after node's server TTL ("No gate available"),
  a gate cannot verify a token (`global.sdk.token.verify`) and a game cannot read the account
  (`global.sdk.account.get`);
- every `global.sdk` call: admin account commands, bans, permissions, audit appends, settings and
  the clock setting;
- sdk's gacha history page, cross-region admin calls;
- fanouts sent meanwhile (`account.changed`, `setting.changed`) are lost, not replayed: a ban
  made during the outage never reaches the region's gates and games. 095 tracks the fix (3.12).

On reconnect the leaf sends its interest again; sdk and dispatch register with node again.

## Tests

- Unit: `nats_max_payload_matches_the_broker_payload_limit` also reads the `leaf` config; transport
  `config` tests for `user` and `password` (parsed together, refused alone or next to another
  login with the error text, never printed); `request_account` header parsing; sdk's
  `account_refusal` and `may_put` for region accounts;
  `every_leaf_region_imports_exactly_what_the_catalogue_says_it_needs` runs the accounts script
  and compares each region's imports with `REGION_RPCS`, `REGION_TOPICS` and `PluginTarget`.
- CI: `docker compose config -q` on each base file with its leaf override.
- In-game: PLT-362 (real client through a leaf region).

## Progress

- [12-12-2026] (15:25:00) Headless run on this host: infra (`-p osleaf-infra`, leaf port 17422) and
  region `lf` (`-p osleaf-lf`) with both overrides and a test CA. The leaf linked over TLS; every
  region server connected to the leaf, only sdk and dispatch to the hub. An admin-created account
  logged in with the replay robot: sdk, dispatch, gate, `tunnel.open`, game `logged in (Loaded)`.
  Idle with one player: 38 messages a minute on the link, 272 on the leaf. With the link cut
  (hub up on another port), `server list` and `player status` still answered, `account get` gave
  "The SDK server is unavailable", the robot got "No gate available". On restore the leaf linked
  within a second and sdk and dispatch were listed again.
- [12-12-2026] (20:50:00) Review fixes: per-region leaf users through `nats-edge`, `NATS_LEAF_BIND`,
  JetStream on infra and each leaf. NATS-only run on this host (`-p osleaf-infra`, `osleaf-lfa`,
  `osleaf-lfb`, edge on 172.17.0.1:17422, test CA; no server images built): both leaves linked
  over TLS as `leaf_lfa` and `leaf_lfb` into accounts `region_lfa` and `region_lfb`; a wrong
  password got "Authorization Violation". From `lfa`, a publish to `lfb.game.x` reached neither
  infra nor `lfb`, a forged `global.sdk.account.changed` did not reach infra, and `lfb`'s
  `token.verify` request never reached `lfa`; `lfa` and `lfb` still got sdk's replies and infra's
  `account.changed`, and infra's request to `lfa.node.server.list` was answered. `/jsz` showed
  JetStream in domain `hub` on infra and `lfa` on the leaf; infra reached `--js-domain lfa` and
  `lfb`, `lfa` reached neither `hub` nor `lfb`. The plain `infra-deploy.yml` NATS came up healthy
  with domain `hub`. The server login path over the leaf was not run again.
- [12-12-2026] (21:06:00) `nats-edge` replaced by accounts on infra's own NATS and the broker's
  `user` and `password` (human's choice). NATS-only run as before, every client logging in as
  `open_shen`: both leaves linked into `region_lfa` and `region_lfb`, a wrong leaf password and
  the old token login got "Authorization Violation"; `lfa`'s publish to `lfb.game.x` reached
  neither infra nor `lfb`, its forged `account.changed` did not reach infra, `lfb`'s
  `token.verify` never reached `lfa`; sdk replies, infra's `account.changed`, infra's request to
  `lfa.node.server.list` and a topic from infra to `lfa` all passed, with no duplicate on infra.
  `/jsz` showed domains `hub` and `lfa`; infra reached `--js-domain lfa` and made a KV bucket
  there, `lfa` reached neither `hub` nor `lfb`. The plain `infra-deploy.yml` NATS took the
  `open_shen` login with domain `hub`. The server login path was not run.
- [12-12-2026] (21:45:00) Re-review fixes: region accounts import only `REGION_RPCS`,
  `REGION_TOPICS` and the plugin messages; sdk refuses other-account requests outside them;
  `NATS_LEAF_PASSWORD` as a Compose secret; the leaf override sets every server's broker URL;
  JetStream caps. NATS-only run (`-p osfix-infra`, `osfix-lfa`, leaf port 172.17.0.1:17422):
  the leaf linked; a request from the leaf to `account.get` and to `audit.append` with a forged
  `Nats-Request-Info: {"acc":"infra"}` reached infra stamped `{"acc":"region_lfa"}`;
  `account.ban`, `account.set_permissions`, `account.create`, `api_key.create` and
  `global.sdk.1.plugin.admin` got no responders; `lfb.game.x` and a forged `account.changed`
  from `lfa` did not reach infra; `leaf_lfb` with a wrong password got "Authorization
  Violation". The password was in neither `docker compose config` nor the leaf's environment.
  sdk itself was not run; its refusal is covered by unit tests.
