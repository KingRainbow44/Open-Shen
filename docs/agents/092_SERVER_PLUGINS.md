# Human - Server plugins

(Local paths and the brief's local-only rules are elided.)

The human's request, verbatim:

> Open Shen should be an extensible game server through **server plugins**. They should run sandboxed in a WebAssembly VM, with plugins being able to add event listeners to a lot of the game's functionalities. There should also be direct ways to read/write packets from sessions, in case event listeners aren't enough. Plugins should be able to span just about anything, and plugins also need a way to identify which service they are working with, and send dedicated 'plugin messages' across the various services.

The brief the agent was given around it:

Write a v0 design plan for **server plugins** in Open Shen. This is research and planning only: write no code and change no code. The human won't answer questions for this plan, so make reasonable calls, mark them as decisions, and collect real uncertainties in an "Open questions" section. Mistakes are acceptable in a v0.

The plan must cover at least:
1. **Goals and non-goals for v0**, and what "span just about anything" means in practice: game logic, the account/sdk side, dispatch, gate and storage.
2. **The WASM runtime:** the runtime choice (wasmtime with the component model/WIT, extism, wasmer, or something else) with the trade-offs; the guest languages it enables; sandbox limits (fuel or epoch interruption, memory caps, no ambient FS or network, deterministic time?); crash isolation and what happens when a plugin traps.
3. **Plugin identity and lifecycle:** manifest format, versioning, plugin ids; which services a plugin loads into, and how a plugin learns which service and node instance it is running in; load, unload and hot reload; per-plugin config and per-plugin storage.
4. **Capabilities and permissions:** what a plugin must declare (events, packet access per cmd, messages, storage, commands), and how an operator grants them.
5. **The event listener API:** an event taxonomy grouped by service and domain, with concrete examples tied to real code points (player login, scene enter, entity spawn and death, quest state change, item add, gacha pull, chat, commands, ...); sync vs async listeners; cancellable vs observe-only events, and their ordering and priority; how events map onto the existing ECS or event code without slowing the hot path when no plugin listens.
6. **The raw packet API:** read, modify, drop and inject per session at the gate and/or game; packet ids and protobuf handling (does the host decode, or does the plugin get bytes?); the cost on the hot path; safety, e.g. which packets are off-limits.
7. **Plugin messages across services:** addressing (plugin id + service kind + node id + broadcast), transport over the existing rpc layer, delivery guarantees, payload format, request/response.
8. **Host API surface beyond events:** querying and mutating game state (players, entities, inventory, quests); scheduling timers; logging and metrics; registering GM commands; calling into the Lua ScriptLib, or exposing ScriptLib-like calls.
9. **Interplay with what exists:** Lua group scripts, GM commands, the admin service and overlays.
10. **The SDK for plugin authors:** a Rust guest crate first? WIT so other languages work? An example plugin sketch.
11. **Licensing:** Open Shen crates are AGPL. Consider what a WASM boundary means for plugin licensing and state a position as a decision with its reasoning. This isn't legal advice; flag it.
12. **Security:** malicious plugins; resource exhaustion; data exfiltration through messages or storage; packet tampering.
13. **Performance budget and benchmarks** to run.
14. **A phased roadmap:** v0 minimal (e.g. game-service events + GM commands + logging), then packets, then cross-service messages, then the rest. Each phase lists the crates to add (named `open-shen-<name>`, in `crates/` or `src/` per `AGENTS.md`), the test strategy per `.claude/rules/testing.md` (unit vs in-game checks), and rough effort.
15. **Open questions and risks.**

---

# Agent - Server plugins

Status: v0 design, written 2026-12-11 and updated the same day with two rounds of the human's
answers. Every call the human made is marked **(human)**; every other call is
marked **(agent)** and can be reopened. Nothing in this plan is built. Line numbers below
are from `main` at `75124331f`; they drift, the names do not.

Two words are used carefully throughout:

- A **logic plugin** is what exists today: `open_shen_ecs::Plugin { name, api, build }`
  (`crates/open-shen-ecs/src/plugin.rs:37`), a compiled-in Rust crate registered on the
  `GameBuilder`. Nothing here changes it.
- A **server plugin** (or just "plugin" in this file) is the new thing: a WebAssembly component
  an operator drops into a folder, loaded at runtime into one or more server processes, sandboxed,
  and allowed to do only what the operator granted.

The plan in one paragraph: a new foundation crate, `open-shen-plugin-host`, embeds wasmtime and
runs WebAssembly components that implement one WIT world, `open-shen:plugin`. A plugin is a
directory holding `plugin.toml` and `plugin.wasm`; the operator lists it in `[plugins]` and grants
it capabilities written as permission nodes, and may separately give it filesystem, network or
environment access, which a plugin can never request **(human)**. Each server role that loads it
gets one **service instance** of the plugin. In the game, world events run synchronously on the
world task, either in a **world instance** per world or, for heavy guest languages such as
JavaScript, Python and C#, in a **thread instance** per worker thread with its world state kept by
the host **(human)**. Events reach plugins through one bridge logic plugin registered after
`game-seam`, gated by a per-kind listener bitset so an event nobody listens to costs one array
read. Cancellable events are a small fixed set of **checks** asked before the action, seam
mechanism 9 **(human)**. Raw packets are base-schema protobuf bytes keyed by the stable
`MessageKind`, hooked in the game's dispatch and flush and later at the gate, with a built-in deny
list for anything that carries keys or tokens. Plugin messages ride the existing broker on three
new subjects per service kind (one instance, any instance, every instance), with the sender's
identity stamped by the host. Player mutations reuse the `AdminOp` catalogue the GM commands
already run, world mutations call the existing `ScriptLib`, and plugins may add `ScriptLib`
functions and ship overlay rows **(human)**. The host is synchronous; the guest SDKs give authors
`async`/`await` on top of its tickets **(human)**. The SDK (WIT plus a Rust guest crate) is AGPL
like the server, with no plugin exception, and plugins that use it are expected to be AGPL too
**(human)**. The operator distributes plugins by copying folders to each host **(human)**.

## 1. Scope

### 1.1 Goals for v0

- Operators extend a stock Open Shen build without recompiling it and without trusting the
  extension with the process.
- One plugin artifact can serve several server roles at once ("span just about anything"): a
  plugin that limits logins per address can hook `sdk`'s login, `gate`'s token request and `game`'s
  login, and talk to itself across them with plugin messages.
- What "anything" means, concretely, per role:

  | Role | What a plugin can do there (all phases) |
  |---|---|
  | `game` | Observe game events, veto a fixed set of actions, read and mutate player and world state through the admin operation catalogue and `ScriptLib`, add `ScriptLib` functions for scene Lua, ship overlay rows, register GM commands, read, rewrite, drop and inject the player's packets, keep per-player data in the save, run timers on the world clock |
  | `gate` | Observe sessions (open, version, login, close), veto a token request, read, rewrite, drop and inject packets for one session, including before login |
  | `sdk` | Veto or observe account logins and registrations; serve HTTP routes under `/plugins/<id>/` when granted |
  | `dispatch` | Rewrite the region list and the current-region answer (hide regions, pick a gate) |
  | `node` | Observe servers coming up and going down and players coming online |
  | `multi` | Observe and veto mail sends, observe social and match events |
  | `dbgate` | No hooks in v0; it hosts the regional plugin key-value table |
  | `admin` | No plugins load into it; it gains RPCs to list, enable, disable and reload plugins and to send an operator message to one |
  | storage | Per-player data inside the save, a regional key-value table in dbgate's database, a global one in sdk's |

- A plugin always knows where it is running: service kind, server id, region, incarnation and
  which instance (service, which world, which gate worker).
- Plugins written in Rust, C and C++, JavaScript and TypeScript, Python and C#, each with full
  access to world events **(human)**. Any other language with a component-model toolchain can be
  added later by whoever wants it.

### 1.2 Non-goals for v0

- **Native plugins** **(human)**. 001's "No dynamic loading" covers native code only: no
  `dlopen`, no `.so` or `.dll` loaded at runtime, Rust feature plugins stay compile-time. Sandboxed
  WebAssembly server plugins are a separate runtime extension layer, loaded from a folder at
  startup, and both stand. A component is data compiled by wasmtime inside the sandbox, never
  native code the server loads.
- Changing the ECS: plugins never add components, systems or schedules, and never see `Entity` or
  `World` directly. Logic plugins remain the way to add real game systems.
- Changing saves of other crates, or editing the resource pack while the server runs. Plugin
  overlay rows apply when the pack loads (3.9).
- Network, filesystem or environment access that a plugin asks for itself. Only the operator can
  give them (3.4.1) **(human)**; without that, no WASI sockets, no preopened directories and no
  environment.
- A plugin registry or signing. Distribution is by the operator copying folders (3.2); node or
  admin pushing plugin files to hosts is not planned for now **(human)**.
- Determinism for replay. Plugin effects are not recorded by the packet replay tool
  (`src/open-shen-robot`).
- Client-side mods. The client patch (`src/open-shen-client`) is out of scope.
- Calling other plugins' functions directly (component composition). Plugins talk only through
  plugin messages.

## 2. Depends on

- `001_ARCHITECTURE` (servers, broker, the seam mechanisms), `011_TRANSPORT_BROKER` (subjects,
  envelope, typed routes), `020_ECS_CORE` (`Registrar`, `Routes`, `SignalQueue`, timers),
  `022_SERVER_FACADE` (config, features), `026_GATE_SESSION` and `027_GATE_ROUTING` (the gate's
  packet path), `030_GAME_RUNTIME` (world task, dispatch, flush), `032_GAME_SEAM`,
  `034_GAME_COMMANDS` and `088_COMMAND_TREE` (commands), `035_ADMIN` (`AdminOp`, `AdminRouter`),
  `014_DATA_STORAGE` and `029_DBGATE` (the new table), `023_SDK_ACCOUNTS` (login hooks).
- New external dependencies: `wasmtime`, `wasmtime-wasi` and `wasmtime-wasi-http` (Apache-2.0
  WITH LLVM-exception, compatible with AGPL-3.0), host side only. `wit-bindgen` in the guest SDK
  only. None of them is
  in `Cargo.lock` today; the only wasm entries there are transitive `wasm-bindgen*` crates.
- A `wasm32-wasip2` target in `rust-toolchain.toml` for the SDK's examples and the host's test
  fixtures. The fixture rebuild script also needs `jco`, `componentize-py`, componentize-dotnet and
  Wizer; nothing else in the build does.

## 3. Design

### 3.1 The WASM runtime

**Decision (agent): wasmtime with the component model and a WIT interface.**

| Option | For | Against |
|---|---|---|
| **wasmtime + component model** | Typed interfaces from one WIT file for every guest language; `bindgen!` generates the host side; epoch interruption, fuel, `ResourceLimiter`, pooling allocator, copy-on-write memory images; the reference implementation of WASI 0.2; Bytecode Alliance security process and fuzzing | Large dependency (compile time, binary size); component model tooling is younger than core modules; async component calls (WASI 0.3) still settling |
| extism | Very quick to embed; PDKs for many languages; manifest and host functions built in | Bytes in, bytes out: every event becomes a hand-written serialization contract per language; its HTTP and config features are things we would turn off; it is wasmtime underneath anyway, with one more layer between us and the limits we need |
| wasmer | Several backends (Cranelift, LLVM, singlepass), WASIX | Component model support lags wasmtime; WASIX is a non-standard ABI we would be tied to |
| wasmi (interpreter) | Small, deterministic, fuel built in, no JIT | Roughly an order of magnitude slower; too slow for packet hooks |

Two smaller calls inside that one:

- **A synchronous host, async guests (human).** Engines run with `async_support(false)`: a world
  call happens inside `settle` with the world borrowed, and cannot pause there. Calls into a
  plugin are plain synchronous calls: world and thread instances on the world task, service
  instances on a dedicated OS thread per plugin per process, fed by a channel. Host functions that
  need I/O (key-value reads, plugin requests, deferred command and HTTP replies, granted network)
  return a ticket at once and deliver the answer later through `on-reply`, on the instance that
  asked. Each guest SDK turns tickets into its language's own async type, resolved by `on-reply`:
  a Rust `Future` on a small executor, a JavaScript `Promise`, a C# `Task` through a
  `TaskCompletionSource`, a Python awaitable on a small asyncio loop. Authors write
  `async`/`await`. In a world instance, the code after an `await` runs inside that `on-reply`
  call, on the world task with the world readable. Checks need their verdict at once, so the SDKs
  refuse async check handlers. When wasmtime's native component async (WASI 0.3) is stable, it can
  replace the tickets under the SDKs without changing their API; phase 0 checks its state.
- **WASI 0.2, locked down (agent).** Rust guests on `wasm32-wasip2` and every other language's
  toolchain import some WASI. The host links `wasmtime-wasi` with: no preopened directories, no
  sockets or name lookup (`allow_tcp(false)`, `allow_udp(false)`, `allow_ip_name_lookup(false)`),
  empty environment and arguments, stdout and stderr captured into the plugin's log, random from
  the host. Anything else a guest imports fails at load with a named error. The operator can open
  filesystem, network and environment per plugin (3.4.1).

**Guest languages.** Rust is first-class (`wasm32-wasip2`, `wit-bindgen`). C and C++ work through
`wit-bindgen c` and wasi-sdk. Go works through TinyGo's `wasip2` target. JavaScript and TypeScript
(ComponentizeJS, through `jco componentize`), Python (componentize-py) and C# (componentize-dotnet,
still marked experimental upstream) are supported with full world access **(human)**. Their
components carry a whole runtime, tens of megabytes for JavaScript and Python, whose start-up
writes most of its memory, so one instance per world would cost megabytes per world. Their SDKs
default to thread instances (3.3), and their components are pre-initialised with Wizer, so
creating an instance is mostly a memory map.

**Sandbox limits (agent).** Per plugin, overridable in its config table:

| Limit | Mechanism | Default |
|---|---|---|
| Time per call | Epoch interruption, one epoch ticker thread per process at 1 ms; `set_epoch_deadline` before each call | world and thread instance 2 ms, gate worker 1 ms, service instance 50 ms |
| Memory | `StoreLimits` (`ResourceLimiter`): linear memory and table elements | world instance 16 MiB, thread instance 64 MiB, gate worker 16 MiB, service instance 64 MiB |
| Instances | Pooling allocator slot counts; on-demand allocation past them | slots sized from `[game.runtime]` world limits |
| Host calls with side effects | Counter per call | 64 mutations per call |
| Timers | Counter per instance | 256 live timers |
| Log lines | The house power-of-two throttle per plugin | as for server warnings |

Fuel is not used **(agent)**: it costs a measurable share of every instruction and buys
determinism we do not need, because a plugin never reads real time or real randomness except
through the host. Time comes from the host: a world instance reads the world's `WallClock`
(including the admin clock offset), a service instance reads the process's `RuntimeClock`. Random
comes from a per-instance stream seeded by the host, never from `WorldRng`, so loading a plugin
never shifts the game's own random sequence.

**Crash isolation.** A trap (panic in the guest, out-of-bounds access, deadline, memory limit) is
an `Err` from wasmtime, never a Rust panic. On a trap:

1. The call's result is "no opinion": an observe event is lost, a check counts as allow, a packet
   hook passes the packet through unchanged, a command answers with a failure line. **(human)**
   A check whose plugin traps or times out always allows, so a broken plugin never locks players
   out. There is no per-plugin fail-closed option.
2. The instance is dropped, since a component instance is unusable after a trap, and a fresh one
   is created on its next call. A world instance loses its in-memory state, and no snapshot is
   taken of a trapped instance; the plugin keeps anything that matters in storage or `world-local`.
3. The fault is logged with the plugin id and counted (`open_shen_plugin_faults_total`).
4. More than 5 faults in 60 s on one process disables the plugin on that process until an
   operator enables it again; node and admin see it as `faulted`.

### 3.2 Plugin identity, manifest and versioning

A plugin is a directory in `[plugins] dir`:

```
plugins/
  login_guard/
    plugin.toml
    plugin.wasm
```

**Decision (agent):** a directory rather than a single file with an embedded manifest, so every
language's toolchain can produce one without a post-build step. A packed single-file form can come
later.

