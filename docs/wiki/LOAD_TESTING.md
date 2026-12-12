# Load testing

This page describes `open-shen-robot swarm`, which logs many simulated 7.2 clients into a region
at once and reports how the region held up. Use it on a test region to find how many players a
game server and a gate can carry, and to set their limits from measured numbers.

The robots speak the real protocol: the sdk password and combo logins, the dispatch region query,
the KCP handshake with the gate, the token and login exchange, and the scene entry. They are not a
game client. They send no ability data and keep no world state beyond what their scenario needs.

> [!WARNING]
> Never point a swarm at a production region. Every robot creates an account through sdk
> `auto_create`, and a large swarm takes as much CPU as the players it simulates.

## Preparing the region

The region under test needs these settings:

```toml
[sdk]
auto_create = true
# The robots send their password without RSA.
password_transport = "rsa_or_plain"
# Only for the coop4 scenario: robots open co-op on themselves through the console.
default_permissions = ["command.openstate"]

[game.console]
# Only for the coop4 scenario.
chat = true

[gate.kcp]
# The default, 50, refuses a faster ramp from one swarm host.
connects_per_second_per_ip = 1000
```

Accounts are named `<prefix>-<n>`, where `n` is the robot's number across the whole swarm, from
`000000`. All of them share one password, read from the `SWARM_PASSWORD` environment variable,
which must meet the sdk password policy (8 characters by default). A robot whose account already
exists logs in with it, so a second run reuses the accounts of the first. A new account is born
as the default avatar the first time it logs in.

The swarm reads each server's Prometheus page (`[metrics] listen`, port 9464 by default). Make
those pages reachable from the swarm host.

## Running a swarm

```sh
export SWARM_PASSWORD='a long test password'
open-shen-robot swarm \
    --sdk http://sdk.test.example:8080 --region dev \
    --clients 1000 --ramp 20/s --duration 15m \
    --mix idle=40,walk=40,fight=10,coop4=10 \
    --metrics http://game-1.test.example:9464/metrics \
    --metrics http://gate-1.test.example:9464/metrics \
    --out runs/1000
```

| Option | Default | Meaning |
|---|---|---|
| `--sdk` | | Base URL of sdk and dispatch. |
| `--region` | `dev` | Region name passed to `query_cur_region`. |
| `--clients` | | Robots across every shard. |
| `--ramp` | `10/s` | Logins started per second across every shard, as `20/s` or `600/m`. |
| `--duration` | `5m` | From the first login to the end of the run, ramp included, as `90s`, `15m` or `1h`. |
| `--mix` | `idle=40,walk=40,fight=10,coop4=10` | Relative weights of the scenarios. |
| `--prefix` | `swarm` | Account name prefix. |
| `--shard` | `1/1` | This process's part of the swarm, `i/n` counted from 1. |
| `--metrics` | none | A server's Prometheus page. Repeat it once per server. |
| `--out` | | Folder for the report files. |
| `--sample-every` | `10s` | Interval of the timeline and of the metrics scrapes. |
| `--kcp-tick-ms` | `50` | How often an idle robot runs its KCP update. |
| `--threads` | the host's cores | Worker threads of the swarm's runtime. |

Ctrl-C stops a run early: every robot logs out at its next check, and the report is still written.
The run also ends when the duration is over, or 30 seconds later for robots that are slow to leave.

### Scenarios

| Scenario | What a robot does in the world |
|---|---|
| `idle` | Stays logged in and sends `PingReq` every 5 seconds, as the client does. |
| `walk` | Pings, and walks a circle of 4 m around its spawn point at 2 m/s, one `EntityMoveInfo` in a `UnionCmdNotify` every 100 ms. |
| `fight` | Walks, and once a second sends a hit on the first monster it has seen appear. With no monster in sight, it only walks. |
| `coop4` | Groups of four: the first robot hosts, and the other three apply to its world. The host agrees, and each guest joins and enters the host's scene. |

The scenarios are interleaved by weight, so every stage of the ramp carries the whole mix. Robots
too few to fill a co-op group of four run `idle` instead.

### Several swarm hosts

One swarm process runs every robot as a task on one runtime, with one UDP socket per robot. A
process with a few cores drives several thousand robots. Raise the open file limit
(`ulimit -n`) above the robot count first.

