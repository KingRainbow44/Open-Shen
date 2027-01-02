# Plugin examples

Each folder is one plugin, built on its own. `tools/plugin-fixtures.sh` builds them all into
`../fixtures/`, where the server's tests load them. A test-only fixture exists to test the host,
not to show a feature.

| Example | Language | Shows | Test-only |
|---|---|---|---|
| `address_guard` | Rust | The gate's `session.token` check, refused for the client addresses in its config. | No |
| `announcer` | Rust | Its config text as a server announcement, built with `open-shen-plugin-proto`, once a player's scene loads. | No |
| `chat_filter` | Rust | The game checks, answered by the rules in its config. | No |
| `csharp_demo` | C# | Primogems on login, the `hello-world` command, and an hourly mail to every online player in batches. | No |
| `do_not_disturb` | Rust | Private chat kept from the uids in its config, through a packet hook. | No |
| `greeter` | Rust | A welcome line on login and the `motd` command. | No |
| `greeter_c` | C | A welcome line on login and the `gift` command, answered from `on-reply`. | No |
| `greeter_cs` | C# | A welcome line on login and the async `gift` command. | No |
| `greeter_py` | Python | A welcome line on login and the async `gift` command. | No |
| `greeter_ts` | TypeScript | A welcome line on login, the async `gift` command and kills counted per world. | No |
| `group_vars` | Rust | A scene group variable read through `script.call`, with the `groupvar` command. | No |
| `http_routes` | Rust | sdk HTTP routes under `/plugins/<id>/hooks`, answered at once, later or never. | No |
| `item_gift` | Rust | Mora on login through `run-op`, and the async `gift` command. | No |
| `kill_counter` | Rust | Monster kills per player, the `kills` command, and its state kept across a reload. | No |
| `kv_counter` | Rust | Logins counted in the key-value table with `kv-cas` and watched from `init`. | No |
| `login_relay` | Rust | A plugin message from the gate to every game, and a greeting from the world instance. | No |
| `memory_hog` | Rust | Allocates until the host's memory cap stops it. | Yes |
| `noop` | Rust | Does nothing: every export keeps the SDK's default. | Yes |
| `packet_rules` | Rust | Packets passed, dropped, replaced, sent or injected both ways by its config's rules. | No |
| `panicker` | Rust | Panics in every event, packet hook, check and restore, which traps the instance. | Yes |
| `pinger` | Rust | A request to a ponger on any game, on `ping` or a posted message. | No |
| `ponger` | Rust | Answers each request with `pong` and its payload. | No |
| `printer` | Rust | Prints to stdout and stderr on login, then sends its own chat line. | Yes |
| `rock_seed_fix` | Rust | Starts rock-seed launchers when their absorb bullet spawns and rearms them when their group reloads, rides the Chasm mine-entrance lift, steps the dream-tree amber door along its client ability states, and re-enters the dream tree after a quest step swaps its layer tags, covering a server build that misses `ExecuteGadgetLua`'s target, refuses the lift's cross-scene `TransPlayerToPos`, never runs the door ability, and has a client that loads layer tags only on scene entry. | No |
| `script_define` | Rust | `ScriptLib` functions of its own, named in its config. | No |
| `service_rules` | Rust | The sdk, dispatch and multi checks by its rules, their events and node's, and the `heard` command. | No |
| `session_log` | Rust | The gate's session events, listed with the `sessions` command. | No |
| `sleeper` | Rust | Sleeps in `on-event` far past any call deadline. | Yes |
| `spin` | Rust | Never returns from an event, a packet hook or a check. | Yes |

The walkthroughs are in [PLUGINS.md](../../../docs/wiki/PLUGINS.md) and the guides of the other
languages it links.
