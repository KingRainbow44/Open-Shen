# Human - Component Design Session

This is a one-on-one agent-to-human design session. The final artifact will be a set of agent documents in `docs/agents` which are referenced in `docs/agents/000_INIT.md` to build out the various components of Open Shen.

The most important bases are `Starlight` (which this project is scaffolded based on), `hk4e-sources` (which acts as a full framework for the server), and `Grasscutter` (which is the first/original reimplementation). The goal is to build Open Shen like how Starlight was beginning to be built. Each part is a component that contributes to the 'wholes' in `src`. The layout is: `src` contains the 'server binaries' while `crates` contains the underlying code.

Here is an explaination of each component, if you are unfamiliar:
- dbgate: The centralized database for a given server region
- dispatch: The gate server load balancing component
- game: The server processing game events & logic
- gate: The KCP/UDP/IP frontend for clients to connect to the game server (also functions as a bridge/reverse proxy)
- multi: A companion server to gate/game assisting with multiplayer connections
- sdk: A RESTful frontend for clients to interact with other services
Each component can be found in more detail in `hk4e-sources`.

Starlight uses C#'s dependency injection practice to modularize each of these components and combine them into a single host. We are not doing that here. Each server is meant to be run separately. Docker Compose makes it easy for a developer to spin up the entire project at once. What connects them is a *message broker*. In Starlight, this was done in-memory because it was all on a single host. For Open Shen, it makes sense to abstract it and allow transports to be implemented. For production servers, `nats.io` seems to be the best way to do this. For development/single-server hosts, multiple shared sockets/pipes makes sense for this.

The rest of dividing the underlying game logic into components was never decided. That is what you are here to figure out today. This is the primary goal. You are free to ask and clarify about anything else as you go.

---

# Agent - Architecture

This file is the contract every other plan in this folder builds on. When a plan and this file
disagree, this file wins and the plan is out of date. Decisions marked **(human)** were made by the
human in the design session of 2026-11-15/16 or in their answers to the plans' open questions;
decisions marked **(agent)** were delegated and can be reopened by the human.

## 1. Decisions

### Standing principles

The human's answers to the plans' open questions set six rules **(human)**. They apply wherever a
plan does not spell a detail out, and section 6 builds its reference order on them.

1. Official 3.4 behaviour (hk4e-sources) beats AstaPS, Grasscutter and Starlight, and beats a
   plan's own invented defaults. A check against the 7.2 client is the tie-breaker.
2. A client-side value or behaviour is recovered from the 7.2 client (runtime inspection or static
   analysis), with the best reference value as a fallback, and verified in-game. An unknown value
   never blocks a feature: recover it, else use a configurable fallback.
3. Anything stricter than the official server (extra validation, caps, anti-cheat, recompute) is
   built, behind a config switch that is off by default. Security boundaries of Open Shen's own
   infrastructure (TLS, signatures, permission guards, rate limits) are on by default.
4. "Later" is "now": capability a plan would defer (operator control at runtime, durability,
   partitioning, typed parsing, hooks, metrics) is designed now, unless the human deferred it:
   MySQL and MongoDB come after M6; individual activities, UGC and recharge stay stubs.
5. Per-version facts live in the protocol repository. Mixed-version and mixed-build deployments
   keep working.
6. Post-3.4 behaviour with no official source (quest condition and exec types, watcher triggers,
   the newer gacha rule, activity type codes) is recovered from the 7.2 client and data where
   unambiguous and marked as recovered. What cannot be recovered is reported, never guessed.

### Servers and deployment

- **(human)** Each server is its own process. The servers are `sdk`, `dispatch`, `gate`, `node`,
  `game`, `dbgate`, `multi` and `admin`, plus the `cli` tool. `node`, `admin` and `cli` are new
  relative to the scaffold.
- **(human)** A deployment serves many regions. `sdk` and `dispatch` are global; every other server
  belongs to the region named in its config.
- **(human)** `node` is a registry only: service registration, the uid and home to game server
  online map, login race arbitration and game server choice for the gate. It does not forward
  packets; the broker does.
