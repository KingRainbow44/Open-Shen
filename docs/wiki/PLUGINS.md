# Server plugins

A server plugin is a WebAssembly component that the server loads at startup and runs in a
sandbox. A plugin listens to game events, reads and changes the world it is called from, keeps data
per player, and registers its own GM commands. This page covers installing and configuring plugins as an operator.

> [!NOTE]
> The game, gate, sdk, dispatch, node and multi servers load plugins. dbgate and admin read the
> `[plugins]` section but ignore it.

## Requirements

- A build with the `plugins` Cargo feature of the `open-shen` crate, which `full` includes. A build
  without it compiles no WebAssembly runtime; it logs a
  warning when `[plugins] enabled` lists a plugin and starts without plugins.
- The plugin's component, `plugin.wasm`, built for the plugin API `0.1`.

## Folder layout

Each plugin has its own folder inside `[plugins] dir`:

```
plugins/
└── greeter/
    ├── plugin.toml
    └── plugin.wasm
```

The folder name is free; the server finds a plugin by the `id` in its `plugin.toml`. Two folders
with the same `id` refuse that plugin. A plugin may also ship an `overlay/` folder beside
`plugin.wasm` (see Resource overlays).

`plugin.toml` is the plugin's manifest:

```toml
id = "greeter"
name = "Greeter"
version = "1.0.0"
api = "0.1"
services = ["game"]
description = "Welcomes players and answers motd."
requires = ["event.game.player.logged_in", "command.register", "game.write.system_message"]
optional = []
```

| Key | Meaning |
|---|---|
| `id` | Lower case letters, digits and underscores, starting with a letter. The operator's table and the command nodes use it. |
| `version` | The plugin's own version, in semver. |
| `api` | The plugin API the component was built against, as `major.minor`. A plugin for an API this server does not run refuses to load. |
| `services` | The servers that load the plugin: `game`, `gate`, `sdk`, `dispatch`, `node` or `multi`. |
| `requires` | Capabilities the plugin cannot run without. A required capability the operator does not grant refuses the load. |
| `optional` | Capabilities the plugin uses when granted and skips otherwise. |
| `instances` | `world` (the default) gives each world its own instance of the plugin. `thread` gives each worker thread of the game one instance, shared by every world whose calls run on that thread; such a plugin keeps its per-world state in `world-local` rows, which stay apart per world and are dropped with it. A change takes effect at the next restart. |

A manifest may not open the sandbox itself: a `sandbox`, `filesystem`, `network` or `env` key in
`plugin.toml` refuses the load. Only the operator opens the sandbox.

## Configuration

```toml
[plugins]
dir = "plugins"
enabled = ["greeter"]
cache_dir = ".cache"

[plugins.greeter]
grants = "event.game.player.logged_in,command.register,game.write.system_message"
priority = 0
```

| Key | Default | Meaning |
|---|---|---|
| `dir` | `plugins` | The folder that holds one folder per plugin. |
| `enabled` | empty | The plugins to load, by id. Nothing loads unless it is listed here. |
| `cache_dir` | `.cache` | Where compiled components are cached between starts. Keep it outside `dir`, which may be mounted read-only. |

Each `[plugins.<id>]` table configures one plugin:

| Key | Default | Meaning |
|---|---|---|
| `grants` | none | The capabilities the operator grants, comma-separated. The plugin receives the intersection with its `requires` and `optional`. A trailing `*` grants a whole family, such as `event.game.player.*`. |
| `priority` | `0` | Listeners of higher priority run first. Plugins of equal priority run in id order. |
| `sha256` | none | The hex hash `plugin.wasm` must have. A file with another hash refuses to load. |
| `deadline_ms` | per instance kind | How long one call into the plugin may run before it is cut: 2 ms in a world, 1 ms on a gate worker, 50 ms on the service thread. Raise it only for a plugin that needs the time, since a world or a session waits for its plugins. In one run of a world, all calls into one plugin share 10 ms, or the world deadline if it is longer; a plugin past that counts a fault, and its events, checks, hooks and timers are skipped until the world runs again. |
| `memory_mib` | per instance kind | The linear memory cap of every instance of the plugin. The rows the plugin keeps in the server's memory are held to the service instance's cap, 64 MiB by default: once for its process-local rows, and once for the rows of all its worlds together. |
| `workers` | the number of CPU threads | The gate only: how many instances of the plugin serve the gate's sessions. A session is always served by the same one. |
| `snapshot` | `true` | Whether a reload carries the plugin's state over. |
| `config` | empty | Text handed to the plugin's `init`. Its format is the plugin's own. |