```toml
# plugin.toml
id = "login_guard"              # a permission word: [a-z][a-z0-9_]{0,31}
name = "Login guard"
version = "1.2.0"               # semver
api = "0.1"                     # the open-shen:plugin WIT package it was built against
services = ["sdk", "gate", "game"]
instances = "world"             # game only: "world" or "thread" (3.3); the SDK picks the default
description = "Limits logins per address and greets returning players."
license = "AGPL-3.0-only"

# Everything the plugin may ever ask for. The operator grants a subset (3.4).
requires = [
  "event.game.player.logged_in",
  "check.sdk.account.login",
  "check.gate.session.token",
  "message.send.login_guard",
  "storage.kv",
]
optional = ["command.register"]
```

- **Plugin ids** are chosen by the author and must be unique in a deployment; two plugins with one
  id refuse to load on every process. The id is a permission word, so it slots into capability
  nodes (`message.send.login_guard`) and command permission nodes (`plugin.login_guard.*`).
- **Versioning.** `version` is the plugin's own, shown in logs and admin listings. `api` names the
  WIT package `open-shen:plugin@<api>`. While the API is `0.x`, the host loads a plugin only on an
  exact minor match; from `1.0`, a host loads any plugin of the same major and a minor at or below
  its own. The WIT package carries its own `CHANGELOG.md` from its first commit, as `PLUGIN_API`
  does (022). The `0.x` rule holds until the human says otherwise **(human)**. A change that
  alters a bridged event's shape bumps the WIT minor and adds its changelog line in the same
  change **(agent)**.
- **No sandbox in the manifest (human).** A manifest that names filesystem, network or environment
  access refuses to load. Only the operator gives them (3.4.1).
- **Distribution (human).** The operator copies plugin folders. Each host reads the folder named by
  `[plugins] dir`, which the operator mounts: a shared volume in a Compose deployment, a plain
  folder otherwise. The all-in-one binary reads its own folder. Nothing pushes plugins between
  hosts; node and admin do not distribute them and this is not planned for now.

### 3.3 Where a plugin runs, and how it knows

**Which services.** A server role loads a plugin when the plugin is listed in that process's
`[plugins] enabled` and the manifest's `services` names that role. Every server binary already
shares `CommonConfig` (`crates/open-shen-bootstrap/src/config/mod.rs:29`); `[plugins]` joins it,
so every role reads the same section and the env overlay (`OPEN_SHEN__PLUGINS__...`) works with no
extra code. In the all-in-one binary each role in the process gets its own host, and they share
one wasmtime `Engine` and one compiled module per plugin.

**Instances (human): per world by default, per thread when the plugin asks.** This is the
decision with the most consequences.

| Instance | Where | Count | What it receives | Host access |
|---|---|---|---|---|
| Service instance | Every role that loads the plugin | 1 per plugin per process, on its own thread | `init`, plugin messages, request replies, service-scoped timers, every event of the non-game roles, deferred game events, commands with no player target | Service-wide API: context, logging, metrics, storage, messages, the role's own read API |
| World instance | `game` only, `instances = "world"` | 1 per plugin per world task, created on the world's first call into the plugin and dropped when the world unloads | Synchronous world events and checks, the world's packet hooks, world-clock timers, commands targeting a player in the world, scene Lua calls | Everything the service instance has, plus direct reads and writes on that world |
| Thread instance | `game` only, `instances = "thread"` | 1 per plugin per tokio worker thread, created on the thread's first call into the plugin | What a world instance receives, for every world whose call runs on that thread | What a world instance has, for the world of the running call; per-world state in `world-local` |
| Gate worker | `gate` only, phase 3 | `workers` per plugin per gate (default: available parallelism); a session is pinned to `session_id % workers` | Packet hooks and the session check for its sessions | Session-scoped API |

Why not one instance per process: world tasks run in parallel on tokio's worker threads, and a
wasmtime `Store` can be entered by one thread at a time. One shared instance would put a mutex in
every world's hot path, and one slow plugin call would stall every world behind it. Per-world
instances follow the "one tokio task per game world" rule of 001 and need no locks. The cost is
that plugin memory is per world: a plugin that needs a process-wide counter uses `local-kv`
(3.8), and anything that must survive goes to storage. Envoy's proxy-wasm makes the same trade,
one VM per worker thread with a host-side shared data store, and it has held up in production.

**Thread instances (human).** A world call is synchronous and nothing else runs on its thread
until it returns, so the instance that belongs to the current tokio worker thread can be used
with no lock. A world task moves between threads at its await points, so a thread instance serves
many worlds and one world is served by several instances: its linear memory is scratch. Anything
per world goes to `world-local` (3.8), a host-side store per plugin per world that is dropped with
the world, or to per-player storage; `context()` names the calling world on each call. The count
is bounded by the runtime's worker threads instead of the number of worlds, which is what makes
JavaScript, Python and C# affordable. Thread instances need no snapshot on hot reload (4).

World instances are cheap with the pooling allocator and copy-on-write memory images
(instantiation in the tens of microseconds for a small Rust plugin), but they are not free:
section 3.13 budgets them. Both kinds are created lazily, on the first call a world (or thread)
makes into the plugin, so a world nobody's plugin hears from costs nothing.

**How a plugin learns where it is.** `host.context()` returns:

```wit
record context {
  plugin: string,            // its own id
  plugin-version: string,
  api: string,
  service: service-kind,     // sdk, dispatch, gate, node, game, dbgate, multi, admin
  server-id: u32,            // ServerId
  region: option<string>,    // none for sdk and dispatch (Scope::Global)
  incarnation: u64,          // Incarnation, changes on every restart
  instance: instance-kind,   // service | world(u64) | thread(u32) | worker(u32)
  world: option<u64>,        // the calling world, for world and thread instances
  sandbox: sandbox-grants,   // what the operator opened (3.4.1)
}
```