- **(human)** `multi` emulates the official multiserver: mail, social, match, co-op directory,
  offline messages, offline operations, global activity state and the card game services.
- **(human)** `admin` is a separate binary exposing a gRPC API. `src/open-shen-cli` is its command
  line client, for Compose deployments. The game server also takes commands from in-game chat and
  from its terminal. All three are clients of the same admin operations.
- **(human)** Privileged operations are authorised by permission sets: accounts carry one, stored by
  `sdk`, and each gRPC bearer token in the config is bound to one. Sets support negated nodes, and
  a negation always wins (003).
- **(human)** Accounts are created by an auto-create switch (development), by an admin operation,
  or through a registration page served by `sdk` (production).
- **(human)** `sdk` covers the account and login HTTP surface, with hk4e-api and Starlight's SDK as
  references. `dispatch` is a separate binary.
- **(human)** Every `src/open-shen-<server>` folder is a library plus a thin `main.rs`, so a server
  can be embedded in another process.
- **(human)** `src/open-shen` is the published facade: it re-exports the logic crates behind Cargo
  features and provides a builder. A developer composes their own server by writing a `main` that
  leaves feature plugins out or adds their own. No dynamic loading.
- **(human)** "No dynamic loading" covers native code: the server never loads `.so` or `.dll` code at
  runtime. Sandboxed WebAssembly server plugins (092) are allowed, loaded from a folder at startup.
- **(human)** `src/open-shen` also builds the all-in-one `open-shen` binary: every enabled server
  in one process on the in-process broker, from one TOML file, with SQLite and no Docker.
- **(human)** Configuration is a TOML file with environment overrides (`OPEN_SHEN__SECTION__KEY`).
  Settings an operator changes at runtime live in the database: maintenance is a setting in
  `sdk`'s settings table, served on the broker, read by `dispatch` and set through `admin` (025);
  banner entries (063) and the activity and season calendar in `multi` (036, 062, 064) are
  operator entries too.
- **(human)** The all-in-one binary gives each server role its own SQLite file (014).
- **(human)** The facade's Cargo features are fine-grained, with the script bindings split per
  crate (022, 053). The plugin interface carries a version number and a `CHANGELOG.md` from its
  first commit (022): 020's `Plugin` carries `api: u16`, checked against `PLUGIN_API`. Feature
  plugins register through a hook on the game server builder (062).
- **(human)** Every server exposes Prometheus metrics on `/metrics` through `open-shen-bootstrap`
  (022, 030), from M1.
- **(human)** Infrastructure security is on from the start: a shared-secret handshake on the socket
  hub (012), TLS on tunnel streams with the single-use token (013), TLS on the admin gRPC API with
  plaintext only on loopback (035), a dispatch ticket signed with the server key (025), a grant
  guard so a caller hands out only permission nodes it holds (035), an audit table for admin
  operations (035), `dbgate` refusing deletes (035), and on `sdk` a failed-login limiter per
  account and per address plus a Cloudflare Turnstile captcha on registration (023).
- **(human)** `src/open-shen-client` is the client patch: a `cdylib` named `openshen`, loaded by
  the game, that makes a stock client trust this server's keys and talk to this server's address.
  It is a clean-room rewrite under this project's licence, on the `detour` crate. One DLL serves
  every deployment: it reads a `config.toml` beside the game, then asks the server for its public
  keys. No server depends on it.
- **(human)** The community RSA key set is committed under `resources/keys/`. The patch embeds it
  as its fallback; servers read it from `crypto.keys_dir`, which defaults to that folder.
- **(human)** In-game checks need the patched client, so the patch is the first thing built.

### Message broker

- **(human)** `open-shen-transport` is the broker abstraction: subjects, publish, subscribe, queue
  groups, request and reply, plus the gate to game tunnel.
- **(human)** Three transports: NATS for production, a socket hub (Unix socket or TCP loopback) for
  single-host deployments, and in-process for tests and an all-in-one development binary. The NATS
  feature is on by default (012).