A plugin that refuses to load is logged with the reason, and the server starts without it.

## Installing a plugin

Copy the plugin's folder into `[plugins] dir` and start the server. At start, each server finds
the folders whose manifest parses, whose `services` name a server the process runs, and whose `id`
`[plugins] enabled` does not list. The all-in-one binary does this once for all its servers. A
folder whose manifest does not parse is logged at debug level and skipped, as before.

When the server's standard input and output are both a terminal, the server runs in the
terminal's foreground and `[game.console] stdin` is not `false`, it asks about each such plugin
before the console starts:

```
Enable plugin 'greeter' (Greeter 1.0.0)? [y/N] y
Plugin 'greeter' needs these capabilities to run:
  command.register
  event.game.player.logged_in
  game.write.system_message
Grant all of them? [y/N] y
Filesystem, network and env access are not offered here; edit [plugins.greeter.sandbox] in open-shen.toml to grant them.
Enabled plugin 'greeter' in open-shen.toml.
```

- Only `y` or `yes` answers yes. Any other answer, or the end of the input, answers no.
- One answer grants every capability in `requires`. A no leaves the plugin off.
- Each capability in `optional` gets its own question after that.
- The filesystem, network and environment of `[plugins.<id>.sandbox]` are never offered. Only an
  edit of the config file grants them.
- A yes adds the id to `[plugins] enabled` and sets `[plugins.<id>] grants` in the config file
  the server read, keeping its comments and other keys. The server writes a sibling file and
  renames it over the config, or writes the config in place where a rename fails, as on a single
  bind-mounted file. Without a config file, the server writes `open-shen.toml`. The plugin then
  loads in this run like any enabled plugin.
- A no writes nothing, and the server asks again at its next start.

Otherwise, as in a container or a shell's background job, the server asks nothing, loads none of
these plugins and logs one line for each:

```
Plugin 'greeter' is present, but not enabled.
```

Enable it by listing it in `[plugins] enabled` and granting its capabilities, as in the
configuration above.

The questions follow `[game.console] language` when the config sets it to a language tag such as
`ja-JP`, and are in English otherwise.

> [!NOTE]
> An `OPEN_SHEN__PLUGINS__ENABLED` variable replaces the file's `enabled` list. While it is set,
> the ids the server writes into the file have no effect, and the server asks about those plugins
> again at each start.

## Capabilities

| Capability | Allows |
|---|---|
| `event.game.<family>.<event>` | Listening to one game event, such as `event.game.player.logged_in` or `event.game.monster.died`. |
| `check.game.<domain>.<name>` | Answering one game check: `check.game.scene.enter`, `check.game.chat.send`, `check.game.gacha.pull` or `check.game.command.run`. |
| `event.gate.session.<event>` | Listening to one gate event: `opened`, `version_detected`, `logged_in` or `closed`. |
| `check.gate.session.token` | Answering the gate's token check. |
| `event.sdk.account.registered` | Hearing of each account sdk creates. |
| `check.sdk.account.<name>` | Answering one sdk check: `check.sdk.account.login` or `check.sdk.account.register`. |
| `check.dispatch.region.<name>` | Answering one dispatch check: `check.dispatch.region.list` or `check.dispatch.region.current`. |
| `event.node.node.<event>` | Listening to one node event: `player_online`, `player_offline` or `server_changed`. |
| `check.multi.mail.send` | Answering multi's mail check. |
| `event.multi.<family>.<event>` | Listening to one multi event: `event.multi.social.friend_requested` or `event.multi.match.matched`. |
| `http.route` | Serving web requests on sdk under `/plugins/<id>/` (see HTTP routes). |
| `command.register` | Registering GM commands. |
| `game.read` | Reading the calling world: players, entities, item counts, quest states. |
| `game.write.system_message` | Sending a chat line to a player from the server contact. |
| `packet.read.<message>` | Seeing one message on its way to or from a client, its name in snake case, such as `packet.read.private_chat_notify`. |
| `packet.write.<message>` | Seeing one message and also dropping it, keeping it from some of its receivers or replacing it, and sending it to a client or injecting it as if a client sent it. |
| `game.write.<op>` | Running one admin op on a player, such as `game.write.grant_items` or `game.write.teleport`. The op names are those of the admin audit log. |
| `admin.op` | Running an admin op on a player outside the calling world, and any announcement or teleport to another player, since both reach past that world. Without it, a plugin reaches only the players in the world it is called from; a kick or a mail to one of them still goes through the admin router. |
| `script.call.<name>` | Calling one existing `ScriptLib` function, its name in lower case, such as `script.call.killentitybyconfigid`. `script.call.*` allows all of them. |
| `script.define.<name>` | Adding one `ScriptLib` function that scene Lua may call, its name in lower case. The server logs a warning at load for each plugin granted one, since the function changes what scene scripts do for every player. |
| `data.overlay` | Adding resource rows from the plugin's `overlay/` folder (see Resource overlays). |
| `storage.player` | Keeping data on each player, saved with the player. |
| `storage.kv` | Keeping shared rows in the key-value table: the region's, or the global one on sdk and dispatch. |
| `storage.local` | Keeping rows in memory on one server, shared by the plugin's instances there and lost on restart. |
| `message.send.<plugin>` | Sending messages and requests to the plugin with that id, on any server of the region. |
| `message.receive` | Receiving other plugins' messages and requests. Without it, the plugin counts as not loaded to them. |