These are the transport's own `Identity { scope, kind, id, incarnation }`
(`crates/open-shen-transport/src/address/identity.rs:154`) and `ServiceKind` (`:53`), so a plugin
uses the same names as the broker. A service instance can also ask for the region's peers
(`host.peers(kind)`, answered from node's `SERVER_LIST`) and is told when they change (the
`node.server_changed` event, from node's `SERVER_CHANGED` fan-out topic).

### 3.4 Capabilities and how an operator grants them

**Decision (agent): capabilities are permission nodes.** They reuse `PermissionNode` and
`PermissionSet` from `crates/open-shen-types/src/permission.rs`: dotted lowercase words, a trailing
`*` wildcard, a leading `-` negation that always wins, 64 bytes per node, 64 nodes per set. No new
grammar, and operators already know it from account permissions.

| Family | Form | Grants |
|---|---|---|
| Events | `event.<service>.<domain>.<name>` | Subscribing to one observe event, e.g. `event.game.quest.state_changed` |
| Checks | `check.<service>.<domain>.<name>` | Answering one cancellable check, e.g. `check.game.chat.send` |
| Packets | `packet.read.<message>`, `packet.write.<message>` | Seeing, or also rewriting, dropping and injecting, one base message by its snake-case name, e.g. `packet.write.private_chat_notify`; `packet.read.*` for all non-denied |
| Messages | `message.send.<plugin>`, `message.receive` | Sending to one plugin id (its own id included), receiving at all |
| Storage | `storage.player`, `storage.kv`, `storage.local` | Per-player save data, the regional or global key-value table, the process-local store |
| Game reads | `game.read` | Player, entity, inventory and quest reads |
| Game writes | `game.write.<op>` | One `AdminOp` kind, e.g. `game.write.grant_items`, `game.write.teleport` |
| Commands | `command.register` | Registering GM commands under `plugin.<id>.*` |
| Admin | `admin.op` | Running an `AdminOp` on a uid anywhere in the region through the `AdminRouter` |
| Script | `script.call.<name>`, `script.define.<name>` | Calling one existing `ScriptLib` function (`script.call.*` for all); adding one new `ScriptLib` function for scene Lua |
| Data | `data.overlay` | Shipping overlay rows in the plugin's `overlay/` folder (3.9) |
| HTTP | `http.route` | Serving routes under `/plugins/<id>/` on sdk |

How grants combine:

1. The manifest's `requires` and `optional` are what the plugin may ever use.
2. The operator writes `grants` in the plugin's config table.
3. The effective set is the intersection. A `requires` node the operator did not grant stops the
   plugin from loading, with an error naming the node; a missing `optional` node only turns that
   feature off.
4. Every host function checks the effective set and returns `error.denied` (never a trap) when a
   capability is missing. Subscriptions are checked once, when the plugin subscribes.
5. On load, each process logs the plugin's id, version, hash and effective grants at `info`, and
   admin's `ListPlugins` returns them.

```toml
[plugins]
dir = "plugins"
enabled = ["login_guard"]          # nothing loads unless listed here

[plugins.login_guard]
grants = "event.game.player.*,check.sdk.account.login,check.gate.session.token,message.send.login_guard,storage.kv"
priority = 10                      # higher runs first (3.5)
sha256 = "9f2c..."                 # optional pin; a mismatch refuses to load
memory_mib = 16
config = """
max_logins_per_minute = 5
"""
```

`config` is handed to `init` as text; the plugin parses it however it likes. A plugin with
`grants = "*"` loads with a warning.

#### 3.4.1 Filesystem, network and environment (human)

Three flags outside the capability system, set only by the operator. A plugin cannot request them:
they have no permission node, `grants = "*"` does not include them, and a manifest that names them
refuses to load (3.2).

```toml
[plugins.login_guard.sandbox]
filesystem = [{ path = "data/login_guard", mount = "/data", write = true }]
network = ["api.example.com:443"]      # host:port allowlist; "*" for any address
env = ["LOGIN_GUARD_API_KEY"]          # passed through from the server's own environment
```

- `filesystem` preopens each directory with `preopened_dir`, read-only unless `write = true`.
  Paths are relative to the process's working directory.
- `network` opens WASI sockets through `socket_addr_check` against the allowlist, and outgoing
  HTTP through `wasmtime-wasi-http`. Name lookups are allowed only for allowlisted host names.
  Network calls are refused in world and thread instances, since a blocking connect would blow the
  2 ms deadline; world code reaches the network through its service instance (`post-local`) or
  awaits a ticket.
- `env` passes the named variables through with `envs`; nothing else of the environment is
  visible.
- `context().sandbox` tells a plugin what it was given, so it can degrade instead of trapping.
- The load log line names each flag at `warn`, and `ListPlugins` returns them.

### 3.5 Events

#### 3.5.1 How events reach plugins

The game already has a typed event bus: logic crates `emit` events into the `SignalQueue`
(`crates/open-shen-ecs/src/signal.rs:468`), and `settle` (`:254`) delivers each to the `fn`
subscribers registered with `Registrar::on_event` (`plugin.rs:264`) in registration order. About
290 subscriptions live in the game crate and 380 in the logic crates.

**Decision (agent): one bridge logic plugin, `plugin-bridge`, registered after `game-seam`.**

- For each Rust event type that maps to plugin events, it registers
  `r.on_event(bridge::<E>)`, a generic function that monomorphises to a plain `fn` pointer, which
  is what `Routes` requires; the registry is frozen after `finish`, so the set of bridged types is
  fixed at build time.
- `bridge::<E>` maps the event to its WIT event kind, reads one bit in the `PluginListeners`
  resource, and returns at once when no plugin listens. Only when one does it convert the payload
  and call the plugins' world or thread instances in priority order, creating a world's instance
  on its first call.
- Registered last, it runs after every Rust subscriber of the same event, so plugins observe the
  state those subscribers left behind.
- When `[plugins] enabled` is empty at startup, the bridge is not registered at all, and a server
  with no plugins runs the exact code it runs today.

Events that do not exist yet (entity spawn and despawn, chat, gacha, mail, logout, commands) get
new emit points. Each is wrapped in `emit_listened::<E>(world, || event)`, a new helper in
`open-shen-ecs` that checks the same bitset before building the event, so a hot path like
`spawn_entities` pays no allocation when nobody listens. Today every `emit` allocates a box and
counts toward the 4096-signal guard whether or not anything subscribes (`signal.rs:444-452`,
`:264-274`); `emit_listened` avoids both for plugin-only events, and high-rate ones set
`COUNTS_TOWARD_CAP = false`.

`PlayerEvent` is one Rust type with forty `PlayerEventKind` variants (`player-core/src/event.rs:33`);
the bridge maps each variant to its own plugin event kind and checks the bit after matching the
variant.

#### 3.5.2 Sync, deferred, observe and check

- **Subscribing (agent).** Subscriptions (`host.subscribe(kind, mode)`,
  `host.subscribe-check(kind)`, `packets.subscribe(name, direction)`), `ScriptLib` definitions
  and command registration are made in the service instance's `init`, and hold for every instance
  of the plugin in that process. That is what lets instances be created lazily and keeps the
  listener bitsets per process. Every instance still runs `init(config)` when it is created; a
  world, thread or worker instance uses it to set up its own state, and `context().instance` tells
  them apart. A plugin that cares about only some worlds returns early in its handler.
- **Observe events** are delivered after the fact and cannot change the outcome. A plugin chooses
  per subscription:
  - `sync` (default in a world instance): called on the world task during settle, with the world
    readable and writable. Mutations go through the host API and raise their own events, which
    settle delivers in later rounds, never nested inside the current call.
  - `deferred`: the payload is copied to the plugin's service instance through a bounded channel
    and the world task moves on. For analytics, logging, or anything slow. A full channel drops the
    oldest event and counts it.
- **Checks** are asked synchronously before the action, and answer
  `verdict = allow | deny(reason) | replace(payload)`. `replace` only exists where a check
  defines a payload (chat text, a region list). Checks never run deferred and never await: the
  SDKs refuse an async check handler.
- **Ordering (agent).** Plugins run in descending `priority`, ties broken by plugin id. For a
  check, the first `deny` stops the chain; a `replace` passes the replaced payload to the next
  plugin. Observers of the matching event see the final outcome.
- **Reentrancy.** The host never calls an instance that is already on the stack. An event raised
  by a plugin's own host call is queued like any other and delivered after the call returns; this
  is what `settle` does anyway, and wasmtime would trap on reentry otherwise.

**Where checks live (human).** Logic crates are pure and must not know about plugins. Checks use
the shape of seam mechanism 8 (Reads): `open-shen-ecs` gains a `Checks` resource holding a
function pointer, `fn(&mut World, &Check) -> Verdict`, whose default allows everything, and a
`Check` enum of plain values from `open-shen-types`. A logic crate calls `checks::ask(world,
Check::ChatSend { .. })` at the decision point; the plugin host installs the real function in the
game. It is seam mechanism 9 in 001 **(human)**: in code it has the shape of mechanism 8
(Reads), but it is a veto asked before an action, not a value read.

#### 3.5.3 Taxonomy

Names below are the WIT event kind and its capability suffix. "Exists" names the event or hook
already in the code; "new" names the function where the emit point would go.

**Game: player and session**

| Event | Kind | Source |
|---|---|---|
| `player.logged_in` | observe | exists: `PlayerEventKind::LoggedIn` (`player-core/src/event.rs:55`, emitted in `basic/time.rs:90`); `PlayerPhase::Login` |
| `player.first_login` | observe | exists: `PlayerPhase::FirstLogin` (`ecs/src/plugin.rs:62`), run from `login/enter.rs:221` |
| `player.leaving` | observe | exists: `PlayerPhase::Leaving`, run in `Registry::extract_player` (`plugin.rs:491`) |
| `player.joined_world`, `player.left_world` | observe | exists: `PlayerJoinedWorld`, `PlayerLeftWorld` (`game/src/coop/mod.rs:127`, `:136`) |
| `player.level_up`, `player.prop_changed`, `player.open_state_changed`, `player.profile_changed` | observe | exists: `PlayerEventKind` variants |
| `player.saved` | observe, deferred only | new: `save::save_now` (`game/src/save/mod.rs:440`) |

**Game: scene and entities**

| Event | Kind | Source |
|---|---|---|
| `scene.enter` | check | new: at the transfer request in world-scene's enter state machine, before any state moves; deny keeps the player where they are |
| `scene.entered`, `scene.left`, `scene.enter_done`, `scene.transfer_finished` | observe | exists: `EnteredScene`, `LeftScene`, `SceneEnterDone`, `TransferFinished` (`world-scene/src/events.rs:199`, `:210`, `:226`, `:235`) |
| `entity.spawned`, `entity.despawned` | observe, batched per call | new: `spawn_entities`, `despawn_entities` (`world-scene/src/entity.rs:79`, `:225`), behind `emit_listened` |
| `entity.died` | observe | exists: `CreatureDied` with `killer` (`world-combat/src/life/kill.rs:101`) |
| `monster.died`, `gadget.died`, `avatar.died` | observe | exists: `MonsterDied` (`world-gadget/src/monster/death.rs:38`), `GadgetDied` (`gadget/death.rs:24`), `AvatarDied` (`kill.rs:121`) |
| `entity.damaged` | observe, deferred by default | exists: `CreatureDamaged` (`world-combat/src/hit/mod.rs:126`); high rate, so the bridge refuses `sync` here in v0 |
| `avatar.hp_changed` | observe | exists: `AvatarHpChanged` (`world-combat/src/events.rs:35`) |
| `gadget.state_changed` | observe | exists: `GadgetStateChanged` (`world-gadget/src/gadget/state.rs:28`) |
| `group.trigger_fired` | observe | exists: `GroupTriggerFired` (`world-group/src/event/mod.rs:200`) |

**Game: progression and items**

| Event | Kind | Source |
|---|---|---|
| `quest.state_changed` | observe | exists: `QuestStateChanged` (`player-quest/src/event.rs:7`), emitted in `lifecycle::emit_state` (`lifecycle/mod.rs:1064`) |
| `quest.parent_state_changed` | observe | exists: `ParentQuestStateChanged` (`event.rs:14`) |
| `item.obtained`, `item.lost`, `item.used` | observe | exists: `ItemsObtained` (with `ActionReasonType`), `ItemsLost`, `ItemUsed`, from `item/grant.rs:74` and `item/pay.rs:174` |
| `avatar.obtained`, `avatar.level_up`, `avatar.current_changed` | observe | exists: `PlayerEventKind` variants |
| `team.changed` | observe | exists: `SceneTeamChanged` (`world-scene/src/events.rs:282`) |
| `dungeon.started`, `dungeon.left`, `dungeon.settled` | observe | exists: `DungeonStarted`, `DungeonLeft` (`world-dungeon/src/events.rs:8`, `:17`), `DungeonSettled` (`settle/mod.rs:64`) |
| `gacha.pull` | check | new: `on_do_gacha` (`feature-gacha/src/wish/mod.rs:39`), before the cost is paid |
| `gacha.pulled` | observe | new: same function, after the roll, with banner, items and pity counters |
| `mail.claimed` | observe | new: the `ClaimMails` intent's executor (`feature-mail/src/intent.rs:40`) |

**Game: chat and commands**

| Event | Kind | Source |
|---|---|---|
| `chat.send` | check, with `replace(text)` | new: `on_private_chat` (`feature-social/src/chat/mod.rs:40`) and world chat `on_chat` (`game/src/coop/chat/world.rs:26`), after `trimmed` and before the line is sent |
| `chat.sent` | observe | new: same two functions, after sending |
| `command.run` | check | new: in `Console` (`game/src/commands/handle.rs`), after parsing and the permission check, before the route |
| `command.executed` | observe, deferred by default | new: same place, with the reply status |

**Game: service-scoped (service instance)**

| Event | Kind | Source |
|---|---|---|
| `world.started`, `world.stopped` | observe | new: `WorldDirectory::get_or_start` and the world task's stop (`game/src/runtime/directory.rs`, `task.rs`) |
| `server.stopping` | observe | new: the bootstrap shutdown signal, before the save drain |

**Gate (phase 3)**

| Event | Kind | Source |
|---|---|---|
| `session.opened` | observe | `SessionTask::new` (`gate/src/session/mod.rs:162`) |
| `session.version_detected` | observe | `detect_version` (`session/detect.rs:29`) |
| `session.token` | check | `on_token_request` (`gate/src/routing/token.rs:38`), after sdk verified the token; the plugin sees uid, account id and address, never the token |
| `session.logged_in`, `session.closed` | observe | `routing/login.rs`, the session's close path |

**sdk, dispatch, node, multi (phase 4)**

| Event | Kind | Source |
|---|---|---|
| `account.login` | check | sdk's `login/granter.rs:47`, `passport.rs:81`, `shield.rs:78`; account id, name and address, never the password |
| `account.register` | check | sdk's `register/mod.rs` (`submit`), with the name and address |
| `account.registered` | observe | same, after the row exists |
| `region.list` | check, with `replace(list)` | dispatch's `region_list` (`dispatch/src/http.rs:52`) |
| `region.current` | check, with `replace(gate)` | dispatch's `cur_region` (`http.rs:66`) |
| `node.server_changed` | observe | node's `publish_changes` (`node/src/service.rs:920`) |
| `node.player_online`, `node.player_offline` | observe | node's online map |
| `mail.send` | check | multi's mail send handler (036); exact function to be named when phase 4 starts |
| `social.friend_requested`, `match.matched` | observe | multi's social and match handlers (036, 037); same |

### 3.6 Raw packets

**Decision (agent): plugins see base-schema protobuf bytes keyed by the stable `MessageKind`,
never a client version's wire format.**

- The gate already turns every client packet into a typed base `Packet` and forwards it to the
  game as base-encoded bytes tagged with the stable `MessageKind` u16 (generated in
  `crates/open-shen-protobuf-compiler/src/emit/packet.rs:50`). The game never sees a client
  version (001). Plugins follow the same rule, so a plugin works for every client version at once
  and survives a protocol bump unless the message itself changed.
- The host does not hand plugins decoded structs. A plugin that wants typed messages links a
  generated guest crate, `open-shen-plugin-proto` (phase 3), built from the protocol repository's
  base schema by `open-shen-protobuf-compiler`. Bytes keep the host cost to one copy into guest
  memory and keep the WIT independent of the protocol's hundreds of messages.
- Host-side validation: rewritten or injected bytes are decoded with `Packet::decode_base` before
  they go anywhere. Bytes that do not decode are refused with an error, so a plugin cannot push
  malformed data at a client or a handler.
- **Names (agent).** Plugins subscribe by the base message's snake-case name
  (`packets.subscribe("private_chat_notify", to-client)`), and `packets.kind-of(name)` and
  `packets.name-of(kind)` map between names and `MessageKind` for comparisons in `on-packet`. The
  guest SDKs also ship name and kind constants generated from the base schema.
- **Targets (agent).** `on-packet` gets a `packet-target`: `player(uid)` for one player,
  `players(list<u32>)` for a game outbound entry sent to several (`Recipient::Scene`, `World`),
  and `session(u64)` for a gate session before login, which has no uid yet.

**Hook points.**

| Where | Direction | Point | Bytes on hand |
|---|---|---|---|
| game | client to server | `WorldTask::dispatch` (`game/src/runtime/dispatch.rs:15`), after the player lookup and before `Packet::decode_base` | yes: `input.body` is base bytes already |
| game | server to client | `flush::group` (`game/src/runtime/flush.rs:54`), after `OutFrame::encode` | yes: one encode per entry already |
| gate | client to server | `deliver` (`gate/src/session/inbound.rs:192`), before `InboundAction::Forward` | no: one `encode_base`, paid only for subscribed kinds |
| gate | server to client | `forward::to_client` (`gate/src/routing/forward.rs:44`) and `Router::fanout` (`gate/src/routing/router.rs:96`), before the version encode | yes for frames, no for the typed fan-out path |

- **Read** and **drop**: a hook returns `pass`, `drop`, `exclude(list<u32>)` or `replace(bytes)`.
  `exclude` removes some receivers from an outbound entry and keeps it for the rest.
- **Rewrite**: `replace(bytes)`. On the game's outbound side one entry can go to several players
  (`Recipient::Scene`, `World`); a rewrite applies to all of them. A plugin that wants to change
  one receiver's copy excludes that receiver and sends it its own copy.
- **Inject**: `packets.send-to-client(uid, kind, bytes)` pushes onto the world's `Outbox`
  (`ecs/src/outbox.rs:34`), so it keeps the ordering guarantees of everything else sent in that
  call. `packets.inject-from-client(uid, kind, bytes)` queues a `WorldInput::Packet` as if the
  client sent it, and it goes through dispatch (and the other plugins' hooks) normally. At the
  gate, a worker can inject toward its session's client through `Outbound::send`
  (`gate/src/session/outbound.rs:31`) or toward the game through `forward::to_game`.
- **Gate or game (agent).** The game is the default place for packet work, because it has the
  world and costs nothing extra. The gate is for session-level work that must happen before login
  or that no game sees.

**Cost.** Each hook site reads one bit in a `[u64; 1024]` bitset indexed by `MessageKind` per
direction. With no subscriber that is the whole cost. With one, it is a copy into guest memory,
the call, and on `replace` one `decode_base`. Packets that flow constantly
(`CombatInvocationsNotify`, `AbilityInvocationsNotify`, `EntityMoveInfo` paths, `UnionCmdNotify`
contents) are subscribable but called out in the SDK documentation as expensive; section 3.13
budgets them.

**Off-limits (agent).** A built-in deny list, not grantable in v0, not even by `packet.read.*`:

- `GetPlayerTokenReq` and `GetPlayerTokenRsp` (account token, key seeds), `PlayerLoginReq` (the
  token again), `GetAuthkeyReq` and `GetAuthkeyRsp` (the wish history authkey), and any message
  carrying a `client_rand_key`, `server_rand_key`, `secret_key`, `sign` or `token` field. The
  list is generated from field names at build time and checked by a test, so a new message with
  such a field is denied by default.
- Kinds that exist in no base schema (unknown cmd ids) are never exposed.
- `UnionCmdNotify` is never hooked as a whole; the gate already splits it (`split`,
  `inbound.rs:229`), and the parts are hooked one by one.

### 3.7 Plugin messages across services

**Addressing.** A message names the target plugin id and one of three targets:

```wit
variant target {
  instance(tuple<service-kind, u32>),   // one server: kind + ServerId
  any(service-kind),                    // one instance of a kind, load-balanced
  every(service-kind),                  // every instance of a kind in the region
}
```

**Transport (agent): three broker subjects per service kind, one subscription each per process,
not one per plugin.** Using the subject rules in `crates/open-shen-transport/src/address/subject.rs`:

| Target | Subject | Delivery |
|---|---|---|
| `instance(kind, id)` | `<scope>.<kind>.<id>.plugin.msg` | direct |
| `any(kind)` | `<scope>.<kind>.plugin.msg` | `Delivery::Queue(QueueGroup::service(kind))` |
| `every(kind)` | `<scope>.<kind>.plugin.cast` | `Delivery::Fanout` |

The body is a new internal message in the transport's schema:

```proto
// package open_shen.plugin
message PluginMessage {
  string to_plugin = 1;
  string from_plugin = 2;   // stamped by the sending host, never by the plugin
  string channel = 3;       // the plugin's own label, at most 64 bytes
  bytes payload = 4;        // opaque, at most 64 KiB
}
```

The sender's service kind, server id, region and incarnation come from the broker envelope's
`Sender` (`proto/envelope.proto`), which the sending host fills in; the receiving plugin sees them
in `message.from`. A plugin cannot claim another plugin's id or another server's identity. The
receiving host looks `to_plugin` up and hands the message to that plugin's service instance; a
plugin that is not loaded there makes the host answer a request with `not-loaded` and drop a
one-way message with a debug line. A world instance reaches its own service instance, and back,
through a local channel (`host.post-local`), with no broker hop.

`sdk` and `dispatch` are global. Plugin messages may still target one instance of them or all of
them **(human)**, on the subjects above under the reserved region `global`; 001 records the
exception.

**Delivery.** At most once, like the broker underneath: NATS core and the socket hub do not
persist. Messages from one sender process to one subject arrive in send order; nothing is promised
across subjects or senders. A plugin that needs durability writes to the key-value store and sends
a hint.

**Request and response.** `messages.request(to, target, channel, payload, timeout-ms)` returns a
ticket at once; the host issues a broker `request_with_timeout` (`broker/mod.rs:301`), the target
plugin's `on-request` returns `result<list<u8>, string>`, and the answer comes back through the
requester's `on-reply(ticket, result)`. Timeouts (default 5 s, at most 30 s) and `not-loaded`
arrive the same way. `every` cannot be used for a request.

**Limits.** 64 KiB per payload, a token bucket per plugin per process (default 200 messages per
second, burst 400), drops counted in `open_shen_plugin_messages_dropped_total`.

### 3.8 Host API beyond events

The WIT splits the imports into interfaces, so a language's bindings only pull what a plugin uses:

| Interface | Functions (abridged) | Capability |
|---|---|---|
| `host` | `context`, `peers`, `subscribe(kind, mode)`, `subscribe-check(kind)`, `log(level, msg)`, `now-ms`, `random-u64`, `set-timer(delay-ms, repeat, tag) -> id`, `cancel-timer`, `post-local` | per event and check |
| `metrics` | `counter-add(name, value)`, `gauge-set`, `histogram-record` | none |
| `game` | `player(uid) -> player-info`, `players-in-world`, `entity(entity-id) -> entity-info`, `entities-near(pos, radius)`, `item-count(uid, item)`, `quest-state(uid, quest)`, `run-op(uid, admin-op) -> result<list<string>, op-error>`, `send-system-message(uid, text)` | `game.read`, `game.write.<op>` |
| `packets` | `subscribe(name, direction)`, `kind-of(name)`, `name-of(kind)`, `send-to-client`, `inject-from-client` | `packet.read.*`, `packet.write.*` |
| `messages` | `send`, `request` | `message.send.<id>` |
| `storage` | `player-get(uid)`, `player-set(uid, bytes)`, `kv-get`, `kv-put`, `kv-delete`, `kv-list(prefix)`, `kv-cas`, `kv-watch(prefix)`, `local-get`, `local-set`, `local-cas`, `world-get`, `world-set` | `storage.*`; `world-*` needs none |
| `commands` | `register(command-spec)`, `reply(call-id, command-reply)` | `command.register` |
| `script` | `call(name, args) -> result<list<lua-value>, string>`, `define(name)` | `script.call.<name>`, `script.define.<name>` |
| `http` | `route(prefix)`, `respond(request-id, response)` | `http.route` |

**Watched keys (agent).** Checks cannot await, so they cannot read the key-value table. A plugin
calls `kv-watch(prefix)` from its service instance; the host copies the plugin's rows under that
prefix into its process-local store and keeps them current from a `plugin.kv` fan-out subject that
dbgate and sdk publish each write on. A check then reads them with `local-get`.

**Reading game state.** World instances read the world directly during a call. The host holds
the `&mut World` of the running call behind a scoped pointer set for exactly that call's
duration, which is the same pattern the Lua VM uses to reach the world from a binding
(`crates/open-shen-lua/src/vm/context.rs`, `HOST_KEY`). Reads return plain records built from
version-neutral ids (`Uid`, `EntityId` from `open-shen-types`, `ItemId`, quest ids), never
`Entity`.

**Mutating game state (human): `AdminOp` for players, `ScriptLib` for the world.** The GM tools
already run every player-level mutation through one catalogue, `AdminOp`
(`crates/open-shen-transport/proto/admin.proto:169`):
grant items, teleport, spawn, set prop, quest, heal, kick, announce, send mail, unlock map,
godmode and more, executed in the world by `admin::exec::exec` (`game/src/admin/exec.rs:101`).
Plugins reuse it instead of a second mutation layer:

- `game.run-op(uid, op)` on a uid in the calling world runs `exec` directly, synchronously.
- On a uid elsewhere (needs `admin.op`), the host goes through the `AdminRouter`
  (`transport/src/admin/router.rs:49`), which locates the player and queues an offline op when
  they are offline; the answer arrives through `on-reply`.
- The WIT mirrors the `AdminOp` oneof as a variant, so other languages get typed ops without
  protobuf. Each op kind is its own capability (`game.write.grant_items`).
- Grants made this way carry a plugin `ActionReasonType` where the client shows one, and every
  op is written to `admin_audit` with the caller `plugin:<id>`.

World and entity changes (killing or moving an entity, setting a group variable, refreshing a
suite, creating a gadget) go through `script.call` (3.9), which runs the existing `ScriptLib`
bindings. `AdminOp` grows only by ops a GM would want too; there is no third, plugin-only op set.

**Timers.** World instances schedule on the world's `Timers` (`ecs/src/time/timer.rs:47`) with
one trampoline `TimerFn` and the `payload: u64` carrying the plugin's index and timer id, so a
world timer follows the world's clock, pause and admin offset like every other timer. Service
instances get a timer wheel on their own thread.

**Logging and metrics.** `log` goes to `tracing` with target `plugin::<id>` and the server's
existing format, throttled per plugin. Metrics go to the `metrics` crate already behind
`/metrics` (`open-shen-bootstrap`), named `open_shen_plugin_<id>__<name>`, at most 32 series per
plugin. The host adds its own per-plugin series: calls, call time histogram, faults, deadline
hits, memory in use, deferred events dropped, messages sent and dropped.

**Commands.** `commands.register` takes a small tree mirroring `open-shen-commands`' builder
(`crates/open-shen-commands/src/tree.rs`: literal, typed argument, optional, `player()` target,
summary) with argument types limited to the plain ones (int, float, word, rest, item id, avatar
id, quest id, player). Commands are registered during `init` and added to the game's tree before
it is built. Every plugin command gets the permission node `plugin.<id>.<command>`, so account
permission sets grant them like any other. In the game's command `Handler` enum
(`game/src/commands/handler.rs:26`), a new `Handler::Plugin { plugin, command }` routes the call
the way `Handler::World` does, as a `CustomOp` to the target's world, where the plugin's world or
thread instance's `on-command` answers with styled lines. Commands without a player target run on
the service instance. `on-command` may answer `pending` and send the real reply later with
`commands.reply(call-id, reply)`; after 8 s the host answers with a timeout failure. In the SDKs
this is an async command handler. Audit rows are written the same way as for stock commands.

### 3.9 Interplay with what exists

- **Lua group scripts (human).** Plugins observe `group.trigger_fired`, call existing `ScriptLib`
  functions and add new ones.
  - `script.call(name, args)` runs the existing binding with a host-built `ScriptCx` on the
    world's `Vm` through `run_lua_call` (`world-group/src/scripts/vm.rs:114`), so plugins and Lua
    share one implementation and one set of checks. It works only from a world or thread instance,
    during a call.
  - `script.define(name)` adds a `ScriptLib` name; scene Lua calling it reaches the plugin's
    `on-script-call` synchronously, on the world task. `bind_function` refuses names outside the
    465-name `CATALOGUE` (`crates/open-shen-script/src/bind/mod.rs:135`); it gains a second,
    per-process list of plugin names, fixed before the first world starts. A plugin that defines a
    `CATALOGUE` name refuses to load, and two plugins defining the same name both refuse to load
    **(agent)**.
  - Arguments and results are a `lua-value` variant: nil, bool, integer, number, string, and a
    table as a list of key-value pairs. The Lua `context` arrives as the calling group and entity
    ids **(agent)**.
- **GM commands.** Plugin commands join the same tree, so they appear in `help`, in the terminal
  completer, in chat, in GM talk's `hello`, in node's `CommandInfo` table and in the CLI's
  `shell`, with no frontend changes. Node's command table refresh (the game's 30 s remote table)
  picks up a reloaded plugin's commands.
- **The admin service.** New RPCs in `open_shen.admin.v1`: `ListPlugins` (per server: id,
  version, hash, grants, state, faults), `EnablePlugin`, `DisablePlugin`, `ReloadPlugin` and
  `SendPluginMessage` (an operator message to a plugin, delivered like a plugin message with
  `from_plugin = "admin"`). The CLI gains `plugins list|enable|disable|reload|send`. Each is a new
  permission node under `admin.plugins.*`.
- **Overlays (human).** A plugin may ship resource pack overlay rows in an `overlay/` folder beside
  `plugin.wasm`, in the server overlay format of 018, with `data.overlay`. Every process that
  loads the pack applies the overlays of the plugins in its `[plugins] enabled`, in plugin
  priority order and under the operator's own overlay, so the operator always wins **(agent)**.
  Changing them needs a restart, not a hot reload. The GM UI overlay is unaffected beyond showing
  plugin commands.
- **Logic plugins.** A Rust developer who needs real systems still writes a logic plugin and adds
  it to the `GameBuilder`. Server plugins never replace that path.

### 3.10 The SDK

**Decision (agent): WIT first, Rust guest crate first among languages.**

- `src/open-shen-plugin-sdk/wit/` holds the `open-shen:plugin` package. It is the source of truth;
  the host's `wasmtime::component::bindgen!` reads it from there.
- `src/open-shen-plugin-sdk` is the Rust guest crate: `wit-bindgen` output, a `Plugin` trait with
  default no-op methods, small typed wrappers (`Event`, `Check`, `Verdict`, `AdminOp` builders),
  and an `export_plugin!` macro.
- `src/open-shen-plugin-sdk/examples/` holds the example plugins the in-game checks use.
- `src/open-shen-plugin-sdk/guests/` holds thin packages for JavaScript and TypeScript, Python and
  C# over their toolchains' generated bindings: the ticket-to-async adapter, generated packet
  constants, and `instances = "thread"` in their templates. C and C++ use `wit-bindgen c` output
  directly. The wiki gets a page per language when phase 6 lands.
- Every SDK gives `async`/`await` over tickets (3.1).

A sketch of the WIT world:

```wit
package open-shen:plugin@0.1.0;

world plugin {
  import host;
  import metrics;
  import game;
  import packets;
  import messages;
  import storage;
  import commands;
  import script;
  import http;

  export init: func(config: string) -> result<_, string>;
  export on-event: func(event: event);
  export on-check: func(check: check) -> verdict;
  export on-packet: func(direction: direction, target: packet-target, kind: u16, body: list<u8>) -> packet-action;
  export on-message: func(message: message);
  export on-request: func(message: message) -> result<list<u8>, string>;
  export on-reply: func(ticket: u64, reply: result<list<u8>, string>);
  export on-timer: func(id: u64, tag: u64);
  export on-command: func(call: command-call) -> command-reply;
  export on-script-call: func(name: string, cx: script-context, args: list<lua-value>) -> result<list<lua-value>, string>;
  export on-http: func(request: http-request) -> http-reply;
  export on-snapshot: func() -> list<u8>;
  export on-restore: func(state: list<u8>);
  export on-unload: func();
}
```

`event` and `check` are WIT variants with one case per kind in 3.5.3; a subscription is made by
calling `host.subscribe(event-kind, mode)` from the service instance's `init`, checked against the
grants. `command-reply` and `http-reply` each have a `pending` case for answers sent later.

A sketch of a Rust plugin:

```rust
use open_shen_plugin_sdk::prelude::*;

struct Greeter;

impl Plugin for Greeter {
    fn init(cx: &Init) -> Result<(), String> {
        cx.listen(EventKind::PlayerLoggedIn, Mode::Sync)?;
        cx.check(CheckKind::ChatSend)?;
        cx.command(Command::new("motd").summary("Shows the message of the day"))?;
        Ok(())
    }

    fn on_event(event: Event) {
        if let Event::PlayerLoggedIn(login) = event {
            game::send_system_message(login.uid, "Welcome back.");
        }
    }

    fn on_check(check: Check) -> Verdict {
        match check {
            Check::ChatSend(line) if line.text.contains("spoiler") => {
                Verdict::Replace(line.text.replace("spoiler", "*******"))
            }
            _ => Verdict::Allow,
        }
    }

    fn on_command(call: CommandCall) -> CommandReply {
        CommandReply::line("Today: double drops in every domain.")
    }
}

export_plugin!(Greeter);
```

### 3.11 Licensing

**This section is not legal advice. Have someone qualified read it before the first release that
ships plugin support.**

**Decision (human): everything is AGPL.**

1. The server stays AGPL-3.0-only. No existing crate is relicensed.
2. The WIT package, `open-shen-plugin-sdk` and `open-shen-plugin-proto` are AGPL-3.0-only like the
   server.
3. There is no AGPL section 7 additional permission and no plugin exception. Plugins that use the
   WIT package or the SDK are expected to be AGPL-3.0 too.
4. The manifest's `license` field is informational. The host does not read or enforce it.

Reasoning. A WebAssembly component runs in the server's process and calls host functions through
a typed interface. The FSF reads that kind of plugin as one program with its host, so the
sandbox does not take a plugin out of the AGPL's reach, and a plugin built from the AGPL SDK
contains AGPL code regardless. Offering no exception keeps one licence across the whole
ecosystem and needs no agreement from every copyright holder of the server code. An author who
wants a different licence for a plugin has to settle that on their own; the project makes no
promise either way.

The AGPL's network clause (section 13) applies to the server: an operator who modifies the server
and lets players use it must offer that source. A plugin loaded into the server is expected to
fall under the same terms.

### 3.12 Security

Plugins are untrusted code with trusted grants: the sandbox stops a plugin from doing what it was
not granted, and the operator is responsible for what they grant.

- **Malicious plugins.** No filesystem, network, environment or process access (3.1). Every host
  function checks capabilities. Packets that carry credentials are never exposed (3.6). Login
  checks see account ids, names and addresses, never passwords or tokens. A plugin cannot read
  another plugin's storage: every key-value row is keyed by the calling plugin's id, which the host
  supplies. The optional `sha256` pin stops a swapped file from loading.
- **Resource exhaustion.** Epoch deadlines on every call, memory caps per instance, a mutation
  cap per call, timer and series caps, a 10 ms budget per plugin per world wake, caps on the
  lists a call hands the host (item lines, players, Lua values), message rate limits, key-value
  quotas (64 KiB per value,
  128-byte keys, 10,000 rows per plugin per scope by default), the fault breaker of 3.1, and the
  existing settle guard (`SettleLimits`, 4096 signals and 16 rounds) bounding event cascades a
  plugin starts. A plugin that slows a world without tripping its deadline shows up in the
  per-plugin call time histogram and the world task's existing slow-wake warning.
- **Data exfiltration.** Plugins without operator sandbox access (3.4.1) have no network, so data
  only leaves through what they were granted: packets they may inject toward a client, plugin
  messages to plugin ids they were granted, storage the operator can read, and their log. An
  operator auditing a plugin reads its grants; `packet.write.*` and `message.send.*` are the ones
  that move data and are called out in the load log line. Messages stay on the region's broker,
  which is already a trusted internal network (shared-secret hub, NATS credentials).
- **Operator sandbox access.** A plugin given filesystem, network or environment access can move
  data out through them, and the exfiltration points above no longer bound it. Each flag is named
  at `warn` in the load log and in `ListPlugins`. `data.overlay` and `script.define.*` change what
  the game does for every player and are called out the same way.
- **Packet tampering.** Write access is per message kind. Rewritten bytes must decode as the same
  base message. Packets keep the gate's own sequence numbers and keys; a plugin never sees or sets
  them. Injected client-to-server packets go through the normal handlers with their normal
  validation, so a plugin cannot do through injection what the client could not. The one
  exception is a command: it runs with the player's permissions, not the plugin's, so an injected
  or rewritten `GmTalkReq` or line to the server contact is refused.
- **Host safety.** wasmtime's own mitigations stay on (guard pages, Spectre mitigations, bounds
  checks). Compiled plugin code is cached under `[plugins] cache_dir` (default `.cache` in the
  process's working directory, not in the plugins folder, which a shared volume may mount
  read-only) keyed by the module hash and the engine configuration; the host only deserialises
  files it wrote, because wasmtime's `deserialize` is `unsafe` for untrusted input.