- **(human)** `sdk` and `dispatch` register with every region's `node` so the registry lists them,
  but they are only ever addressed through queue groups, never by instance (011). Server plugin
  messages are the exception: they may target one `sdk` or `dispatch` instance, or all of them (092).
- **(human)** `multi` partitions its player state by uid, and card duels are sharded by duel id
  with rooms snapshotted (036, 037).
- **(human)** Broker payloads are protobuf with Open Shen's own schema, compiled by
  `open-shen-protobuf`. prost appears only where tonic requires it, in `admin`. One exception
  (human, 007's runtime schema answer): a gate built with its off-by-default `runtime-schema`
  feature links prost through protox (007); a default gate links none.
- **(human)** Client packets do not travel over the broker. The gate opens one multiplexed tunnel
  per game server, negotiated through a broker request, and forwards client messages on it.
- **(agent)** There is no Redis. `node` holds live cross-server state in memory and the other
  servers ask it over the broker. Game servers re-announce their online players when `node`
  restarts. Reopen this if several `node` instances ever need to share state.

### Protocol

- **(human)** Several client versions are supported at once. Messages are compiled once from a base
  schema; a serializer is compiled for every (message, version) pair; the version is detected at
  runtime. Compiled versions use no reflection on the write path.
- **(human)** The library also carries Starlight's research features: live field-number remapping
  and runtime `.proto` loading on a reflective slow path (007), and a JSON inspector that prints any
  message with unknown fields as base64 (006).
- **(human)** Each client version's codecs are their own crate inside the protocol repository
  (007).
- **(human)** Every command has a hand-maintained stable id, so a gate and a game built from
  different protocol revisions interoperate: no schema hash refusal, rolling upgrades work, and a
  protocol change does not force gate, game and multi to restart together (008, 010).
- **(human)** Entity ids are version-neutral in logic. Each version's shift (27 for 7.2) is
  declared in the protocol repository, the base schema marks entity id fields, and each version's
  serializer at the gate converts them, so players on versions with different layouts share a
  world (003, 007, 008).
- **(human)** An invoke entry the gate cannot map to another version is not delivered to receivers
  on that version; receivers on the sender's version get it raw (007).
- **(human)** A 7.2-only message enters the base schema when the milestone that handles it is
  built (009).
- **(human)** Internal schemas are guarded by a checked-in lock file of message, field number and
  type per package, compared by a test, and shapes several crates share live in one shared
  internal package (010).
- **(human)** A region's Ec2b is derived from the region's internal name by every gate and every
  `dispatch`, so no blob is configured or exchanged (004).
- **(human)** `open-shen-protobuf` is Open Shen's own protobuf library, as Starlight's was.
  `crates/open-shen-proto` is a git submodule of the `Open-Shen-Protocol` repository and is itself a
  crate holding the base and per-version schemas.
- **(human)** The base schema is ported from Starlight-Protocol into a Rust-friendly layout.
- **(human)** The first target is client 7.2. Producing the `v72` schema is a prerequisite task.
- **(human)** The gate decodes. It detects the client version, turns version wire format into base
  messages and forwards those. The game server never sees a client version.
- **(human)** The client version comes from the dispatch ticket, signed with the server key (025),
  with the first packet's cmd id as a fallback. An ambiguous fallback is rejected. Players on different versions may share a world.

### Game logic

- **(human)** The logic crates form a strict dependency graph cut into a world side, a player side
  and leaf features (section 2).
- **(human)** Crates are flat under `crates/` and carry their layer in the name:
  `open-shen-world-*`, `open-shen-player-*`, `open-shen-feature-*`.
- **(human)** State is ECS everywhere, on `bevy_ecs` pinned to `=0.20.1` with
  `default-features = false, features = ["std"]`, restricted to a written subset (section 4).
- **(human)** An owned avatar is one entity carrying components from both sides.
- **(human)** One tokio task per game world. A world is a host, its guests and its scenes, in one
  ECS `World`. Logic is synchronous code over `&mut World`.
- **(human)** Dungeons, domains and tower floors run inside the host's world task. A home runs in
  its own world task.
- **(human)** Logic crates are pure. They never see a session, the broker or a database. They write
  outbound messages to an outbox and domain events and intents to queues.
- **(human)** After each handler the game server drains events and intents until the queues are
  empty, then flushes the outbox as one ordered batch.
- **(human)** A world task wakes on inbound messages and on its timers, and runs one fixed-rate
  schedule (10 Hz by default). A world with no players sleeps.
- **(human)** Co-op follows the official transfer: the guest is saved, the gate re-points the
  session at the host's game server, and the guest's entities load into the host's world.
- **(human)** Combat follows the official authority model: the client reports hits and runs monster
  AI; the server owns HP, fight properties, buffs, ability state, energy and drops, and bounds-checks
  what it can. Checks beyond the official ones (movement speed enforcement in 039, the extra
  sender check and hit damage cap in 043, server-side recompute in 045) are built and off by
  default.
- **(human)** Post-3.4 quest condition and exec types, watcher triggers, the newer gacha rule and
  activity type codes are recovered from the 7.2 client and data and marked as recovered; a quest
  that needs an unrecoverable type stays reported and gated (058 to 063).
- **(human)** Scene scripts run on `mlua`. Group, suite and trigger tables are extracted into structs
  at load; one VM per world task runs trigger bodies; `ScriptLib` is functions over the ECS world.

### Data

- **(human)** `open-shen-resources` is static game data. `open-shen-data` is persistence.
- **(human)** Storage is one blob per player. SQLite and Postgres come first. The storage interface
  must leave room for MySQL and a document store, which come after M6 (014).
- **(human)** An offline operation the owner's save rejects goes to a dead-letter list an operator
  can inspect and replay through the admin API (015).
- **(human)** The save schema is Open Shen's own, modelled on the official one: an envelope whose
  per-component bytes are owned and versioned by the crate that defines the component.
- **(human)** Game data is read from a normalised resource pack built in a separate repository,
  which also owns the build tool and the pack format. The server reads the pack named by
  `resources.path` in its config: a pack directory or a `.zip` of one (016). `sdk`, a global
  server outside the `[resources]` setup, names the same pack forms with its own optional
  `[sdk] pack_path` (024). A plan states which data its feature needs and marks the feature
  blocked when the data does not exist; it never invents data. A single unknown value (a
  constant, a distance, a timeout) is not missing data: principle 2 applies.

## 2. Crates

A crate may depend only on crates in rows above its own, and inside a row only where the table says
so. `open-shen-world-*` never depends on `open-shen-player-*` or `open-shen-feature-*`, and the
reverse holds too. That rule is the point of the design: breaking it to save an event is a defect.

### Foundation (`crates/`)

| Crate | Owns | Depends on |
|---|---|---|
| `open-shen-types` | ID newtypes, version-neutral entity ids, math, the region time zone, shared enums, retcodes, permission sets | none |
| `open-shen-crypto` | Ec2b, RSA, MT19937-64 pads, XOR, password hashing | types |
| `open-shen-kcp` | The client's KCP variant and its handshake | types |
| `open-shen-protobuf` | Wire codec, message traits, unknown fields, field transforms, the entity id transform, the reflective slow path, the JSON inspector | none |
| `open-shen-protobuf-compiler` | Build-time generator: schema parsing, base to version correlation, code emission, schema lock files; the runtime `.proto` loader (feature `runtime`) | protobuf |
| `open-shen-proto` | Submodule. The facade crate over `open-shen-proto-base` and one `open-shen-proto-vNN` crate per client version, all inside the submodule: base and per-version schemas, the manifest with each version's entity id layout (shift, index width, client mark), stable cmd ids, generated messages, `Version` | protobuf, compiler (build) |
| `open-shen-common` | Internal proto shapes several crates share, package `open_shen.common`, and small shared rules (mail and chat limits, the chat flood check). `open-shen-transport` and logic crates with saves may depend on it | protobuf, types, compiler (build) |
| `open-shen-transport` | Broker, three transports, request and reply, tunnel, internal message schemas, the config shapes several servers read (`StopServerWindow`, `HotfixConfig`) | protobuf, types, proto, common, crypto (025's signed gate ticket) |
| `open-shen-data` | Storage interface and backends, row models, migrations | types |
| `open-shen-resources` | Resource pack reader, typed tables, formulas over tables | types |
| `open-shen-lua` | `mlua` wrapper: VM lifecycle, script cache, table extraction helpers | types, resources (dev, the pack test) |
| `open-shen-ecs` | `bevy_ecs` re-export and subset, stable ids, outbox, event and intent queues, timers, persistence and move registry, components shared by both sides | types, proto, resources |

### World side (`crates/`)

| Crate | Owns | Depends on |
|---|---|---|
| `open-shen-world-scene` | World state, scenes, entity ids, AOI, visibility, scene team, enter-scene state machine, areas, weather, time | ecs |
| `open-shen-world-combat` | Fight properties, HP and energy, life state, damage intake, element reactions, creature buffs | world-scene |
| `open-shen-world-ability` | Ability runtime, modifiers, global values, actions, mixins, predicates | world-combat |
| `open-shen-world-group` | Blocks, groups, suites, triggers, variables, challenges, group persistence | world-scene, world-combat, world-ability, lua |
| `open-shen-world-gadget` | Gadget, monster and NPC kinds and their components, weapon and drop gadgets | world-group |
| `open-shen-world-dungeon` | Dungeon scenes, settle, tower floor runtime | world-gadget |
| `open-shen-world-play` | Galleries, multistage plays, scene-wide minigames | world-dungeon |
| `open-shen-world-home` | Home world: home scenes, furniture placement, home block groups | world-play |

### Player side (`crates/`)

| Crate | Owns | Depends on |
|---|---|---|
| `open-shen-player-core` | Basic profile and properties, items, avatar roster, teams, scene progression records | ecs |
| `open-shen-player-quest` | Quests, chapters, cond, content and exec handlers, talk, daily and random tasks, co-op story | player-core |
| `open-shen-player-watcher` | Watchers, push tips, statistic collectors | player-core |

### Leaf features (`crates/`)

Each depends on `player-core`, plus `player-quest` or `player-watcher` where its plan says so, and on
no other feature: `open-shen-feature-activity`, `-gacha`, `-shop`, `-mail`, `-social`,
`-achievement`, `-craft`, `-exploration`, `-tower`, `-match`, `-widget`, `-ugc`, `-gcg`, `-home`,
`-reunion`.

### Join layer

| Crate | Owns | Depends on |
|---|---|---|
| `crates/open-shen-script` | `ScriptLib` core: the binding layer, stubs, the gadget and ability Lua call executors, the bindings of the crates it depends on | lua, ecs, world-scene, world-combat, world-group, player-core |
| `crates/open-shen-script-<provider>` | `ScriptLib` bindings for one provider: world-ability, world-gadget, world-dungeon, world-play, world-home, player-quest, feature-exploration, feature-activity, feature-widget | open-shen-script, that provider, world-group, world-scene; world-gadget's also player-quest; world-dungeon's also player-core (pending review) |
| `crates/open-shen-gcg-engine` | Card duel simulation and AI, hosted by `multi` | types, resources |
| `crates/open-shen-bootstrap` | Config loading, logging, shutdown and the `main` helper every server shares; the HTTP client address and address limiter helpers sdk and dispatch share | transport |
| `crates/open-shen-admin-api` | gRPC schema and tonic types shared by `admin` and `cli` | none |
| `crates/open-shen-plugin-host` | WebAssembly plugin host: wasmtime embedding, plugin loading, checks and service instances | bootstrap, data, proto, protobuf, transport, types |
| `crates/open-shen-plugin-proto` | Generated guest-side protocol types for plugins | proto-base, protobuf |
| `src/open-shen-game` | World tasks, packet handlers, event and intent routing, seam bridges, login, save, transfer, console | everything above |
| `src/open-shen-gate`, `-node`, `-dbgate`, `-multi`, `-dispatch`, `-sdk`, `-admin` | One server each | foundation only |
| `src/open-shen-cli` | Admin command line client | admin-api |
| `src/open-shen-client` | The client patch DLL | none of the above |
| `src/open-shen-plugin-sdk` | Rust plugin guest crate, the `open-shen:plugin` WIT package, example plugins | none of the above |
| `src/open-shen` | Facade, game server builder, the all-in-one `open-shen` binary | everything, behind features |

## 3. Topology

```
client --HTTP--> sdk        accounts, tokens
client --HTTP--> dispatch   region list, gate address, client version into the ticket
client --KCP---> gate ==tunnel==> game      base messages, tagged by session
                  |                 |
                  +---- broker -----+---- node    registry, online map, login arbitration
                                    +---- dbgate  player, block and home blobs
                                    +---- multi   mail, social, match, co-op directory, card game
                                    +---- admin   gRPC in, broker requests out
                                    +---- sdk     token verification
```

- Subjects are named `<region>.<service>.<operation>` for any instance and
  `<region>.<service>.<server_id>.<operation>` for one instance. `sdk` and `dispatch` use the
  reserved region `global` and are reached only through queue groups, except by server plugin
  messages (092). Queue groups give load balancing.
- A server never links another server's code. They share only `open-shen-transport`'s message
  schemas and the config shapes it holds for more than one server (025's `[[dispatch.hotfix]]`,
  read by game too).
- Only `dbgate` and `sdk` open a database. Only `gate` speaks KCP.

## 4. The ECS subset

Allowed from `bevy_ecs`: `World`, `Entity`, `Component` (table and sparse storage, `require`),
`Resource`, `Query` and its filters, change detection, `Commands`, `ChildOf`, `Disabled`, registered
systems, `Schedule` with the single-threaded executor, system sets and ordering.

Not allowed in logic crates: `Messages`, `Event` and observers, component hooks that reach another
crate's components, reflection, `bevy_app`, the multi-threaded executor.

Bevy's API moves every release. Read the documentation for the pinned version before using an API,
and never write Bevy code from memory. An upgrade is its own task with its own plan.

Entity ids are local to one `World`. Anything that must survive a save or a move between worlds is
keyed by Open Shen's own ids from `open-shen-types`, never by `Entity`.

## 5. Crossing the seam

World crates and player crates meet only through these mechanisms. A plan that needs a crossing
names which one it uses.

1. **Events.** A logic crate pushes a typed event; the game server routes it to subscribers on the
   other side.
2. **Intents.** A logic crate pushes a request for the other side to act, for example a quest exec
   asking for a group suite refresh. The game server executes it.
3. **Shared components.** Vocabulary both sides read or write lives in `open-shen-ecs`: ownership,
   equipment relations, property sources, granted abilities.
4. **Bridge systems.** Systems in the game server copy state across the seam using change detection.
5. **Transactions.** The game server runs a check, pay, act, grant sequence that spans both sides,
   for example opening a chest that costs resin.
6. **Cached facts.** A side keeps a small read-only copy of facts it needs from the other, kept
   current by events.
7. **Script.** The script crates (`open-shen-script` and its binding crates) see both sides,
   because scene Lua does.
8. **Reads.** A side reads the other's state on demand through a resource of function pointers
   the game seam installs, so it names no type from the other side and keeps no copy. The quest
   crate's `WorldReads` (058, 059) is the first; until the seam installs it, its defaults stand
   in.
9. **Checks** **(human)**. A logic crate asks whether an action may go ahead, at its decision
   point, through a `Checks` resource of function pointers the game installs; the default allows
   everything. Server plugins answer them (092). Unlike a read, it is a veto asked before an
   action, not a value.

## 6. Which reference to follow

A plan is the first authority for its component. Where a plan is silent, the standing principles
in section 1 **(human)** decide, and the references are consulted in this order:

- **What a component does:** hk4e-sources. It is the official server, so its behaviour is the
  target, and it beats every other reference and any default a plan invented (principle 1). It is
  version 3.4; anything the 7.2 client changed since is not in it.
- **A value or behaviour the client holds** (a constant, a distance, a timeout, an MTU): the 7.2
  client itself, by runtime inspection or static analysis, then the best reference value as a
  configurable fallback, verified in-game (principle 2).
- **What the 7.2 client expects on the wire** (packet order, which notifies a request triggers,
  fields added after 3.4): AstaPS first, then Grasscutter **(agent)**. When they disagree with
  hk4e-sources on behaviour that is not version-specific, hk4e-sources wins.
- **Post-3.4 behaviour with no official source:** recovered from the 7.2 client and data where
  unambiguous, marked as recovered; reported where not (principle 6).
- **Infrastructure shape** (protobuf compiler, KCP, SDK, dispatch, broker and tunnel): Starlight
  **(agent)**. The Magix-Archive copy is the one this project was scaffolded from and has no game
  logic. The kitkat-multiverse copy is newer and does; use it as a working example of what the
  7.x client accepts, with the same standing as AstaPS, not as a design to follow.
- **Structure:** none of them. The crate graph, the ECS model and the seam are Open Shen's own.
  Do not copy the shape of official classes or of Grasscutter's `Player` and manager objects, and
  do not translate code line by line from any reference.

A check against the 7.2 client settles any disagreement between references.

## 7. What every plan contains

Below the dividing line, a plan in this folder has these sections, in this order. A section with
nothing in it says "None".

1. **Scope**: what the plan builds, and what it leaves to which other plan.
2. **Depends on**: plans and crates that must exist first.
3. **Design**: types, signatures and behaviour, concrete enough to write tests against.
4. **Persistence**: saved state and its schema, or "None".
5. **Events and intents**: what it publishes and consumes, and through which seam mechanism.
6. **Packets**: client messages handled and sent, by base schema name, with any ordering the client
   depends on.
7. **Data**: resource pack tables it reads, and whether they exist for 7.2.
8. **Tests**: which parts get unit tests and which get in-game checks, per `.claude/rules/testing.md`.
9. **References**: where the behaviour is implemented in the reference projects.
10. **Tasks**: an ordered checklist an agent ticks off.
11. **Open questions**: anything the human still has to decide.

## Progress

- [11-19-2026] (11:34:29) Human decision on `feat/script-world-ability`: the world-ability
  bindings (skill lock, server global values) keep their own binding crate,
  `open-shen-script-world-ability`, since abilities are not necessarily scripts; world-ability
  joins the binding-crate provider list.
- [11-19-2026] (11:47:33) Keep-crate follow-up: the core `open-shen-script` no longer lists
  world-ability; its skill lock and server global value calls are bound in
  `open-shen-script-world-ability` (human).
- [11-19-2026] (14:47:04) `open-shen-script-player-quest` built (053); the binding crate row now
  names world-group and world-scene, which every built binding crate depends on.
- [11-20-2026] (00:52:18) Human decision: `WorldReads` (059 slice A) is accepted as an eighth
  crossing mechanism, **Reads**, in section 5; the agent pick note under mechanism 6 is removed.
- [11-20-2026] (02:03:32) `open-shen-script-world-gadget` also depends on `open-shen-player-quest`,
  for `NotifyQuestWorktopSelection` (human, 2026-11-19: bind it in that crate, with official's
  checks); the binding crate row names it.
- [11-21-2026] (22:35:18) `open-shen-script-world-dungeon` also depends on
  `open-shen-player-core`, for `dungeon_records::check_enter` and `roster_dungeons` (053's
  `EnterPersistentDungeon` and `GetOpeningDungeonListByRosterId`); the binding crate row names
  it. An orchestrator pick pending human review, not a human ruling.