Every admin op a plugin runs is written to the admin audit log with the caller `plugin:<id>`.
A game plugin's service instance has no world of its own, so it needs `admin.op` for every op,
a mail or a kick included. Its ops always go through the admin router, and their answers arrive
later.

## Checks

A plugin that answers a check may allow an action, refuse it, or, for a chat line, rewrite it.
Plugins are asked in priority order, highest first. The first refusal stops the action, and the
player sees the plugin's reason from the server contact. A rewritten chat line is what the next
plugin is asked about. A plugin that fails or runs past its time limit counts as allowing.

| Check | Asked |
|---|---|
| `scene.enter` | Before a transfer within the player's world, or into the player's own world of the other kind, such as their home. |
| `chat.send` | Before a typed line goes to a friend or to the co-op world chat. |
| `gacha.pull` | Before a wish is paid, once the player can afford it. |
| `command.run` | Before a GM command runs, once it parsed and its permissions passed. It is asked on the plugin's service thread, so while that thread is busy each answering plugin may delay the command by up to one second. |

## Packets

A plugin with a `packet.read.<message>` or `packet.write.<message>` capability may hook that
message in the game: as a client sends it, before the server handles it, and as the server sends
it, once it is encoded. Plugins are asked in priority order, highest first. A plugin may let the
message pass, drop it, keep it from some of its receivers, or replace its bytes with another
encoding of the same message; a replacement reaches every receiver, and is what the next plugin
sees. A plugin that fails or runs past its time limit lets the message pass, as does a plugin with
only `packet.read` that answers anything else.

The messages that carry login tokens, keys or signatures, and the messages that carry code for
the client to run, can never be granted, not even by a `packet.read.*` grant, and a message the
server does not know is never offered.

A message a plugin sends or injects, or a replacement, never runs a server command: a line to the
server contact and a GM talk request are refused. A message sent to players reaches at most 256 of
them, and each must be in the world the plugin was called from; a hook keeps a message from at
most 256 receivers.

## The gate

A plugin whose `services` lists `gate` runs in the gate as well. Its events go to one instance
per gate, and its packet hooks and token check run on the gate worker that serves the session;
the plugin's `workers` sets how many there are.