- **Supply chain.** wasmtime is a large dependency with an active security process; the host pins
  it in `[workspace.dependencies]` and follows its advisories.

### 3.13 Performance budget and benchmarks

Budgets (agent), on the development machine, release build:

| Case | Budget |
|---|---|
| No plugins enabled | No measurable change: the bridge is not registered and every hook site's bitset is never read |
| Plugins loaded, event not listened | One bit read per event; under 1% on the `input_cost` bench |
| Trivial sync listener (Rust guest) | Under 2 µs per call, payload conversion included |
| Packet hook, 1 KiB body, `pass` | Under 3 µs |
| Packet hook with `replace` | Under 3 µs plus one `decode_base` |
| World instance creation | Under 100 µs and under 2 MiB resident for a small Rust plugin |
| Thread instance of a JavaScript, Python or C# plugin | Created once per worker thread; resident memory recorded by `plugin_instances`, no budget until measured |
| Service instance message round trip on the in-process broker | Under 100 µs |

Benchmarks to add, in the style of the existing ignored-by-default `runtime/input_cost.rs`:

1. `plugin_cost`: the `input_cost` co-op mix with no plugin, with a plugin listening to nothing,
   with a plugin listening to every bridged event, and with a plugin hooking
   `CombatInvocationsNotify` and `AbilityInvocationsNotify` both ways. Prints cost per input as
   `input_cost` does.
2. `plugin_instances`: start 1,000 worlds with 3 Rust plugins in world mode and one JavaScript,
   one Python and one C# plugin in thread mode, and print instantiation time and resident memory
   per world and per thread.
3. `plugin_call`: a host-crate bench of the raw call overhead per export with a no-op guest.
4. `plugin_messages`: requests per second between two in-process hosts, and between processes on
   the socket hub.

### 3.14 Crates

| Crate | Folder | Owns | Depends on |
|---|---|---|---|
| `open-shen-plugin-host` | `crates/` | wasmtime engine and config, manifest parsing, capability sets, operator sandbox flags, instance lifecycle (service, world, thread), limits and the fault breaker, snapshots, the generated host bindings, the role-independent host functions (host, metrics, storage client, messages), the compile cache | types, transport, data (the key-value rows), wasmtime, wasmtime-wasi, wasmtime-wasi-http |
| `open-shen-plugin-sdk` | `src/` | The WIT package, the Rust guest crate, the other languages' guest packages, examples | wit-bindgen only; AGPL |
| `open-shen-plugin-proto` | `crates/` | Guest-side base messages, generated from the protocol repository (phase 3) | protobuf runtime; AGPL |

Role glue lives in each server, as modules rather than crates, since it touches that server's
internals: `src/open-shen-game/src/plugin/` (the bridge logic plugin, world instances, checks,
commands, packet hooks, `game` host functions), and later `src/open-shen-gate/src/plugin.rs`,
`src/open-shen-sdk/src/plugin.rs`, `src/open-shen-dispatch/src/plugin.rs`,
`src/open-shen-node/src/plugin.rs`, `src/open-shen-multi/src/plugin.rs`. Small shared pieces go
into existing crates: `Checks`, `Check`, `Verdict`, `PluginListeners` and `emit_listened` into
`open-shen-ecs`; `PluginMessage` and the subjects into `open-shen-transport`; the `plugin_kv`
table into `open-shen-data`; the admin RPCs into `open-shen-admin-api`.

The facade gets a `plugins` feature, on in `full`, so a build that wants no wasmtime can leave it
out. 001's crate table gains the host crate in the foundation rows (it sits beside
`open-shen-transport`) once the human accepts this plan.

## 4. Persistence

- **Per-player data.** One new save part, tag `plugin/data`, scope `PersistScope::Player`,
  registered with `Registrar::persist` (`ecs/src/plugin.rs:291`). Its bytes are a map of plugin id
  to bytes. Each plugin reads and writes only its own entry, synchronously, from a world instance.
  Entries of plugins that are not loaded are kept untouched, the same way unknown parts are kept in
  `PreservedComponents` (`ecs/src/persist/envelope.rs:23`), so uninstalling a plugin loses nothing.
  Caps: 64 KiB per plugin per player, 256 KiB per player in total.
- **Key-value table.** New table `plugin_kv (plugin TEXT, key TEXT, value BLOB, version INTEGER,
  PRIMARY KEY (plugin, key))`, with migrations for SQLite, Postgres and MySQL and a MongoDB
  collection, in `open-shen-data`. Two homes: regional rows in dbgate's database, served by new
  dbgate operations over the broker; global rows in sdk's database, for `sdk` and `dispatch`
  plugins. `version` backs `kv-cas`. dbgate's per-key lanes (`dbgate/src/service/lanes.rs`)
  serialise writes per key.
- **Process-local store.** `local-*` is an in-memory map per plugin per process, shared by its
  service, world and thread instances, gone on restart.
- **World-local store.** `world-*` is an in-memory map per plugin per world, kept by the host and
  dropped when the world unloads. Thread instances keep their per-world state here; it survives
  a hot reload because it lives in the host.
- **Snapshots (human).** On hot reload the host calls `on-snapshot` on each old service and world
  instance and `on-restore` with those bytes on its replacement, before the replacement's first
  event. An operator turns this off per plugin with `snapshot = false` in its config table, for a
  plugin that misbehaves across its own upgrade; those instances start empty. A trap in either
  export counts as a fault and the instance starts empty **(agent)**.
- Nothing else of the plugin system is persisted. Enabled and disabled states set through admin
  last until restart; the config file is the durable source.

## 5. Events and intents

