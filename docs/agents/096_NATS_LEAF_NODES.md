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
library's own `_INBOX`. There are no wildcard subscriptions, no JetStream and no KV.

What crosses the link:

- region to infra: `global.sdk.*` (token verify, account get, audit, settings, authkeys, plugin KV)
  and the replies to infra's requests;
- infra to region: sdk's and dispatch's presence with each region's node
  (`<region>.node.server.register` and `.heartbeat`), dispatch's gate poll
  (`<region>.node.server.list`, every 5 s), sdk's gacha history (`<region>.dbgate.gacha.list`), the
  `global.sdk.account.changed` and `global.sdk.setting.changed` fanouts;
- region to region: admin's `--region` calls, routed through infra's NATS.

Everything else stays in the region: dbgate, node logins and heartbeats of the region's own servers,
multi, `game.*`, `tunnel.open`. Infra's own clients subscribe to no regional subject but
`<region>.node.started`.

## Layout

- `resources/compose/infra-leaf.yml`: infra's `nats` loads `leaf.conf`, which includes `nats.conf`
  and adds `leafnodes` on 7422 with TLS (`NATS_LEAF_TLS` folder, `cert.pem` and `key.pem`),
  `no_advertise` and user `open_shen_leaf` with `NATS_TOKEN` as password (leaf authorization has no
  token field). Published on `NATS_LEAF_PORT`.
- `resources/compose/region-leaf.yml`: service `leaf` (NATS, region network only, so no other
  region's leaf answers to the name), same token and 10 MiB payload as infra, one remote
  `tls://open_shen_leaf:<NATS_TOKEN>@<NATS_HUB>` verified against `NATS_HUB_CA`. The servers reach it
  through `NATS_URL=nats://leaf:4222`, which copies made with `extends` inherit too. `node` waits for
  it to be healthy.
- Only NATS speaks TLS across hosts, so a private CA works; the servers' broker config needs no change.
- One account, no JetStream: no imports, exports or domains.

## Link down

The region keeps running on its leaf: saves, node, multi, tunnels, players already in the game.
What fails:

- every login: dispatch loses the region's gates after node's server TTL ("No gate available"),
  a gate cannot verify a token (`global.sdk.token.verify`) and a game cannot read the account
  (`global.sdk.account.get`);
- every `global.sdk` call: admin account commands, bans, permissions, audit appends, settings and
  the clock setting;
- sdk's gacha history page, cross-region admin calls;
- fanouts sent meanwhile (`account.changed`, `setting.changed`) are lost, not replayed.

On reconnect the leaf sends its interest again; sdk and dispatch register with node again.

## Tests

- Unit: `nats_max_payload_matches_the_broker_payload_limit` also reads the `leaf` config.
- CI: `docker compose config -q` on each base file with its leaf override.
- In-game: PLT-360 (real client through a leaf region).

## Progress

- [12-12-2026] (15:25:00) Headless run on this host: infra (`-p osleaf-infra`, leaf port 17422) and
  region `lf` (`-p osleaf-lf`) with both overrides and a test CA. The leaf linked over TLS; every
  region server connected to the leaf, only sdk and dispatch to the hub. An admin-created account
  logged in with the replay robot: sdk, dispatch, gate, `tunnel.open`, game `logged in (Loaded)`.
  Idle with one player: 38 messages a minute on the link, 272 on the leaf. With the link cut
  (hub up on another port), `server list` and `player status` still answered, `account get` gave
  "The SDK server is unavailable", the robot got "No gate available". On restore the leaf linked
  within a second and sdk and dispatch were listed again.