To split a larger swarm, run one process per host with the same options and a different
`--shard`:

```sh
open-shen-robot swarm ... --clients 10000 --ramp 50/s --shard 1/4 --out runs/10000
open-shen-robot swarm ... --clients 10000 --ramp 50/s --shard 2/4 --out runs/10000
```

`--clients` and `--ramp` are totals: each shard drives about a quarter of the robots at a quarter
of the rate. A co-op group always stays within one shard. Each shard writes its own files, with
`-2of4` before the extension.

### Gate-only runs

A game server in echo mode isolates the cost of the gate. It registers with node and accepts the
gates' tunnels as any game server does, but it loads no resource pack, runs no world, never calls
dbgate and saves nothing. A swarm against it measures the gate, sdk, dispatch and node alone. Turn
it on in the game server's configuration, or in the all-in-one's:

```toml
[game]
echo = true
```

`[resources] path` must still be set, but it is not read. Echo mode answers these client packets:

| Client packet | Answer |
|---|---|
| `PlayerLoginReq` | The login commit at node, then `PlayerEnterSceneNotify` in scene 3 at a fixed position, then `PlayerLoginRsp`. |
| `EnterSceneReadyReq`, `EnterSceneDoneReq`, `PostEnterSceneReq` | The matching response. |
| `SceneInitFinishReq` | `SceneTeamUpdateNotify` with one avatar, the player's current one, then `SceneInitFinishRsp`. |
| `PingReq` | `PingRsp` with the request's `seq` and `client_time`. |
| Any other packet | The same packet, sent back to the same session. |

A closed session is reported offline to node. Nothing else is answered: there is no born screen,
no player data and no entity, so `fight` robots only walk, and the co-op requests and console
lines come back as echoes, so `coop4` robots never join. Use `idle` and `walk` only. The game
exports no tick metrics in echo mode.

## Reading the report

The `--out` folder receives four files:

- `summary.txt`: the short table below, also printed at the end of the run.
- `summary.json`: the same numbers in full, with every server's metrics and the timeline.
- `timeline.csv`: robots online, failed robots, packets sent and received, and the game tick
  numbers, once per sample interval.
- `clients.csv`: one row per robot: scenario, outcome, login time, median round trip and packets.

```text
robots      1000 planned, 998 logged in, 997 finished, 2 failed, 1 kicked
login ms    p50 412.0  p90 820.5  p99 1530.2  max 2210.0  (n 998)
rtt ms      p50 3.1  p90 6.4  p99 18.0  max 41.2  (n 178000)
server      http://game-1.test.example:9464/metrics (game), cpu 2.10 cores, rss max 2310 MiB, ...
Load.max    game 640, gate 640 (Measured, 800 online while healthy)
```

- **login ms** is the time from the sdk login to the end of scene entry. The `sdk`, `dispatch` and
  `enter` rows below it split it into the sdk logins, the region query, and the gate handshake
  through `EnterSceneDoneRsp`.
- **rtt ms** is the time from a `PingReq` to its `PingRsp`.
- **failed** robots could not log in or play. **kicked** robots were closed by the gate, or heard
  nothing for 30 seconds. The `error` rows name the stage and the reason.
- **server** rows come from the scraped metrics. The CPU and resident memory come from
  `open_shen_process_cpu_seconds` and `open_shen_process_resident_bytes`, which every server
  exports. The tick numbers come from `open_shen_game_tick_seconds` and
  `open_shen_game_tick_overruns_total`.

### The `Load.max` suggestion

A sample in the timeline is healthy while no robot has failed, the 99th percentile game tick
stays under its 100 ms budget, and no game tick has overrun since the first sample. The
suggestion takes the most robots online at a healthy sample, keeps 20 percent of headroom, and
divides it by the number of game servers and of gates among the scraped pages. An all-in-one
counts as both.

- **Measured**: the region became unhealthy during the run, so the number is a ceiling.
- **LowerBound**: the region stayed healthy to the end. Run again with more robots to find the
  ceiling.

The gate's value is its `[gate] max_sessions`. The game server does not read a limit from its
configuration yet; it reports a `Load.max` of 0, which means unlimited.

> [!NOTE]
> The swarm host's own CPU limits what it can measure. If the swarm host is busy, round trips and
> login times grow without the servers being at fault. Run the swarm on a host of its own.