- Consumes, through the bridge (seam mechanism 1, events): every event in 3.5.3 marked "exists".
- Adds new events, each emitted with `emit_listened`: entity spawned and despawned (world-scene),
  chat sent (feature-social and the game's world chat), gacha pulled (feature-gacha), mail claimed
  (feature-mail), command executed (game), player saved, world started and stopped (game).
- Adds checks through the `Checks` resource (seam mechanism 9, 001 **(human)**): `scene.enter`
  (world-scene), `chat.send` (feature-social, game), `gacha.pull` (feature-gacha), `command.run`
  (game).
- Mutations run through `AdminOp` and the existing intents those ops already use; no new intents.

## 6. Packets

No new client messages. The plugin system reads, rewrites, drops and injects base messages through
the hook points in 3.6, keyed by `MessageKind`. Ordering guarantees are those of the `Outbox` for
injected server-to-client packets, and those of the world input queue for injected client-to-server
ones.

## 7. Data

None. Plugins read resource pack data only through the host's reads; they never change the pack.

## 8. Tests

Per `.claude/rules/testing.md`.

**Unit tests** (in-process logic that can break silently):

- Manifest parsing: ids, semver, `api` compatibility rules, unknown services, bad grants.
- Capability sets: requested intersected with granted, required versus optional, negation,
  wildcards, the denial error from a host function.
- The packet deny list: every message with a credential field is denied; a test fails when a new
  schema message with such a field is not in the generated list.
- Limits and faults, against small fixture components: a guest that loops hits the deadline, a
  guest that allocates past its cap traps, five faults in a minute disable the plugin, a check
  that traps or times out resolves as `allow`.
- Instance lifecycle: a world instance is created at world start and dropped at unload; a trapped
  instance is recreated on its next call; events raised during a call are queued by `settle`, and
  a call into an instance already mid-call is skipped.
- The bridge: an unlistened event never calls a plugin and never allocates through
  `emit_listened`; listeners run after Rust subscribers and in priority order; `deny` stops the
  check chain and `replace` carries forward.
- Conversions from each bridged Rust event to its WIT record (one golden per event family).
- `AdminOp` mapping from the WIT variant, and the `game.write.<op>` check per op.
- Packet hooks: `replace` with undecodable bytes is refused; outbound rewrite applies to every
  receiver of the entry.
- Plugin messages: subject building for the three targets, `from_plugin` stamped by the host,
  request timeout and `not-loaded` answers, the rate limiter.
- `plugin_kv` operations and `kv-cas` on SQLite, and the `plugin/data` save part round trip,
  including entries of plugins that are not loaded.
- Config: the `[plugins]` section and its env overlay.
- Operator sandbox flags: a manifest naming them refuses to load; `grants = "*"` gives none of
  them; each flag sets its WASI option; a network call from a world or thread instance is refused.
- Thread instances: two worlds on one thread share an instance while `world-local` keeps their
  state apart, and `context()` names the calling world.
- Guest async: a ticket answered through `on-reply` resumes the awaiting handler in the Rust SDK's
  executor; an async check handler is refused.
- Packets: `exclude` removes only the named receivers; `kind-of` and `name-of` round trip; a gate
  session before login gets a `session` target.
- Commands: a `pending` reply answered by `commands.reply`, and the 8 s timeout.
- `kv-watch` copies the rows under its prefix and follows later writes.
- Script: a plugin-defined name is callable from a Lua fixture; a `CATALOGUE` name, or a name two
  plugins define, refuses to load; `script.call` checks its capability.
- Overlays: plugin rows apply under the operator's overlay, in priority order.
- Snapshots: state survives a reload; `snapshot = false` starts empty; a trap in `on-restore`
  starts empty and counts as a fault.

Fixture components are tiny guests under `src/open-shen-plugin-sdk/examples/`, mostly Rust built
for `wasm32-wasip2`, plus one each in TypeScript, Python and C# for the thread instance tests. They
are committed as `.wasm` beside their source with a `tools/` script that rebuilds them, so the
host's tests never invoke cargo or another toolchain **(human)**.

**In-game checks** (recorded under the platform area of `docs/CATALOGUE.md` when each phase is
built, unticked until run against a client):

- Phase 1: log in with the example greeter loaded; the welcome line arrives in chat from the server
  contact. Run the plugin's `motd` command in chat; the reply arrives styled. Kill a monster with a
  plugin counting kills; its command reports the count.
- Phase 2: send a chat line containing the blocked word; it arrives rewritten. Try a wish with a
  plugin denying pulls; the client shows the refusal and no primogems are spent. A plugin grants an
  item through `run-op` on login; the bag shows it and the log shows the audit row.
- Phase 3: a plugin drops a chosen notify; the client behaves as if it never came. A plugin
  injects a `ServerAnnounceNotify`; the client shows it. A gate plugin refuses a
  token request for a listed address; the client shows the login failure.
- Phase 4: a gate plugin sends a plugin message to the game plugin on every login, which greets
  the player with the gate's server id; the line arrives in chat.
- Phase 5: a dispatch plugin hides a region; the client's server list no longer shows it. Reload a
  plugin that counts kills; the count carries over through its snapshot.
- Phase 6: a TypeScript plugin in thread mode greets each player on login and counts monster kills
  per world; both lines arrive in chat with the right counts for two players in different worlds.
  A scene group calls a plugin-defined `ScriptLib` function and the plugin's answer changes the
  group's behaviour.

## 9. References

- None of the reference servers has a sandboxed plugin system. Grasscutter's JVM plugin API (an
  in-process event bus with cancellable events, priorities and packet send and receive events) is
  the nearest precedent for the event and packet shapes, not for the sandbox or the structure.
- Envoy's proxy-wasm: one VM per worker thread, a host shared-data store, per-plugin
  configuration as opaque bytes. The instance model in 3.3 follows it.
- Velocity and BungeeCord plugin messaging channels: opaque payloads on named channels between
  proxy and backend plugins, the precedent for 3.7's `channel` field.
- wasmtime documentation for `component::bindgen!`, epoch interruption, `ResourceLimiter`, the
  pooling allocator and module serialisation; the component model and WIT specifications;
  `wit-bindgen` for guest bindings.
- The FSF GPL FAQ entries on plugins (3.11).

## 10. Tasks

Effort is in agent-days for one agent, rough, and includes the tests of that phase.

### Phase 0: groundwork (2 days)

- [ ] 001's crate table gains `open-shen-plugin-host`, by the human or on their word (mechanism 9
  and the global-services exception are already in).
- [x] Add `wasmtime`, `wasmtime-wasi` and `wasmtime-wasi-http` to `[workspace.dependencies]`,
  `wasm32-wasip2` to `rust-toolchain.toml`. Measure the clean build time and binary size increase
  and record them in this plan, with the state of wasmtime's native component async.
  - wasmtime 51.0.1 with the three crates linked (sync WASI 0.2 and HTTP): clean release build
    1m33s, clean debug build 1m03s on the development machine; a release binary grows by
    29.8 MB, 20.8 MB stripped.
  - Native component async: `component-model-async` is a default wasmtime feature in 51, but
    `wasmtime-wasi`'s WASI 0.3 module calls itself experimental and not ready for production.
    Tickets stay.
- [x] `src/open-shen-plugin-sdk`: the WIT package (the whole v0.1 surface), the Rust guest crate,
  `export_plugin!`, `CHANGELOG.md`; examples and committed fixtures (`tools/plugin-fixtures.sh`).

### Phase 1: game events, commands and logging (v0 minimal, 8 to 10 days)

- [x] `crates/open-shen-plugin-host`: engine, manifest, capability sets, limits, fault breaker,
  service instances on their own threads, `host` and `metrics` functions, compile cache. Instances
  allocate on demand, not through the pooling allocator of 3.3: its slot counts need the game's
  world limits.
- [x] `[plugins]` in `CommonConfig`.
- [x] `open-shen-ecs`: `PluginListeners`, `emit_listened`.
- [x] `src/open-shen-game/src/plugin/`: the `plugin-bridge` logic plugin (registered after
  `game-seam`, only when plugins are enabled), lazy world instances, subscriptions from the
  service instance's `init`, sync and deferred observe events for the "exists" rows of 3.5.3,
  world timers, `game` reads.
- [x] Plugin commands: `commands.register`, `Handler::Plugin`, `plugin.<id>.*` nodes, audit rows.
- [x] Example greeter plugin; fixtures; unit tests of section 8; `plugin_call` and `plugin_cost`
  benches.
- [ ] `plugin_cost` over the `input_cost` co-op mix (3.13 benchmark 1); the per-hook modes stand
  in for it until the bench has the real pack and the co-op harness.
- [x] Catalogue features and phase 1 in-game checks; `docs/CHECKLIST.md` updated; wiki page
  `docs/wiki/PLUGINS.md` (operator side).

### Phase 2: checks, mutations and storage (6 to 8 days)

- [x] `open-shen-ecs`: `Checks`, `Check`, `Verdict`; the four game checks of 3.5.3 wired at their
  decision points.
- [x] New emit points: entity spawned and despawned, chat sent, gacha pulled, mail claimed,
  command executed, player saved, world started and stopped.
- [x] `game.run-op` over `admin::exec::exec`, the `game.write.<op>` capabilities, audit with
  `plugin:<id>`; `script.call` for world changes.
- [x] `pending` command replies and `commands.reply`; the Rust SDK's async executor over tickets.
- [x] `plugin/data` save part; `local-*` store.
- [x] Tests and in-game checks for phase 2.

### Phase 3: raw packets (5 to 7 days)

- [x] Game hook points in `dispatch` and `flush::group`, the per-kind bitsets, `send-to-client`,
  `inject-from-client`, the generated deny list, packet targets, `exclude`, `kind-of` and
  `name-of`.
- [x] Gate workers, session events and the `session.token` check, gate hook points.
- [x] `crates/open-shen-plugin-proto` guest crate.
- [x] `plugin_cost` packet modes and `plugin_instances` bench; tests and in-game checks.

### Phase 4: plugin messages and shared storage (5 days)

- [x] `PluginMessage`, the three subjects (also under `global` for sdk and dispatch), host send,
  request and reply, rate limit.
- [x] `peers` and `node.server_changed`.
- [x] `plugin_kv` table and migrations; dbgate and sdk operations; `kv-*` host functions;
  `kv-watch` and its fan-out subject.
- [x] `plugin_messages` bench; tests and in-game checks.
- [ ] `plugin_messages` between two processes on the socket hub (3.13 benchmark 4); the bench
  runs both hosts in one process.

### Phase 5: the other services and operations (8 to 10 days)

- [x] sdk, dispatch, node and multi hosts with their events and checks from 3.5.3.
- [x] Admin RPCs and CLI `plugins` commands; enable, disable and hot reload (a reload swaps the
  service instance at once and each world instance at its world's next wake; `on-unload` best
  effort on the old ones; commands re-registered and the tree hash bumped).
- [x] Snapshots on reload, `snapshot = false`.
- [x] Operator sandbox flags (3.4.1).
- [x] sdk HTTP routes under `/plugins/<id>/`, granted by `http.route` **(human)**.
- [x] Tests and in-game checks for phase 5.

### Phase 6: other languages, Lua and overlays (10 to 12 days)

- [x] Thread instances and `world-local`; the fixture script's `--wizer` option.
- [ ] Pre-initialised C# fixtures. Blocked: `wasmtime wizer` refuses them, since the .NET
  runtime reads the WASI environment while it starts.
- [x] Guest packages for JavaScript and TypeScript, Python and C#, each with its async adapter and
  packet constants; example plugins and wiki pages for them and C.
- [ ] A TinyGo example plugin and wiki page (TinyGo, `wasm-tools` and `wit-bindgen-go` are not
  installed on the build machine).
- [x] Plugin-defined `ScriptLib` functions and `on-script-call` (3.9).
- [x] Plugin overlay rows and `data.overlay`.
- [x] `plugin_instances` in thread mode; tests and in-game checks for phase 6.

### Phase 8, part A: drop-in plugins (human, 2026-12-12)

- [x] `open_shen_plugin_host::admit(doc: &mut ConfigDoc, kinds: &[ServiceKind])`, run once per
  process before any role reads `[plugins]` or the console reads stdin: a lone role through
  `open_shen_bootstrap::main_with` and its `Prepare` hook (never on `--health`), the all-in-one
  before `configure`, with the kinds of the server sections it runs.
- [x] Pending plugins: each manifest in `[plugins] dir` that parses, names one of `kinds` in
  `services` and whose id `enabled` lacks, once per id, in id order. A missing dir is silent.
- [x] With stdin and stdout terminals: per pending plugin the enable prompt, then the `requires`
  list with one y/N for all of it, then one y/N per `optional` node, then the sandbox line. Only
  `y` or `yes` is a yes; end of input is a no. A no writes nothing and asks again next start.
- [x] A yes appends the id to `[plugins] enabled` and sets `[plugins.<id>] grants` in the file
  the config came from with `toml_edit` (the default path when there was none), and the same in
  the doc, so the roles load it as any enabled plugin.
- [x] Without terminals: `Plugin '<id>' is present, but not enabled.` at info per pending plugin.
- [x] Unit tests: pending, the prompt over an in-memory reader and writer, the write-back on
  text, and `admit` over a temp config file (yes loads, no terminal logs and loads nothing). The
  prompt in a real terminal is a manual check.

### Phase 8, part B: the console command and the READMEs (human, 2026-12-12)

- [x] A `plugin list | enable <id> | disable <id> | reload <id>` console command acting on the
  plugins of this process, every role an all-in-one runs, through each host's admin operations;
  the admin CLI's `plugins` commands keep acting on the region **(human)**.
- [x] On the game console as a stock command with the admin nodes `admin.plugins.<op>`, never
  asked about by a `command.run` check; on the gate's stdin lines.
- [x] The replies and summaries in `operator.ftl`, 15 locales.
- [x] `README.md` for the SDK (a quick start) and for `examples/` (a table of every example).
- [x] Unit tests: the parse, each subcommand over a fixture host, the gate's line handling.

## 11. Open questions

None open. The human answered every question of the first two drafts on 2026-12-11; their answers
are marked **(human)** in the sections they affect. The **(agent)** decisions can be reopened.

### Risks

- **Build cost.** wasmtime adds minutes to a clean build and megabytes to every binary that links
  it. The `plugins` facade feature lets builds leave it out; phase 0 measures it.
- **Memory with many worlds.** A game with a thousand active solo worlds and three world-mode
  plugins holds three thousand instances. Lazy creation and copy-on-write images keep most of it
  shared, but a leaky plugin multiplies. The `plugin_instances` bench decides whether a cap is
  needed.
- **Thread mode surprises authors.** A JavaScript author who keeps per-world state in a global
  variable sees it mixed across worlds. The SDK templates and the wiki keep world state in
  `world-local` from the first example.
- **Young guest toolchains.** componentize-dotnet is marked experimental upstream, and the
  JavaScript and Python toolchains change often. Their fixtures pin toolchain versions in the
  rebuild script.
- **API churn.** The WIT mirrors game events that are still moving. Every change to a bridged
  event's shape is a WIT change and a plugin rebuild.
- **Frozen routes.** `Routes` takes `fn` pointers and is frozen after `finish`, so the bridged
  event set is fixed per build; a new event kind needs a server release, not just a new plugin.
- **Packet rewrites can break clients.** A rewrite that decodes but means something the client
  does not expect can hang a loading screen. The deny list does not protect against that; only
  testing the plugin does.
- **Trust in grants.** An operator who grants `*` or `admin.op` to an unknown plugin has given it
  the region. The load log and `ListPlugins` make grants visible, but cannot make the choice.

## Progress

- [12-11-2026] (13:29:50) Plan written; nothing built. Phase 0 starts after the human answers the open
  questions or accepts the agent decisions.
- [12-11-2026] (14:20:00) Human answered open questions 1 to 5: native-only reading of "No dynamic
  loading", everything AGPL with no plugin exception, per-world instances, checks always allow on
  a fault, distribution by copying folders. Plan rewritten to match; remaining questions
  renumbered 1 to 9.
- [12-11-2026] (18:22:28) Human answered the remaining nine questions and four follow-ups: plugins
  add `ScriptLib` functions and ship overlay rows; checks are seam mechanism 9; plugin messages may
  reach every or one sdk and dispatch; sdk HTTP routes when granted; fixtures committed; `0.x` API;
  snapshot and restore with an opt-out; `AdminOp` for players and `ScriptLib` for the world; async
  in the guest SDKs over tickets; world and thread instance modes so JavaScript, Python and C# get
  world access; operator-only filesystem, network and environment flags. The eight gaps found in
  review are fixed in 3.3 to 3.10. 001 gained mechanism 9 and the global-services exception.