- **Events.** `session.opened` (the client's IP), `session.version_detected`,
  `session.logged_in` (the uid, once the game accepts the login) and `session.closed` (the uid once known) reach the plugin after
  the fact.
- **The token check.** Once the account service has verified a client's token and the uid is
  found, `session.token` is asked with the session, the uid, the account id and the client's IP.
  The token itself is never shown. A refusal fails the login with the client's usual login error;
  the reason is written to the gate's log only.
- **Packets.** The gate hooks the same messages, with the same capabilities, as the game: a
  client's message before the gate routes it, and the server's message before it is encoded for
  the client's version. Before the token check finds the uid, a hook names the session instead of
  a player. A hook may send a message to its own session's client, or inject one as if that
  client sent it; the other plugins' hooks see an injected message, the injector's own never do.

Packet work belongs in the game unless it has to happen before login or concerns something the
game never sees, since each hooked client message at the gate costs an extra encoding.

## The other servers

A plugin whose `services` lists `sdk`, `dispatch`, `node` or `multi` runs there in one instance per
server. Checks are asked in priority order, as in the game, and a plugin that fails or does not
answer within one second counts as allowing.

| Server | Checks | Events |
|---|---|---|
| sdk | `account.login`, `account.register` | `account.registered` |
| dispatch | `region.list`, `region.current` | |
| node | | `node.player_online`, `node.player_offline`, `node.server_changed` |
| multi | `mail.send` | `social.friend_requested`, `match.matched` |

- **`account.login`** is asked once a login succeeds, before the client is answered, with the
  account id, the name and the client's IP; the password and the tokens are never shown. A
  refusal fails the login, and the client shows "A server plugin refused this" with the reason, in
  the client's language. The website's password login, reactivation, registration and social
  sign-in through `/api/v1` ask it as well; a refusal there answers the error code
  `plugin_refused` with the reason, and no session is kept. A refused reactivation or social
  sign-in leaves a pending deletion in place.
- **`account.register`** is asked on the register page once the passwords match. A refusal shows
  the same line in the browser's language, and no account is made. A registration through
  `/api/v1`, and a social sign-in that would create an account, ask it as well, with the name the
  account would get; a refusal answers `plugin_refused`. A game client login that
  `[sdk] auto_create` would turn into a new account asks it first, with the login name; a refusal
  fails the login as an `account.login` refusal does, and no account is made.
- **`account.registered`** comes after each of those creates an account.
- **`region.list`** is asked with the regions offered to the client's version. A plugin may remove,
  add or rename regions; a refusal or an empty list fails the server list.
- **`region.current`** is asked once a gate is chosen for the client. A plugin may send the client
  to another gate address; a refusal answers as if no gate were running, and the reason is written
  to dispatch's log only.
- **`mail.send`** is asked before a mail, or a mail to every player, is stored. A refusal fails the
  send, and the reason is written to multi's log.
- **`node.player_online`** comes when a player logs in or moves to another game server, and
  **`node.player_offline`** when the player leaves the region.

## Sandbox

A plugin has no file system, network or environment access unless its
`[plugins.<id>.sandbox]` table opens one. `grants = "*"` never opens the sandbox.

```toml
[plugins.login_guard.sandbox]
filesystem = [{ path = "data/login_guard", mount = "/data", write = true }]
network = ["api.example.com:443"]
env = ["LOGIN_GUARD_API_KEY"]
```

| Key | Meaning |
|---|---|
| `filesystem` | Folders the plugin sees: `path` relative to the server's working folder, `mount` where the plugin sees it, `write` to allow writes. As with the network, only the plugin's service instance sees them. |
| `network` | `host:port` addresses the plugin may connect to. A socket reaches only the addresses each entry resolved to at load. An outgoing HTTP request must name an entry in its URL as written (a URL without a port uses 80 or 443), and that name is resolved again when the request is sent. `*` allows connecting to any address, never listening on one. Only the plugin's service instance may connect; its world instances never may, as a slow connection would stall the world. |
| `env` | Environment variables passed through from the server's own environment. |

> [!WARNING]
> A sandbox entry gives the plugin real access to the host. Open only what the plugin's
> documentation asks for.

## Limits

Besides `deadline_ms` and `memory_mib`, every plugin is held to these limits:

| Limit | Value |
|---|---|
| Time in one run of a world | 10 ms over all calls into one plugin, or its world deadline if that is longer. A plugin past it counts a fault, and its events, checks, hooks and timers are skipped until the world runs again. Answers to what it asked earlier still reach it, and a skipped one-shot timer fires on the next run. |
| Repeating timer | Fires at most every 50 ms; a shorter interval is raised to 50 ms. A one-shot timer may fire after 1 ms. |
| Item lines | 256 in one grant or mail op. A longer op is refused. |
| Players per packet | 256 receivers of one sent message, and 256 receivers one hook keeps a message from. |
| `ScriptLib` values | 1024 values, 1024 tables and 1024 table entries in all, in one call or answer. |
| Log line | 1 KiB; a longer line is cut, and its control characters are escaped. |
| Changes in one call | 64 host calls that change something, such as an admin op, a chat line or a message. |

## Reloading and administration

The admin server answers for the plugins of every server in its region, node included, except
dbgate and the admin server itself. Each call needs its permission node on the token:

| Command | Node | Effect |
|---|---|---|
| `open-shen-cli plugins list` | `admin.plugins.list` | Each server's plugins with their version, sha256, grants, sandbox, state and fault count. |
| `open-shen-cli plugins disable <id>` | `admin.plugins.disable` | The plugin is not called until it is enabled again or its server restarts. |
| `open-shen-cli plugins enable <id>` | `admin.plugins.enable` | The plugin is called again, and its fault breaker is reset. The fault count that `list` shows keeps its total. |
| `open-shen-cli plugins reload <id>` | `admin.plugins.reload` | The plugin's `plugin.toml` and `plugin.wasm` are read again and the new build replaces the old one. The `[plugins.<id>]` table stays as the server read it at start. |
| `open-shen-cli plugins send <id> <channel> [payload]` | `admin.plugins.send` | A plugin message from `admin` to the plugin on every server, or only those of `--kind`. |

A reload replaces the service instance at once and each world instance the next time its world runs.
The old service instance saves its state through `on-snapshot`, the new one runs `init`, and only
then does the old one run `on-unload`. The new one reads the saved state through `on-restore`, so a
kill counter keeps its counts; with `snapshot = false`, the new build starts empty. A plugin whose
`on-snapshot` or `on-restore` fails starts empty, and the failure counts as a fault. The plugin's
commands are registered again, and timers its world instances set are cancelled. A disabled plugin's
world instances stay on the old build until it is enabled again.

The server console runs the same operations on the plugins of its own process. In the all-in-one
binary, that is every server it runs:

| Command | Effect |
|---|---|
| `plugin list` | Each plugin of this process, by server, with its version, state, fault count and grants. |
| `plugin disable <id>` | As `plugins disable`, on this process. |
| `plugin enable <id>` | As `plugins enable`, on this process. A plugin this process did not load stays unloaded; the reply says to list it in `[plugins] enabled` with its grants and restart. |
| `plugin reload <id>` | As `plugins reload`, on this process. |

The game console and the gate's standard input take these lines. On the game, `plugin` is a game
command with the nodes of the admin operations, such as `admin.plugins.reload`; the console holds
every node, and `command.*` grants none of them. An account granted a node may run that
subcommand from chat as well, on the game it plays on. No plugin's `command.run` check is asked
about a `plugin` line, so a plugin cannot refuse its own `disable`. A line that fails on one
server of the process answers as an error, with a line for each server. The game answers in `[game.console] language` and the
gate in English.

> [!NOTE]
> A reload that fails to compile or to start leaves the old build running on that server. The
> CLI prints the error for each server where this happened. A service instance that is still busy
> when the reload times out moves to the new build once it answers; the CLI reports that server as
> failed, with a message saying so.

## HTTP routes

On sdk, a plugin granted `http.route` may serve web requests under `/plugins/<id>/`. It names its
paths in `init`, at most 16, and sdk sends each request under them to the plugin's service
instance. The plugin answers at once or later; a request without an answer within 30 seconds is
answered 504. A request body above 1 MiB is refused with 413, and an answer above 4 MiB with 502.
A plugin that lists `http.route` and runs on any server but sdk does not load.

The plugin never sees the caller's `Authorization`, `Proxy-Authorization`, `Cookie` or `X-Api-Key`
headers, and a `Set-Cookie` header in its answer is dropped. Every answer under `/plugins/<id>/`
carries `X-Content-Type-Options: nosniff` and `Content-Security-Policy: sandbox`, so a plugin's
page runs in a sandbox apart from the website's origin.

## Commands

A plugin's command is checked against the permission node `plugin.<id>.<command>`, for example
`plugin.greeter.motd`. A hyphen in the command becomes an underscore in the node: players type
`hello-world`, and the node is `plugin.<id>.hello_world`. Grant the node to an account as for any
stock command; see [ADMINISTRATION.md](ADMINISTRATION.md). Plugin commands are audited like the
stock ones.

A command that takes a player target runs in the world of that player. A command without a target
runs on the plugin's own service thread.

A plugin may answer a command later, for example once an admin op on a player in another world
has finished. Without an answer within 8 seconds, the command fails. Keep `[game.console]
reply_timeout_ms` above 10000, or the console stops waiting first and answers with its own
timeout.

A plugin command whose first word is already taken, by a stock command or by a plugin of higher
priority, is left out and an error naming it is logged. The server starts without it.

## Messages

A plugin with `message.send.<plugin>` sends that plugin a message on one server, on any one
server of a kind, or on every server of a kind. A request goes to one server or to any one, and
its answer, or the reason there is none, arrives later. Only service, world and thread instances
send requests, and the answer reaches the instance that asked, in the world it asked from. A request waits 5 seconds unless the plugin asks for another time, and never more than
30 seconds; a wait of 0 asks for the 5 seconds. A request to a plugin that is not
loaded on the target server, or that lacks `message.receive`, is answered "not loaded"; a message
to it is dropped. The receiver learns the sending plugin and its server from the server, never
from the sender.

Each plugin sends at most 200 messages a second on each server, in bursts of up to 400. Sent
messages are counted in `open_shen_plugin_messages_sent_total`; a message past that rate is
refused and counted in `open_shen_plugin_messages_dropped_total`. A plugin's messages and answers
to a world use at most half of the world's queue, so they never crowd out its players' packets.
An answer that finds the queue full is dropped and counted in
`open_shen_plugin_replies_dropped_total`, and the plugin waits for it in vain.

## Player data

A plugin with `storage.player` keeps up to 64 KiB on each player, and all plugins together keep
up to 256 KiB. The data is saved with the player under the save part `plugin/data`. The data of a
plugin that is not loaded is kept as it is, so removing a plugin from `enabled` loses nothing.

## Shared rows

A plugin with `storage.kv` keeps rows in a key-value table: the region's table in dbgate's
database on the gate, game, node and multi, and a global table in sdk's database on sdk and
dispatch. Each row has a key of up to 128 bytes, a value of up to 64 KiB, and a version that
grows with every write and is never used again, even by a row deleted and written anew. A plugin
reads, writes, deletes and lists its rows by key prefix, and may write a row only while it is at
a given version, so two servers counting at once never lose a count. Each answer arrives later,
like a request's, and only service, world and thread instances use the table. A list answers at most
4 MiB of keys and values. The server names the plugin on
every row, so a plugin never sees another plugin's rows. A plugin keeps at most 10,000 rows in
each table.

Checks must answer at once, so they cannot wait for the table. A plugin that also holds
`storage.local` watches a key prefix from its service instance; the server copies the plugin's
rows under that prefix into its in-memory rows, keeps them current as any server writes them, and
the checks read them there. A plugin watches at most 16 prefixes. When the first copy fails, the
server logs a warning, and watching the prefix again copies it again.

## ScriptLib functions

A game plugin granted `script.define.<name>` may add `ScriptLib.<name>` from its `init`, up to 64
names. Scene scripts call it like any other `ScriptLib` function; the call runs the plugin at once,
on the world's own thread, with the scene, the calling group and entity, and the arguments, and
returns the plugin's answer to the script. A failed call returns nothing and is logged.

The names are fixed when the game starts. A name the server already binds refuses the plugin that
defines it, and a name two plugins define refuses both. A reload keeps the names the game started
with. The example `src/open-shen-plugin-sdk/examples/script_define/` defines each name listed in its
`config` and answers the sum of the integer arguments and the calling group's id.

## Resource overlays

A plugin granted `data.overlay` may add resource rows from an `overlay/` folder beside its
`plugin.wasm`, laid out like the `Server/` folder of the resource pack: `overlay/QuestAccept.json`
adds to `Server/QuestAccept.json`. The game, multi and sdk servers apply the overlays of the
plugins in their own `enabled` list when they open the pack, whatever the plugin's `services`.

- A table of rows keeps every row of the pack, then adds each plugin's rows whose key is not held
  yet, plugins of higher priority first. The keys are the ones the pack tool merges by: `id` for
  most tables.
- A file holding one object is the pack's when the pack has it, and otherwise the file of the
  plugin with the highest priority.
- A key listed twice in one plugin's file, or a row without its table's key field, stops the
  server from loading the pack.
- A plugin whose `api` the server does not run, or whose `plugin.wasm` does not match the
  operator's `sha256` pin, ships no rows. A plugin that fails later in its load, for example in
  `init` or over a refused `ScriptLib` name, still ships them, since multi and sdk apply overlays
  without loading the plugin.

The overlays are read once, so a change needs a restart.

## Other languages

The examples below are written in Rust with the SDK crate `src/open-shen-plugin-sdk`. Plugins may
also be written in other languages that build WebAssembly components:

- [TypeScript](PLUGINS_TYPESCRIPT.md)
- [Python](PLUGINS_PYTHON.md)
- [C#](PLUGINS_CSHARP.md), with a walkthrough of a complete demo plugin
- [C](PLUGINS_C.md)

## Example: the greeter

The greeter welcomes each player on login and answers `motd`. Its source is
`src/open-shen-plugin-sdk/examples/greeter/`, and a built copy is
`src/open-shen-plugin-sdk/fixtures/greeter.wasm`.

1. Create `plugins/greeter/`, copy `greeter.wasm` into it as `plugin.wasm`, and write the
   `plugin.toml` shown under [Folder layout](#folder-layout).
2. Add the `[plugins]` and `[plugins.greeter]` tables shown under
   [Configuration](#configuration) to the configuration file.
3. Grant `plugin.greeter.motd` to the accounts that may run the command.
4. Start the server. The log names each plugin it loaded.
5. Log in. "Welcome back." arrives in chat from the server contact. Send `motd` to the server
   contact; it answers "Today: double drops in every domain."

## Example: the item gift

The item gift grants 1000 Mora on every login, and its `gift` command sends the same gift to
another player, who may be in another world. Its source is
`src/open-shen-plugin-sdk/examples/item_gift/`, and a built copy is
`src/open-shen-plugin-sdk/fixtures/item_gift.wasm`.

```toml
[plugins.item_gift]
grants = "event.game.player.logged_in,command.register,game.write.grant_items,admin.op"
```

Its `plugin.toml` is written as for the greeter, with `id = "item_gift"`, the first three
capabilities in `requires` and `admin.op` in `optional`. Without `admin.op`, the gift still
arrives on login, and `gift` reaches only players in the sender's world. Log in to receive the
gift. Send `gift @s <uid>` to the server contact to send it to the player with that uid; the reply
arrives once the grant has finished.

## Example: do not disturb

Do not disturb keeps private chat lines from the players its configuration lists, one uid per
line. Its source is `src/open-shen-plugin-sdk/examples/do_not_disturb/`, and a built copy is
`src/open-shen-plugin-sdk/fixtures/do_not_disturb.wasm`.

```toml
[plugins.do_not_disturb]
grants = "packet.write.private_chat_notify"
config = "10002"
```

Its `plugin.toml` is written as for the greeter, with `id = "do_not_disturb"` and the capability
in `requires`. A line sent to player 10002 never arrives; a line sent to anyone else does.

## Example: the announcer

The announcer shows its configuration text as a server announcement to each player whose scene
has finished loading. Its source is `src/open-shen-plugin-sdk/examples/announcer/`, and a built
copy is `src/open-shen-plugin-sdk/fixtures/announcer.wasm`.

```toml
[plugins.announcer]
grants = "event.game.scene.enter_done,packet.write.server_announce_notify"
config = "Maintenance at 18:00 UTC."
```

Its `plugin.toml` is written as for the greeter, with `id = "announcer"` and both capabilities in
`requires`.

## Example: the address guard

The address guard refuses the gate's token check for each client IP its configuration lists, one
per line. Its source is `src/open-shen-plugin-sdk/examples/address_guard/`, and a built copy is
`src/open-shen-plugin-sdk/fixtures/address_guard.wasm`.

```toml
[plugins.address_guard]
grants = "check.gate.session.token"
config = "203.0.113.7"
```

Its `plugin.toml` is written as for the greeter, with `id = "address_guard"`,
`services = ["gate"]` and the capability in `requires`.

## Example: the service rules

The service rules plugin answers the checks of sdk, dispatch and multi from rules in its
configuration, one per line, and records the events of those servers and node. Its source is
`src/open-shen-plugin-sdk/examples/service_rules/`, and a built copy is
`src/open-shen-plugin-sdk/fixtures/service_rules.wasm`.

| Rule | Effect |
|---|---|
| `deny login <name or IP>` | Refuses `account.login` for that account name or client IP. |
| `deny register <name or IP>` | Refuses `account.register` for that name or client IP. |
| `hide region <name>` | Removes the region from `region.list`. |
| `deny region <name>` | Refuses `region.current` for the region. |
| `gate <host> <port>` | Sends every client to that gate address in `region.current`. |
| `deny mail <word>` | Refuses `mail.send` for a title containing the word, or a sender of that name. |

```toml
[plugins.service_rules]
grants = "check.dispatch.region.list,command.register"
config = "hide region eu"
```

Its `plugin.toml` is written as for the greeter, with `id = "service_rules"`, the servers it runs
on in `services` and the capabilities in `requires`. Its `heard` command lists the events it has
recorded.

## Example: the pinger and the ponger

The pinger asks the ponger on any game server for an answer, and the ponger answers each request
with "pong" and the request's bytes. Their sources are
`src/open-shen-plugin-sdk/examples/pinger/` and `src/open-shen-plugin-sdk/examples/ponger/`, and
built copies are in `src/open-shen-plugin-sdk/fixtures/`.

```toml
[plugins.pinger]
grants = "message.send.ponger,command.register,storage.local"

[plugins.ponger]
grants = "message.receive,storage.local"
```

Each `plugin.toml` is written as for the greeter, with the plugin's id and its capabilities in
`requires`. Grant `plugin.pinger.ping` to the accounts that may run the command, then send `ping`
to the server contact; the reply reads "pong". A `config` text on the pinger names another plugin
to ask in place of the ponger.

## Example: the login relay

The login relay runs on the gate and on the game. On each login, the gate's copy tells every game
server, and the game holding the player's world greets the player with the gate's server id. Its
source is `src/open-shen-plugin-sdk/examples/login_relay/`, and a built copy is
`src/open-shen-plugin-sdk/fixtures/login_relay.wasm`.

```toml
[plugins.login_relay]
grants = "event.gate.session.logged_in,event.game.world.started,event.game.world.stopped,message.send.login_relay,message.receive,game.write.system_message"
```

Its `plugin.toml` is written as for the greeter, with `id = "login_relay"`,
`services = ["gate", "game"]` and the six capabilities in `requires`. Log in; "Logged in through
gate 1." arrives in chat from the server contact, naming the gate the client connected through.

## Example: the login counter

The login counter counts each player's logins in the region's key-value table and tells the
player the count on each login. Its source is `src/open-shen-plugin-sdk/examples/kv_counter/`, and
a built copy is `src/open-shen-plugin-sdk/fixtures/kv_counter.wasm`.

```toml
[plugins.kv_counter]
grants = "event.game.player.logged_in,storage.kv,storage.local,game.write.system_message"
```

Its `plugin.toml` is written as for the greeter, with `id = "kv_counter"` and the four
capabilities in `requires`. Log in; "Login number 1." arrives in chat from the server contact, and
each later login counts on, across server restarts.

## Example: the HTTP routes

The HTTP routes example serves three paths on sdk. Its source is
`src/open-shen-plugin-sdk/examples/http_routes/`, and a built copy is
`src/open-shen-plugin-sdk/fixtures/http_routes.wasm`.

```toml
[plugins.http_routes]
grants = "http.route"
```

Its `plugin.toml` is written as for the greeter, with `id = "http_routes"`,
`services = ["sdk"]` and `http.route` in `requires`. `/plugins/http_routes/hooks/now` answers
"GET /hooks/now" at once, `/plugins/http_routes/hooks/later` answers "later" from a timer, and
`/plugins/http_routes/hooks/never` is answered 504 after 30 seconds.

## Example: the group variable reader

The group variable reader answers `groupvar @s <group> <name>` with the value of a variable of a
scene group, read through the `ScriptLib` function `GetGroupVariableValueByGroup`. Its source is
`src/open-shen-plugin-sdk/examples/group_vars/`, and a built copy is
`src/open-shen-plugin-sdk/fixtures/group_vars.wasm`.

```toml
[plugins.group_vars]
grants = "command.register,script.call.getgroupvariablevaluebygroup"
```

Its `plugin.toml` is written as for the greeter, with `id = "group_vars"` and both capabilities
in `requires`. The group must be loaded in the scene of the world's owner.