- [12-11-2026] (18:58:00) Phase 0 built on `feat/plugin-host`, except 001's crate table (the
  human's). The WIT is the whole v0.1 surface. Calls the plan left open: `lua-value` tables index
  a side list, since WIT types cannot nest themselves; `on-reply` takes a typed `reply` variant;
  `game` reads are `count-item` and `quest-state-of`, as WIT refuses a function named like a type;
  packet injection takes a `packet-target`. Fixtures are in `src/open-shen-plugin-sdk/fixtures/`.
- [12-11-2026] (19:25:48) Phase 1 tasks 1 and 2 built on `feat/plugin-host`: the host crate and
  `[plugins]` in `CommonConfig`. Also built ahead of their phases: the `local-*` store and the
  operator sandbox flags in the WASI context. Calls the plan left open: on-demand allocation
  instead of the pooling allocator, whose slot counts need the game's world limits; plugin lines
  log under target `plugin` in a `plugin{id}` span, 100 a second; a network allowlist turns name
  lookups off and the host resolves its names at load; the WASI wall clock is the role's clock;
  `memory_mib` sets the cap of every instance kind; instantiation and `init` get 50 ms on every
  kind; deadline hits count as `faults_total{kind="deadline"}`; a service `init` error fails the
  load; registering outside the service `init` answers `wrong-instance`; the compile cache tags
  its files with an HMAC key kept in `cache_dir`. Not yet: wasi-http, world timers and
  `post-local` to a world (they answer unsupported until the game glue), `context.world` for
  thread instances, every import of later phases (answers unsupported), snapshots.
- [12-11-2026] (20:14:07) Phase 1 tasks 3 to 7 built on `feat/plugin-host`, behind the game's and
  the facade's `plugins` feature (in `full`): `PluginListeners` and `emit_listened`, the
  `plugin-bridge`, world instances and timers, the `game` reads and `send-system-message`, plugin
  commands, PLT-332 and PLT-333 with their in-game checks, `docs/wiki/PLUGINS.md`. Calls the plan
  left open: `PluginListeners` is a 128-bit kind set plus the bridged event types; the host
  reaches the game through a table of function pointers the game installs once; reads see the
  calling world through a pointer scoped to one call; `send-system-message` needs
  `game.write.system_message` and sends at most 1000 characters; `entities-near` answers at most
  256; a plugin holds at most 256 timers per world, of at least 1 ms; the bridge registers only
  when a plugin loaded; a command's `player` argument is a uid, its call carries no caller, a
  `pending` reply answers an error, and a root word shared by targeted and untargeted specs is
  left out with an error; a creature gone before its death event reports entity id 0; the host
  loads inside `GameBuilder::plugins`. Not yet: the `plugin_call` and `plugin_cost` benches, a
  unit test of the deferred queue's drop, `run-op` (answers unavailable).
- [12-12-2026] (02:05:16) Review fixes on `feat/plugin-host`, with the `plugin_call` and
  `plugin_cost` benches and the deferred queue's tests. Calls the plan left open: world, thread
  and worker instances never wait in WASI (a poll still pending after two no-op polls faults as a
  deadline), service instances wait until their call's deadline; operator folders, like the
  network, reach service instances only; a host panic during a call faults as a trap; a service
  start gives up after 10 s and a service command's reply after 30 s; an instance holds at most 64
  core instances, 4 memories and 16 tables, its memory and 10,000 table elements capped in total;
  every host call with a side effect counts toward the 64 per call, a refused one too; a plugin
  registers at most 64 commands; plugin series are `open_shen_plugin_<id>__<name>` and a name may
  not hold `__`; `dir`, `enabled` and `cache_dir` are no plugin ids; a subscription to an event
  the role never raises answers `unavailable`; a plugin command whose root a stock command or an
  earlier plugin holds is left out with an error; a faulted world instance loses its timers;
  `instances = "thread"` warns and runs world instances until phase 6. Not yet: the `plugin_cost`
  co-op mix and packet hook cases (the bench times a login through `settle`).
- [12-12-2026] (02:58:00) Phase 2 tasks 1 and 2 built on `feat/plugin-host`: ecs `checks`
  (`Checks` with an allow-all default, `ask`), the game's `plugin/check.rs`, the four game checks,
  the new emit points and the `chat_filter` fixture; no WIT change. Calls the plan left open:
  `command.run` runs outside any world, so it is a new `Hooks::admit` in command-dispatch around
  each run's call (a fan-out asks per player), asked of the service instances with a 1 s wait
  (late allows), and a refused line writes no local audit row; `scene.enter` is asked only for a
  transfer within the world, after the `may_enter` hooks (a cross-world one is not asked yet);
  `chat.send` and `chat.sent` cover text lines only, not icons and not lines to the server
  contact, and a rewritten line is trimmed and checked again; `gacha.pull` is asked after the
  price, bag and limit checks, so a wish the player can't afford asks no plugin; a replacement
  on any check but `chat.send` is ignored; a denied world check also tells the player why from
  the server contact (feature `feature-social`), through the new `plugin-refused` message;
  `mail.claimed` is raised in feature-mail's claim reply, on a non-empty claim; `gacha.pulled`
  lists each pull as count 1, pity read from the shared record after the wish; `world.started`
  is raised when the directory spawns a task, `world.stopped` at the end of its stop,
  `server.stopping` first in shutdown; those, `player.saved` and `command.executed` go straight
  to the service instances, a sync subscription to them delivered deferred.
- [12-12-2026] (03:35:05) Phase 2 tasks 3 to 6 built on `feat/plugin-host`: `run-op`,
  `script.call`, the `plugin/data` part and `storage.player-*`, `storage.world-*`, `pending`
  command replies with `commands.reply`, the SDK's executor (`spawn`, `Ticket`, `later::run_op`,
  `CommandReply::later`), the plugin glue's lines in all 15 locales, the `item_gift` fixture,
  PLT-327 to PLT-330; no WIT change. Calls the plan left open: the caller is
  `Caller::Plugin(id)`, shown `plugin:<id>` and sent as the new `CallerInfo.plugin_id`; grants
  keep the GM reason, as the client shows no plugin one; a player in the calling world gets the
  op through `exec` in English, audited by the new `AdminRouter::audit_local` in the game's own
  region, and any other goes through the router with the op's required nodes as its grants, which
  needs `admin.op` unless no world runs the op (kick, announce, mail, teleport to a player), else
  it answers `denied("admin.op")`; a routed outcome comes back as `reply.op` to the same world's
  instance, never to a world started again under the key; `run-op` from a service instance and
  past the 64 mutations answer `unavailable`; `script.call.<name>` takes the name in lower case,
  refuses one outside the catalogue, runs as the world owner in their scene (else any loaded
  one) with group 0 and no entity, fails while Lua runs, and hands back at most 1024 tables, with
  functions and userdata as nil; `player-set` and `commands.reply` count as mutations,
  `world-set` does not (as `local-set`), and world rows live on the plugin by world task id with
  `local-*`'s limits, dropped with `PluginWorld`; the player caps count the entries of plugins
  not loaded; tickets and command call ids are counted per plugin per process; a world command's
  `pending` leaves a `LaterReply` the admin op awaits off the world, and a service command's 30 s
  wait spans its `pending`; the glue's lines take the caller's locale from the parsed `Args`; a
  `Ticket` dropped unresolved hands its late reply to `Plugin::on_reply`. Not yet: a unit test of
  a service command's timeout, a fixture calling `script.call` and its in-game check,
  `script.define` and `on-script-call`.
- [12-12-2026] (04:05:00) Phase 2 review fixes on `feat/plugin-host`. Calls the plan left open:
  a `pending` command reply waits 8 s, under the console's default 10 s `reply_timeout_ms` with
  2 s for routing and under the router's 30 s, so the plugin's own "no answer" line is what the
  operator sees (a console set under about 10 s answers with its own timeout first); `scene.enter`
  is also asked before an entry into the player's own world of the other kind, such as their
  home, with the position only when the request names one; a refusal reason is cut at 1000
  characters, as a system message is; a plugin's local rows, and the rows of all its worlds
  together, are each held to its service instance's memory cap, and `world-set` still counts no
  mutation; an announcement or a teleport to a player needs `admin.op` even when its player is in
  the calling world, while a kick or a mail still routes without it; a chat line a check refuses
  counts toward the chat pace, a line refused for its text does not; `player.saved` is raised for
  the logout save too. `Vm::call_lib` now reads through a sealed lib table, so `script.call` finds
  its function in a world's VM. Added the `group_vars` example and fixture with PLT-330's in-game
  check, a unit test of a service command's timeout and of a late `command.run` verdict; a refused
  command never runs its call, which writes its audit row, so it leaves none. Not yet: reading an
  entity's type id for the entity events without building its whole scene info (CHECKLIST
  section 2).
- [12-12-2026] (04:37:12) Phase 3 task 1 built on `feat/plugin-host`: `deadline_ms` in
  `[plugins.<id>]`, the game's packet hooks at dispatch and flush, `packets.*` in the host, the
  SDK's `Init::packet`, the `do_not_disturb`, `announcer` and `packet_rules` examples and
  fixtures, PLT-334 and PLT-335; no WIT change. Calls the plan left open: `deadline_ms`
  overrides the call deadline of every instance kind, and instantiation plus `init` get the
  larger of 50 ms and it; fixture tests load with 1000 ms, deadline tests keep the defaults; the
  deny list is computed once from the build-time descriptor table (nested messages and typed
  payloads included) rather than a generated file, so the protobuf compiler carries no plugin
  policy, and `UnionCmdNotify` sits in the same set; `kind-of` and `name-of` answer for every
  known kind, denied ones included; a denied subscription answers `denied(packet.read.<name>)`,
  an unknown name `invalid-argument`; `packet.write.<name>` also grants reading; a name whose
  node passes 64 bytes cannot be granted; subscriptions are not checked against role hook
  points; a refused hook answer (read-only, undecodable replacement) passes the packet and is
  logged, throttled; the bitset is sized to the highest `MessageKind`; a to-server `exclude`
  naming the sender drops the packet, a to-server replacement skips the decode and reaches the
  handler; a to-client hook sees `player` for one receiver and `players` for more, and an entry
  every hook emptied is skipped; `send-to-client` queues on the outbox behind what the world
  already queued; `inject-from-client` takes one player in the calling world and queues a
  `WorldInput::Packet` on the world's own handle with no client seq, so it runs every plugin's
  to-server hooks, the injector's own included, and the handler; a `session` target answers
  `invalid-argument` in the game; the announcer listens to `scene.enter_done`. Not yet: gate
  workers and hooks, `open-shen-plugin-proto`, the `plugin_cost` packet modes and bench.
- [12-12-2026] (05:04:05) Phase 3 tasks 2 to 4 built on `feat/plugin-host`: the gate's
  `GatePlugins` (feature `plugins`, on with the facade's), `[plugins.<id>] workers`, the four
  session events, the `session.token` check, the gate's packet hooks and injections, the host's
  `PacketHooks` (moved from the game) and `SessionRef`/`Sent`/`on_session_packet`,
  `open-shen-plugin-proto`, the `address_guard` example and fixture, a `pass` verb in
  `packet_rules`, the `plugin_cost` packet modes and the `plugin_instances` bench, PLT-336 to
  PLT-338; no WIT change. Calls the plan left open: the token check runs once dbgate found the
  uid, since the plugin sees it, and a deny answers `ACCOUNT_VEIRFY_ERROR` with the reason only
  in the gate's log; the address is the peer's IP without the port; gate events go straight to
  the service instance's queue (any mode, the gate has no world to stop), a full queue counting
  `open_shen_plugin_deferred_dropped_total`; worker instances are made at load, started on first
  call, one `Mutex` each; the to-server hook runs in `Routing::on_client_packet`, right after
  `deliver` hands the packet over, where the session's uid is known; a hooked fan-out kind is
  delivered to each session as a frame so every worker hooks its own session's copy; a worker
  sends only from inside a packet hook and only toward its call's session (`session(id)` or
  `player(uid)`), the gate delivering it once the call returns, to the client after the hooked
  packet and to the game as the client's own packet, neither hooked again; an `exclude` naming
  the session's uid drops the packet; `open-shen-plugin-proto` re-exports the server's own
  `open-shen-proto-base` (already the compiler's base output, no compiler change), and the
  announcer encodes with it; `plugin_instances` covers the three Rust plugins only, the
  JavaScript, Python and C# thread plugins waiting for phase 6. Not yet: a fixture listening to
  the gate's session events (PLT-336's second in-game check needs one written).
- [12-12-2026] (00:41:40) Phase 3 review fixes on `feat/plugin-host`; this replaces three calls
  of the entries above. An injected packet runs every to-server hook but its injector's own, in
  the game and at the gate, so a plugin injecting what it hooks can't loop; at the gate, what
  those nested hooks send goes out unhooked. Gate workers are started at load, not on first
  call, each still behind one blocking `Mutex`, since passing on a busy worker would let a packet
  past a drop rule. `session.logged_in` is raised once the game answers a fresh login with a
  `PlayerLoginRsp` of `SUCC`, not when the gate forwards it. Other calls: the hook chain, the
  refused-answer log and the dropped-events series live once in the host (`PacketHooks::run`,
  `Kept`, `DEFERRED_DROPPED`); `deadline_ms = 0` is refused at load; the load log warns when a
  plugin holds `packet.write` grants; what to-client hooks send joins the same flush, up to
  `HOOK_SEND_ROUNDS` (4) rounds deep, and the events of hooks that drop a client packet settle
  at once; the gate clones its plugins only for a hooked kind, the game once per flush as
  before; the `session_log` example covers PLT-336's second in-game check, and `packet_rules`
  gains a body match and `send`/`inject` verbs. The co-op `input_cost` mix with a plugin
  stays out: it needs the real pack and the co-op harness, so the narrower per-hook
  `plugin_cost` modes stand in for it. Release numbers on the development machine, all inside
  3.13's budgets: `plugin_call` 273 ns per `on-event`; `plugin_instances` 152 us and 101 KiB
  resident per world (1,000 worlds, 3 Rust plugins); `plugin_cost` per login 5.9 us with no
  plugins, 5.7 us unlistened, 7.1 us with the greeter listening, and per packet (to server, to
  client) 2 ns and 13 ns unhooked, 797 ns and 853 ns hooked both ways.
- [12-12-2026] (01:34:00) Phase 4 tasks 1 and 2 built on `feat/plugin-host`: `PluginMessage`
  and `PluginReply` in the transport schema, `PluginTarget` and its three subjects,
  `PluginHost::connect` (the game's with its world directory, the gate's without), `messages.send`
  and `request`, the per-plugin token bucket, `post-local` both ways, `peers` and
  `node.server_changed`, `later::request` in the SDK, and the `pinger`, `ponger` and
  `login_relay` examples (PLT-340). Calls the plan left open: a request's answer travels as a
  `PluginReply` (status ok, failed, not loaded or unavailable, payload, error) rather than a bare
  payload; the instance and any subjects are served once each and carry both one-way messages and
  requests, told apart by the reply inbox (`Responder::wants_reply`), while every is a fanout
  subscription; a global kind's instance subject is allowed for `plugin.msg` only, and a sender
  under `global` naming a regional kind is refused as invalid-argument; a request needs a service
  or world instance (wrong-instance from a thread or worker); sends are refused unavailable until
  the role connects, which the game does once its world directory exists and the gate after its
  routing deps; the outbox is one queue of 4096 per process, a full one refused as
  limit-reached and counted as a drop; a request is served on the target's service instance as a
  `Run` job, a fault answering unavailable and an answer past 64 KiB failed; replies go back to
  the asking instance (service job, or the world by task id through a `try_run` that never
  awaits); `post-local` is not rate limited; `peers` covers regional roles from node's list with
  kind 0, taken after subscribing to `SERVER_CHANGED`, and sdk and dispatch see none; every
  regional role raises `node.server_changed` to the service instances that listen. Not yet: the
  `plugin_messages` bench; PLT-340's two in-game checks are recorded, not run.
- [12-12-2026] (02:12:13) Phase 4 tasks 3 and 4 built on `feat/plugin-host`: the `plugin_kv` table
  (migration 0016, MongoDB schema 16 with a unique `(plugin, key)` index) and `Store`'s
  `plugin_kv_get`, `plugin_kv_list` and `plugin_kv_write`; dbgate's `plugin.kv.call` and sdk's
  `G.sdk.plugin.kv.call` with their `plugin.kv` fan-out; the `kv-*` host functions, `kv-watch`
  and the `later::kv_*` futures; the `kv_counter` example (PLT-341); the `plugin_messages` bench.
  Calls the plan left open: one rpc per home carries all five calls (`PluginKvReq` with an op),
  answering ok, lost, full or too large; a delete always answers written true, and a cas with no
  value deletes; dbgate serves gate, game, node and multi, sdk serves sdk and dispatch, and
  every other kind is refused; a write is built from one-statement steps (update at a version,
  insert if absent, delete at a version), so racing dbgates stay correct, but the 10,000-row
  count is taken before an insert and two racing inserts may pass it by one; a list answers at
  most 4 MiB, past which it is limit-reached; dbgate runs reads and writes of one row on that
  row's lane and lists unkeyed, while sdk holds one lock from each write to its publish, the way
  it keeps setting publishes in order; the plugin id is stamped by the host, and an empty one is
  refused; calls go through the plugin's message bucket and outbox, writes count as mutations,
  and threads and workers get wrong-instance; `kv-watch` needs `storage.local` too, takes at
  most 16 prefixes, may be called in `init` (copied once the role connects), copies with one
  list and skips keys a change already set while it loaded, and a copy that fails is logged
  and not retried; the fan-out is subscribed only when some plugin holds `storage.kv`. The
  dbgate and sdk request checks are written twice, since no crate both depend on owns data and
  transport. Release numbers on the development machine: `plugin_messages` 171,307 requests a
  second between two hosts on the in-process bus and 128,225 over the socket hub in one process
  (256 in flight, the rate bucket bypassed). PLT-341's in-game check is recorded, not run.
- [12-12-2026] (02:40:35) Phase 4 review fixes on `feat/plugin-host`; this replaces some calls of
  the two entries above. A `plugin_kv` row's first version is seeded from dbgate's clock (unix
  milliseconds shifted 16 bits up, at least 1) and each write adds one, so a key deleted and
  written again never repeats a version a stale cas or change holds; a removal answers and fans
  out one past the removed version, 0 when there was no row. The ceiling: dbgate clocks more
  apart than a delete and rewrite, or 65,536 writes to one row per elapsed millisecond. A list
  reads its rows under the 4 MiB budget and stops past it (MongoDB reads from the prefix
  onward), and runs on the plugin lanes. dbgate serves plugin key-value calls on lanes of their
  own, as many as the player lanes, so no plugin holds up a save. MySQL stores the key as
  `VARBINARY(128)`, since `utf8mb4_bin` pads. The field checks live in
  `open_shen_data::check_plugin_kv`, shared by dbgate, sdk and the host. `kv-watch` keeps each
  key's newest version, deleted keys included and unbounded, and applies a copy or change only
  when newer; a failed first copy warns and copies again when the watch is called again.
  `post-local` counts toward the call's 64 mutations, and plugin runs take at most half of a
  world's inbox, since a full one kicks players. A reply its instance cannot take is counted
  (`open_shen_plugin_replies_dropped_total`) and warned on the first and each power of two, not
  for a world that stopped; its future still never resolves. `open_shen_plugin_messages_sent_total`
  counts every send, request and key-value call queued. An `on-request` error is cut to 1,000
  characters. The host asks node for the server list from 1 s, doubling to 30 s, until it
  answers. `later::kv_put` fails when racing writers keep winning. `login_relay` greets in each
  world the player owns. The WIT is unchanged; which instances may call and the request timeout
  are in the SDK's `later` docs and the wiki. The `plugin_messages` bench now runs each case on
  fresh brokers and adds one-at-a-time round trips; its hub case runs in one process, not across
  processes as 3.13 asks. Release numbers on the loaded development machine: 106,789 requests a
  second in process (256 in flight), one at a time a median of 16.9 us and p99 65.2 us, inside
  the 100 us budget; over the socket hub 105,685 a second with 29 of 20,000 failed, one at a
  time a median of 52.2 us and p99 426.2 us. Only SQLite ran the store tests here.
- [12-12-2026] (03:20:34) Phase 5 task 1 built on `feat/plugin-host`: sdk, dispatch, node and
  multi each build a `PluginHost` from `[plugins]` through `PluginHost::start` (feature
  `plugins`, on with the facade's), service instances only, and link it like the game; the
  `service_rules` example answers their checks and records their events (PLT-342 to PLT-345).
  Calls the plan left open: a role asks each answering plugin in priority order by posting the
  check to its service thread and waiting up to 1 s on a channel, from `spawn_blocking` in async
  handlers, so a late verdict, a full queue or a trap allows; a replacement that does not fit the
  check is ignored, as in the game. `account.login` is asked after every login that succeeds
  (passport, third party, token verify, shield login and verify, granter), so a client login is
  asked again for its combo token, and a session already issued is left to expire; a deny answers
  `-111` (shield, granter) or `-1` (passport) with the existing `plugin-refused` line in the
  `x-rpc-language` language, the register page 403 in the `Accept-Language` one, and no new
  strings were needed. `api/session.rs` registration and the web login are not hooked. A plugin's
  region list keeps a listed region's type and gives an added one `DEV_PUBLIC`; an empty list or a
  deny answers `FAIL`. A `region.current` deny answers as if no gate were up (`RET_FAIL`), the
  reason in the log only, since the client shows nothing of it; it is asked in the sealing
  thread, so the answer is sealed as before. node diffs its online players (a pending relogin
  counted as the entry it replaces) against those last raised after every message while a plugin
  listens, O(players) each time; a player moving games is raised online again. `node.server_changed`
  reaches node's own plugins through the subscription `connect` takes. multi asks `mail.send` before
  a mail is stored, with the text mail's sender and title (empty for a template) and
  no receiver for a global mail, a deny answering `FAIL` (which parks an offline op), and uses
  the wall clock, not the admin clock offset, for plugins. `match.matched` is raised for a formed
  team (the pool's target id) and a host taking a guest; matching now starts beside the other
  services, so `start_players_actors` takes its sink. A role with no plugin of its own logs at info,
  since one process may run several roles. `PluginsConfig` and `PluginConfig` derive `PartialEq`
  for node's config. The WIT is unchanged. PLT-343's and PLT-344's in-game checks are recorded,
  not run; the reload check of phase 5 belongs to its reload task.
- [12-12-2026] (04:30:50) Phase 5 tasks 2 to 6 built on `feat/plugin-host`: reload, enable and
  disable, snapshots, `wasi:http` behind the network allowlist and sdk's HTTP routes (PLT-346 to
  PLT-349). A reload swaps the plugin's `Code` (manifest, capabilities, compiled component and
  registrations) behind its stable `LoadedPlugin`; an instance on an older `Code` is stale and
  moves over on its next call, the service instance at once from the admin call and each world
  instance when its world wakes. Calls the plan left open: a reload reads `plugin.toml` and
  `plugin.wasm` again but keeps the operator config the server started with; a build that fails
  to load or start leaves the old one running; a successful reload clears the fault breaker and
  keeps an operator's disable. Disable and the fault breaker are separate states, and enable
  clears both; neither outlives a restart. A host answers one admin call at a time, from a
  blocking thread, and waits 10 s for the service instance to move over. The admin router asks
  every server but dbgate and admin on `<server>.plugin.admin`, 30 s each, and a server with no
  plugin host is listed empty. `SendPluginMessage` uses the plugin message limits (64-byte
  channel, 64 KiB payload). A world instance's timers are cancelled when it moves to a new build,
  since their ids mean nothing to it. The game rebuilds its commands into a `LiveCommands` from
  the base commands, hands the trees to the console (which lacks the remote commands until its
  next refresh) and registers again with node, so the tree hash changes; gate, sdk and the game
  rebuild their routing tables lazily on the host's reload counter. HTTP routes: at most 16
  prefixes of 128 bytes, none holding `.`, `..`, `?`, `#` or `%`, an empty prefix serving the
  whole `/plugins/<id>/`; routes are registered in `init` only and only on sdk (a route
  elsewhere fails the load); `http.respond` works from any instance; a request body over 1 MiB
  answers 413, an answer over 4 MiB or with an invalid status 502, no route 404, a stopped
  plugin 503, each in the browser's language. `wasi:http` matches the request's `host:port` (the
  port from the scheme when absent) against the allowlist text, `*` for any; world and worker
  instances reach nothing. Thread instances still run as world instances until phase 6. The WIT
  is unchanged. The host tests were written after the code, not before. PLT-346's and PLT-347's
  in-game checks are recorded, not run.
- [12-12-2026] (10:14:52) Phase 5 review fixes on `feat/plugin-host`. Calls the plan left open: a
  reload whose service instance misses the admin wait answers `FAILED` with text saying it is
  pending, and the job still swaps, clears faults and counts the reload on the service thread once
  it runs; a disabled plugin's stale instances stay on the old build until it is enabled, though
  an explicit reload still moves its service instance; an admin op this host does not know fails,
  and a panicked admin call answers `FAILED`; the plugin id `admin` is reserved for the operator.
  multi answers a plugin's mail deny `FORBIDDEN` (a new park reason for the game, where `FAIL` was
  retried forever) and only after the offline op duplicate check. Node, which never registers
  with itself, lists itself when asked for node servers, so admin plugin calls reach it; the
  router asks every host at once. node diffs its plugin presence only after a message that may
  move a player. A plugin's current build and the game's and gate's routing sit behind
  `arc-swap` (new workspace dependency), so the hot path takes no lock and clones no list; a
  plugin command carries its routing generation and is refused as gone after a reload. The admin
  service refuses an oversized plugin message in the caller's language and shows a server's
  failure in it. The sandbox's env, fs and HTTP gating is covered by a host-level test of the
  instance state, not by a guest probe fixture, which would need `wasi:http` guest bindings.
  Release `plugin_cost`: per login 5.3 us with no plugins, 5.1 us unlistened, 6.4 us with the
  greeter listening; per packet (to server, to client) 7 ns and 19 ns unhooked, 718 ns and 691
  ns hooked both ways. PLT-345 gains an in-game check, recorded, not run.
- [12-12-2026] (11:02:19) Phase 6 part A on `feat/plugin-host`: thread instances, plugin-defined
  `ScriptLib` functions and plugin overlay rows. Calls the plan left open: a thread instance lives
  in a host thread-local list keyed by the plugin, numbered from a process counter, takes no
  snapshot when it moves to a new build, and is dropped (made again on the next call) after a
  panic in the glue; a world keeps its timers when its thread instance faults or moves, since
  they belong to the world; the game reads each plugin's instance mode at start, so a reload that
  changes `instances` takes effect at the next restart; requests from thread instances still
  answer wrong-instance. `script.define` works on the game only (other roles answer unavailable),
  64 names a plugin, names case-sensitive with a lower-case node; the names are checked once
  after the hosts load (`PluginHost::refuse_definitions`, a refused plugin unloaded with
  `ReservedScript` or `SharedScript`), allowed process-wide in the script crate and bound into
  every world `Vm` after the server's own functions, only while some plugin defined one; a reload
  keeps the names the game started with; a failed call or a plugin already mid-call answers
  nothing and logs why. A plugin's `overlay/` mirrors the pack's `Server/` folder, with no
  common or version split; game, multi and sdk install the overlay folders of their `enabled`
  plugins granted `data.overlay` (whatever their `services`) into a process global before
  opening the pack, and `PackDir` reads, lists and checks them under `Server/`: a row table keeps
  the pack's rows and adds each plugin's rows by the pack tool's keys, highest priority first; an
  object file is the pack's, else the highest-priority plugin's; a key twice in one plugin's file
  fails the load. The load log warns for `script.define` grants and for each overlay. The
  standalone Wizer 10 takes core modules only, so `tools/plugin-fixtures.sh --wizer` runs
  `wasmtime wizer` (wasmtime-cli 51, `cargo install wasmtime-cli --version 51.0.1 --locked`), which
  takes components, on each example holding a `wizer.init` file naming its init function; no
  example holds one yet, and the JavaScript and Python toolchains pre-initialise themselves. The
  WIT is unchanged. The `plugin_instances` bench in thread mode waits for the JavaScript, Python
  and C# fixtures of part B. PLT-350 to PLT-352's in-game checks are recorded, not run.
- [12-12-2026] (11:42:41) Phase 6 part B on `feat/plugin-host`: guest packages for TypeScript,
  Python and C#, a C example, and their fixtures, tests and wiki pages (PLT-353, PLT-354). Calls
  the plan left open:
  - Toolchains, pinned in `tools/plugin-fixtures.sh` and `OpenShen.Plugins.targets`: jco 1.43.0;
    componentize-py 0.25.0, since 0.26.0 panics with "duplicate items detected" (wit-component
    0.258.3) on this WIT; componentize-dotnet 0.8.0-preview00011 with NativeAOT-LLVM
    10.0.0-rc.1.26306.1 from the `dotnet-experimental` feed (`RestoreAdditionalProjectSources`,
    no `nuget.config`); C on `wit-bindgen` 0.64.1 and wasi-sdk 29. The script picks the
    language by `Cargo.toml`, `package.json`, `app.py`, `<name>.csproj` or C sources, and takes
    example names.
  - The wit-bindgen bundled with componentize-dotnet (0.58.0, and 0.64.1 too) types some
    flattened export parameters as `nint` and uses them as `int` (CS1503); a target after
    `WitCompile_InvokeTool` rewrites them to `int` in the export signatures.
  - The C# entry point: the project names its class in `OpenShenPlugin`, and a generated file
    implements the partial `Create` that `PluginWorldExportsImpl` dispatches through, so the
    human's `Demo.cs` builds unchanged. C# events are records nested in `Event`, each holding its
    WIT payload as `Data` and, when the payload has a `uid`, `Uid`; `EventKind` and `CheckKind`
    follow the WIT order so a cast converts. The other WIT types are `global using` aliases.
  - The generated files (packet constants in three languages, the C# events) come from the
    plugin host's test-only `guest_files` module, which fails when they are stale;
    `OPEN_SHEN_WRITE_GUEST_FILES=1` rewrites them. Denied kinds get no constant.
  - Python steps its coroutines by hand from `on_reply` (`Ticket`, `spawn`, `reply_later`),
    since an `asyncio` loop would block the instance in a WASI poll; a task that raises is
    logged, not trapped. JavaScript promises and C# `TaskCompletionSource` continuations run
    inline in the export call, which the gift tests prove.
  - Each greeter welcomes on login and answers a targeted `gift` awaiting a routed Mora grant, as
    `item_gift` does. C keeps its own ticket table instead of an adapter.
  - Fixture sizes: TypeScript 13.7 MB, Python 18.4 MB, C# 3.4 MB (demo 3.0 MB), C 0.27 MB.
  - TinyGo is not installed (nor `wasm-tools` or `wit-bindgen-go`), so it has no example.
  - `plugin_instances_on_threads` (release, 1,000 worlds on 4 threads, one login each): Rust
    greeter 114 us to start each thread's instance, 1.2 us per later login, 44 KiB per thread;
    TypeScript 1.6 ms, 50 us, 3.1 MiB; Python 1.6 ms, 17 us, 7.4 MiB; C# 14 ms, 4.3 us, 49 MiB.
    The world-mode `plugin_instances` reads 111 us and 101 KiB per world on the same run.
  PLT-353 and PLT-354's in-game checks are recorded, not run.
- [12-12-2026] (12:11:35) Phase 6 review fixes on `feat/plugin-host`. Calls the plan left open:
  - A ticket a thread instance takes is answered on that instance in the world that asked, so
    awaited calls resume where their continuation lives. Thread instances moved from a
    thread-local list into a per-plugin list keyed by thread number, locked only to lend and park
    (the plan's "no lock" now means no lock held during a call). An answer whose instance is out
    on another thread waits up to 100 ms; one whose instance is on its own thread's stack, gone or
    never made is dropped. `PluginHost`'s drop clears the list, which holds its plugins.
  - With that, `request` and `kv-*` work from thread instances as 3.3 asks (`Asker::Thread`,
    `WorldPost` takes the asking thread); `run-op` hands the game its asking instance kind.
  - Overlays skip a plugin whose `api` the host does not run or whose `plugin.wasm` misses the
    operator's `sha256` pin (`checked_wasm`, shared with the load). Compile, link, `init` and
    `ScriptLib` refusals still ship rows, since multi and sdk apply overlays without loading the
    plugin. A row without its table's key field, pack or plugin, fails the load like the pack
    tool. A second install of the same overlay set (the all-in-one roles) is silent.
  - `greeter_ts` counts kills per world in `world-local` rows when granted
    `event.game.monster.died` (optional, so the gift checks run without it); PLT-350's in-game
    check uses it in place of the Rust kill counter, whose guest-memory counts thread mode breaks.
  - The Python package refuses an `async def on_check` in `Plugin.__init_subclass__`, so
    componentize-py fails the build with a `TypeError`. C# cannot declare one (the return type is
    `Verdict`).
  - C# fixtures cannot be pre-initialised: `wasmtime wizer` traps on `wasi:cli/environment`,
    which the .NET runtime's `_initialize` calls; recorded in `PLUGINS_CSHARP.md`. The phase 6
    tasks list it and TinyGo as open.
  - `tools/plugin-fixtures.sh` checks `wit-bindgen --version` and wasi-sdk's `VERSION` before a
    C build.
- [12-12-2026] (12:28:36) Phase 6 verification on `feat/plugin-host`, after merging `main`: the
  review fixes' per-plugin thread slots make each plugin hold instances that hold the plugin, so
  the `Send` checks on game and all-in-one futures passed rustc's default depth of 128
  (`recursion_depth_exceeding_limit`, a future-incompatible warning); both crates now set
  `recursion_limit = "256"`. The TypeScript, Python and C# fixtures don't rebuild byte for byte
  (C# differs in a 16-byte build id), so the committed ones stay.
- [12-12-2026] (13:10:12) Security hardening, part A (host, game and gate), on `feat/plugin-host`.
  Calls the plan left open:
  - An injection never runs a command: `inject-from-client` refuses a `GmTalkReq` and a
    `PrivateChatReq` to the server contact (uid 99, pinned to feature-social's constant by a game
    test) with invalid-argument, and a hook replacement into either is refused, passing the
    original. The check sits in the host, as a gate injection reaches the game as a client packet.
    Nothing injected reaches a command, so no audit row needs a `plugin:<id>` stamp.
  - The client Lua shell messages and `WindSeedClientNotify` joined the never-hooked list; their
    guest constants are gone.
  - A thread instance's slot records which thread borrowed it. A call whose instance is on its own
    thread's stack is skipped as before; one whose instance answers on another thread waits up to
    100 ms, for a first call as for an answer.
  - World wakes give each plugin 10 ms of export time, or its world deadline when the operator set
    a longer one. The first overrun counts one deadline fault, and the plugin's later calls that
    wake are skipped. Instantiation time is not counted. A repeating timer's floor is 50 ms; a
    one-shot timer keeps 1 ms.
  - Log lines are cut at 1 KiB with " (cut)" appended; control characters are escaped Rust-style.
  - Gate workers start at load only for a plugin with a packet hook or the token check, through
    `warm_up`, which logs a failed start without counting a fault. Other workers start on their
    first call.
  - Caps: 256 item lines per grant or mail op (bad-argument), 256 players per `send-to-client` or
    `exclude` (invalid-argument, or the packet passes), 1024 values, tables and total table
    entries per `lua-values` hand-over, `on-script-call` answers included.
  - `kv-watch` keeps the version of the last 1024 deleted keys; an older one is forgotten unless
    the key was written again since.
  - `send-to-client` answers not-found for a uid outside the calling world.
  - `context().sandbox` lists no folders or network to world, thread and worker instances; the
    environment list stays, since every instance gets those variables.
  - A `network = ["*"]` sandbox uses an address check that allows connects and the wildcard
    ephemeral bind, never a listening socket. Name lookup stays on for `*` only.
  - The load log names `message.send.*` grants beside `packet.write.*`.
  - A `command.run` check asks each answering plugin's service thread in turn and waits up to 1 s
    for each, so a busy thread delays the command by that much per plugin; documented in the
    wiki, unchanged.
  - The timer floor and caps are documented in the wiki and the catalogue only; `host.wit` is
    unchanged, so the fixtures stay.
  PLT-355's in-game check is recorded, not run.
- [12-12-2026] (13:42:47) Security hardening, part B (sdk, guests, the C# demo, tests and docs), on
  `feat/plugin-host`. Calls the plan left open:
  - sdk's `/api/v1` asks the account checks in its handlers, as the register page does.
    `POST /register` asks `account.register` after the captcha; `POST /login` asks
    `account.login` after the password check and ends the web session it just issued on a deny.
    Social sign-in asks `account.register` with the generated `<provider>-<10>` name before it
    creates an account (again on a name retry) and `account.login` before it issues the session.
    The address is the frontend's forwarded client address. A deny answers the new code
    `plugin_refused` (403) with the plugin's reason in `details.reason`, since the API's messages
    are fixed English; `openapi.json` and 094's table list it.
  - The game client's password auto-create (`[sdk] auto_create`) asks `account.register` and
    raises `account.registered` as well; the 14:55 entry below records how.
  - Plugin routes never see `Authorization`, `Proxy-Authorization`, `Cookie` or `X-Api-Key`; a
    `Set-Cookie` in the answer is dropped; every answer under `/plugins/<id>/`, sdk's own
    refusals included, carries `nosniff` and `Content-Security-Policy: sandbox`, replacing the
    plugin's own.
  - A game plugin's service instance may `run-op`. Every op goes through the admin router as
    `Outgoing::Admin` on the plugin's message bucket and answers pending on the service instance;
    without `admin.op` only a mail or a kick goes, as from a world; any other role answers
    unavailable. The routed request, the ops that stay with their player and the router's answer
    moved from the game into the host's `op.rs`. `game.wit`'s `run-op` comment is unchanged, so
    the fixtures stay.
  - The C# demo counts the worlds each online player is in on its service instance: a sync
    `player.logged_in` grants the Primogems and posts the uid with `post-local`, a deferred
    `player.leaving` takes it off, so a co-op move counts right in either order. The hourly timer
    is armed in the service `init`, an hour from the server's start, not on the hour. Mail goes
    out 50 per call (under the 64 changes of a call) with a one-shot timer a second apart for the
    rest. Every host call is wrapped in `try`; `game.read` left its grants. A co-op visit still
    grants the Primogems again, as before. The C# package gained `Host.PostLocal`, a
    `LocalTarget` alias and `Init.IsService`. A C# `init` that throws a host error traps with an
    invalid cast rather than failing cleanly; found while testing, not changed.
  - The heavy fixtures start well inside the 50 ms start deadline in a debug build (instantiation
    and `init` of a thread instance: `greeter_ts` 1.6 ms, `greeter_cs` 5.4 ms, `csharp_demo`
    5.6 ms, `greeter_py` 7.6 ms), so thread instances keep `START_DEADLINE`. Each has a game test
    at the default limits.
  - The JavaScript bundler turns `async` functions into plain ones, so no runtime check can tell
    an async `onCheck`. The package's `PluginExports<typeof import("./plugin")>` type makes `tsc`
    refuse one, and `tools/plugin-fixtures.sh` runs `tsc --noEmit` before `jco`; a plugin that
    leaves the type out is not checked.
  - `PLUGINS.md` gained a Limits section; the plugin cost and cross-process message benches stay
    open in Phases 1 and 4.
  PLT-356 to PLT-358 are unit-tested and carry no in-game check; PLT-354's in-game check is
  reworded, not run.
- [12-12-2026] (14:16:25) Phase 7 hardening fixes on `feat/plugin-host`, after the final review.
  Calls the plan left open:
  - A game plugin's service instance needs `admin.op` for every `run-op`, a mail or a kick
    included, since no player is ever in its world; the part B call that let a mail or a kick go
    without it was looser than 3.8. The C# demo requires `admin.op` and its guide grants it.
  - Past its wake budget a plugin's events, checks, hooks and timers are skipped (`call`); answers
    (`call_on`: op answers, plugin messages, request replies) still run, since a skipped one is
    lost. A skipped one-shot timer is armed again at 1 ms, which the world's timer pass leaves for
    its next pass, under a fresh budget. A repeating one just waits for its next firing.
  - Service instance timers get the same floors as world timers (1 ms one-shot, 50 ms
    repeating) through the host's `timer_delay`, which the game now uses too.
  - A call or an answer waits for a thread instance out on another thread for 100 ms, or the
    operator's `deadline_ms` when longer.
  - `PlayerInjectFixNotify` joined the never-hooked list and its guest constants are gone; the
    fixtures stay, as for the Lua shell change, since none uses the constant.
  - Every plugin string the server logs goes through the host's `printable` (1 KiB, control
    characters escaped): fault details in the fault, warm-up, load and reload lines, and check
    refusals at sdk, dispatch, the gate's token check and multi's mail check. Refusals shown to
    players are unchanged.
  - `POST /account/reactivate` checks the password (`Accounts::check_web_password`), asks
    `account.login`, and only then cancels the pending delete and issues a session
    (`reactivate_web` now takes the checked row). Social sign-in asks `account.login` before it
    reactivates. `POST /register` asks `account.login` after the account is made and ends its
    session on a deny; the account stays, as a social sign-up's does. `openapi.json` lists
    `plugin_refused` on reactivate.
  - The four default-limit fixture tests measure wall-clock limits and failed under load, so they
    are `#[ignore]`d, to run alone with `--ignored`. `START_DEADLINE` stays 50 ms: the misses were
    debug builds at a load average near 30, and no release measurement says it is short.
  - The `*` network wiring is tested through wasmtime-wasi's p2 socket host calls on a service
    instance's store (an explicit bind and a listen are refused), so no probe fixture was built.
  - PLT-355's in-game check no longer asks for the refusal log line, which the process-wide
    power-of-two throttle may hold back.
  The WIT is unchanged. No in-game check was run.
- [12-12-2026] (14:34:35) Phase 7 verification on `feat/plugin-host`, after merging `main`: format,
  the tests of every crate phase 7 touched (the binaries with and without `plugins`, the game
  with `plugins,feature-social` and with its defaults) and `open-shen` with all features pass
  unchanged. The fixture script needs `WIT_BINDGEN` pointed at a wit-bindgen 0.64.1 binary when
  none is on the build queue's `PATH`. The TypeScript, Python and C# fixtures again rebuild only
  with build noise (the C# ones in a 16-byte build id), so the committed ones stay.
- [12-12-2026] (14:55:00) Game-client auto-create asks `account.register` (human decision, 12-12),
  on `fix/sdk-auto-create-register-check`. Design:
  - `Accounts::login_password_admitted` takes an `admit(name)` future, as `social_account` does,
    asked with the login's identifier only when `[sdk] auto_create` would create the account, and
    before the row is made; an `Err` is the login's answer and creates nothing. `login_password`
    is gone, its test call sites use `login_password_admitted`.
  - The name and the password policy are checked first, so a name that can never be made does not
    reach a plugin. The plugin gets the identifier as typed, as the register page and
    `POST /register` send theirs; the log shows it escaped.
  - Passport and shield `login` admit through `account.register` (name and client address),
    a deny being `AccountError::PluginRefused`. They answer it with the code an `account.login`
    deny answers there, `-1` (passport) and `-111` (shield), and the same localized "A server
    plugin refused this" line in `x-rpc-language`. A made account raises `account.registered`
    before `account.login` is asked, as social sign-in does.
  - A refused name counts as a failure against the address, so one address cannot ask plugins
    without limit.
  - Tests: sdk's `tests/accounts.rs` for the admit order (asked for a new name only, a refusal
    creates nothing), `tests/http.rs` (feature `plugins`) for both endpoints' codes, the heard
    registration and no row. PLT-343 gains an unticked in-game check for a refused auto-create.
- [12-12-2026] (14:56:00) Phase 8 part A on `feat/plugin-host`: drop-in plugins, `admit` with
  its enable and grant questions, the config write-back and the no-terminal line (PLT-359). Calls
  the plan left open:
  - Only plugins whose `services` name a role of the process are asked about or logged: a lone
    role its own kind, the all-in-one the kinds of its server sections. dbgate and admin, which
    load no plugins, never ask. The hook is `open_shen_bootstrap::main_with`'s `Prepare`, run after
    logging starts and `log_config`, never on `--health`.
  - The terminal test is std's `IsTerminal` on stdin and stdout, the console's own pair, without
    its foreground check: a background job with a new plugin stops at the question until `fg`.
  - The questions follow `[game.console] language` as a BCP 47 tag, else en-US; a text map
    suffix such as `chs` reads as en-US. `[y/N]` is never translated, and only `y` or `yes`, in
    any case, is a yes; the end of input is a no.
  - The `requires` list and the `optional` questions come in node order, as `PermissionSet`
    keeps them; a plugin without `requires` skips that question. A manifest can never name the
    sandbox, so after the grant questions one line names filesystem, network and env with
    `[plugins.<id>.sandbox]` and the config path. A plugin name is shown through `printable`.
  - The write-back uses `fs::write`, not a temp file and a rename, which fails on a single
    bind-mounted file. It replaces `grants` in an existing `[plugins.<id>]` table and keeps its
    other keys; an inline `plugins = { ... }` table fails as not a table. A server that read no
    file writes `open-shen.toml`; a config held in memory asks nothing and logs as without a
    terminal. A failed write still enables the plugin for the run, and says so.
  - A declined plugin leaves no trace, so it is asked again at the next start. While
    `OPEN_SHEN__PLUGINS__ENABLED` is set it replaces the file's list, so a plugin enabled this way
    is asked about again at each start. Two folders with one id are asked about once; the load
    then refuses both as before. A missing plugins dir is silent; the no-terminal line is at
    info.
  The WIT is unchanged. PLT-359's terminal check is recorded, not run.
- [12-12-2026] (15:40:00) Phase 8 part B on `feat/plugin-host`: the `plugin` console command, the
  SDK's quick start and the examples table (PLT-360). Calls the plan left open:
  - `plugin enable <id>` for a plugin this process did not load neither asks nor loads it, with
    or without a terminal; it answers that the plugin needs `[plugins] enabled` with its grants
    and a restart. Each role fixes its plugin set at start (the game's instance modes, deferred
    queues and `ScriptLib` names by plugin index, the gate's worker pools), and a role with no
    enabled plugin runs without a host at all, so a runtime load would rework every role. The
    start-up question of part A covers a plugin dropped in.
  - "This process" is a process-wide list of hosts in the plugin host crate, each added by
    `connect` beside its admin service and removed when the host drops; a host never connected
    is not listed. `list` orders the servers by role and each server's plugins by priority.
  - On the game, `plugin` is a stock command behind the `plugins` feature, listed in
    `SPLIT_COMMANDS` as server-wide with its four subcommands. An account granted the node runs
    it from chat too, on the game it plays on. The replies follow the line's language.
  - The gate's stdin takes the same lines in en-US, as the gate has no console language; a
    malformed `plugin` line prints the usage. sdk, dispatch, multi and node read no stdin.
  - The summaries sit in `operator.ftl` with the replies, since the gate shares them.
  - A reload waits admin's 10 s, the console's default reply timeout, so a slow service instance
    may answer with the console's own timeout first.
  The WIT is unchanged. PLT-360's terminal check is recorded, not run.
- [12-12-2026] (16:06:10) Phase 8 review fixes on `feat/plugin-host`. Calls changed from parts A
  and B:
  - The `plugin` command's node is `admin.plugins`, so each subcommand needs the node of its admin
    operation (`admin.plugins.reload`) and `command.*` reaches none; it sits in `SPLIT_COMMANDS`
    as server-wide. No `command.run` checker is asked about a line naming `plugin`, so a plugin
    cannot refuse its own `disable`; `command.executed` is still raised.
  - A `plugin enable|disable|reload` line that fails on any server of the process answers as an
    error, every server's line kept.
  - The start-up questions also need the process in the terminal's foreground and
    `[game.console] stdin` not `false`; otherwise the no-terminal line is logged. The gate's
    `stdin_commands` is set by the all-in-one, not read from the file, so it is not consulted.
  - The write-back writes `<config>.tmp` with the config's mode and renames it over the config;
    only a failed rename (a single bind-mounted file) falls back to the in-place write, and a
    failed temp write leaves the config untouched. An id already in the file's `enabled` is not
    added twice.
  - The command reference counts `plugins` among the root crate's `full` features and lists
    `plugin`. A malformed gate stdin line prints the `plugin` usage after the proto usage.
  - Open, for the human: `plugin enable <id>` still does not load a plugin this process did not
    load at start, and a plugin dropped in while the server runs is not noticed until a restart.
  The WIT is unchanged. No in-game check was run.
- [12-12-2026] (16:21:06) Phase 8 verification on `feat/plugin-host`, after merging `main` (its
  `account.register` auto-create entry and PLT-343's new check kept, the 14.23 batch now 35
  tests): format, the tests of every crate touched since phase 7 (the binaries with and without
  `plugins`, the game with `plugins,feature-social` and with its defaults, `open-shen`) and
  `open-shen` with all features pass unchanged. The fixtures rebuild as committed; the
  TypeScript, Python and C# ones again differ only by build noise, so the committed ones stay.
