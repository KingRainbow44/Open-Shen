# Load testing

This page describes `open-shen-robot swarm`, which logs many simulated clients into a region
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

[dispatch]
# 0 is no limit. The default answers 120 region queries a minute per address.
cur_region_limit_per_minute = 0
```

Dispatch counts the region queries per client address (an IPv6 address by its /64), and a swarm
host is one address, so all of its robots share one budget. A ramp past the limit gets HTTP 429,
and the robots report `HTTP 429` at the dispatch stage. With the old default of 30 a minute, a
50-player run lost 20 robots this way. Several swarm hosts have a budget each. Behind a proxy
that dispatch does not trust (`[dispatch.http] trusted_proxies`), every robot counts as the
proxy's address.

Accounts are named `<prefix>-<n>`, where `n` is the robot's number across the whole swarm, from
`000000`. The prefix must start with `swarm` and hold only lowercase letters, digits, `-` and `_`,
so that a swarm can never log into the account of a real player. All of them share one password, read from the `SWARM_PASSWORD` environment variable,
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
| `--version` | `7.3` | Client version the robots log in as, `7.2` or `7.3`. The region's `accept_versions` must list it. |
| `--prefix` | `swarm` | Account name prefix, starting with `swarm`. |
| `--shard` | `1/1` | This process's part of the swarm, `i/n` counted from 1. |
| `--metrics` | none | A server's Prometheus page. Repeat it once per server. |
| `--out` | | Folder for the report files. |
| `--sample-every` | `10s` | Interval of the timeline and of the metrics scrapes. |
| `--kcp-tick-ms` | `50` | How often an idle robot runs its KCP update. |
| `--threads` | the host's cores | Worker threads of the swarm's runtime, at least 1. |

Ctrl-C stops a run early: every robot logs out at its next check, and the report is still written.
The run also ends when the duration is over, or 30 seconds later for robots that are slow to leave.
A robot that leaves sends `PlayerLogoutReq` before it disconnects, so the game server releases the
player at once instead of holding it for `[game.login_save] reconnect_grace_ms`.

### Scenarios

| Scenario | What a robot does in the world |
|---|---|
| `idle` | Stays logged in and sends `PingReq` every 5 seconds, as the client does. |
| `walk` | Pings, and walks a circle of 4 m around its spawn point at 2 m/s, one `EntityMoveInfo` in a `UnionCmdNotify` every 100 ms. |
| `fight` | Walks, and once a second sends a hit on the first monster it has seen appear. With no monster in sight, it only walks. |
| `coop4` | Groups of four: the first robot hosts, and the other three apply to its world. The host agrees, and each guest joins and enters the host's scene. |

The scenarios are interleaved by weight, so every stage of the ramp carries the whole mix. Robots
too few to fill a co-op group of four run `idle` instead.

Every robot sends the requests a recorded 7.2 login sends around its first scene entry: the shop,
activity, friend, chat, scene point, map and home queries, about 33 requests in four bursts. A
login therefore costs the region what a real login costs. Requests that depend on where the player
stands, such as `EnterWorldAreaReq` and `QueryPathReq`, are left out.

Pings, steps and hits follow a fixed schedule from the moment the robot enters the world. A robot
that falls behind skips the slots it missed instead of sending them in a burst, and a ping is timed
from the moment it was due, not from the moment it was sent. A late swarm therefore shows in the
round trips instead of hiding from them.

Each robot reads its datagrams as they arrive and acknowledges them at once, so the gate does not
resend segments the robot already holds. A gate connect that gets no answer is sent again, up to
three times, two seconds apart.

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

Once every shard has finished, copy their output folders to one host and merge them:

```sh
open-shen-robot swarm-merge runs/10000-host1 runs/10000-host2 --out runs/10000
```

`swarm-merge` reads every `summary*.json` in the folders and writes `summary-merged.json`,
`summary-merged.txt` and `timeline-merged.csv`. Robot counts and latency histograms add up over
the shards. The timelines are lined up by wall clock, one row per sample interval, so the clocks
of the swarm hosts must be synchronised (NTP is enough). The server rows come from the shard that
scraped the servers most often, and the `Load.max` suggestion is computed again over the merged
timeline.

### Gate-only runs

A game server in echo mode isolates the cost of the gate. It registers with node and accepts the
gates' tunnels as any game server does, but it loads no resource pack, runs no world, never calls
dbgate and saves nothing. A swarm against it measures the gate, sdk, dispatch and node alone. Turn
it on in the game server's configuration, or in the all-in-one's:

```toml
[game]
echo = true
echo_i_know_this_breaks_players = true
```

The game refuses to start without the second key and warns loudly with it: the stub commits
real logins into a fake world with no saves, so never run it where players can reach it.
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
exports no tick metrics in echo mode, so the `Load.max` judgement rests on failures and the gate's
busy ratio, and the robots' login burst comes back as echoes.

## Reading the report

The `--out` folder receives four files:

- `summary.txt`: the short table below, also printed at the end of the run.
- `summary.json`: the same numbers in full: latency histograms, raw counts, every server's
  metrics and the timeline. Shards are merged from this file.
- `timeline.csv`: per sample interval, with a wall clock timestamp: robots online, logins begun,
  failures, packets, the swarm's own CPU time and lag, the players the servers count, and the game
  tick, gate and retransmit numbers. It ends with the run, so the robots' logouts after it are not
  part of the timeline or of `Load.max`.
- `clients.csv`: one row per robot: scenario, outcome, login time, median round trip, pings sent
  and lost, gate connect retries and packets.

```text
robots      1000 planned, 998 logged in, 996 finished, 2 failed, 1 kicked, 1 aborted, 0 swarm-side failures, 0 not started
login ms    p50 412.0  p90 820.5  p99 1530.2  max 2210.0  (n 998)
rtt ms      p50 3.1  p90 6.4  p99 18.0  max 41.2  (n 178000)
pings       178310 sent, 178000 answered, 12 late, 310 lost (0.17 %); 4 handshake retries
swarm       cpu 0.60 cores, 0.700 ms CPU per robot-second; lag ms p50 1.0  p90 1.6  p99 2.4  max 31.0  (n 89990)
server      http://game-1.test.example:9464/metrics (game), cpu 2.10 cores, rss max 2310 MiB, ...
Load.max    game 640, gate 640 (healthy up to 800 online, then tick start lateness p99 140.2 ms)
```

- **login ms** is the time from the sdk login to the end of scene entry. The `sdk`, `dispatch` and
  `enter` rows below it split it into the sdk logins, the region query, and the gate handshake
  through `EnterSceneDoneRsp`.
- **rtt ms** is the time from the moment a `PingReq` was due to its `PingRsp`, matched by its
  sequence number.
- **pings** counts every ping sent and answered. A ping answered after 5 seconds is **late** and
  still counts in the round trips. A ping unanswered after 30 seconds, or after 5 seconds when the
  robot stops, is **lost**.
- **failed** robots could not log in or play because of the region. **kicked** robots were closed
  by the gate, or heard nothing for 30 seconds. **aborted** robots were still running when the 30
  seconds of grace ran out. **swarm-side failures** are the robot's own: a socket it could not open
  or a body it could not encode; they never count against the region. The `error` rows name the
  stage and the reason.
- **swarm** is the swarm process itself: its CPU, its CPU per robot-second in the world, and the
  lag of its runtime, measured by a timer that wakes every 10 ms. A 99th percentile lag above
  50 ms marks the latencies above as including the swarm's own delay.
- **server** rows come from the scraped metrics: process CPU and resident memory, gate sessions,
  players, game tick time and start lateness, gate udp busy ratio, router queue depth, node and
  multi handling time, tick overruns and KCP retransmits. The metric names are listed below.

### The `Load.max` suggestion

The swarm judges the timeline one sample interval at a time. An interval is unhealthy when any of
these holds:

- more than 1 percent of the robots active in the interval failed because of the region. Robots
  active in an interval are those online at its start plus the logins begun during it, so the
  judgement follows the ramp. Swarm-side failures do not count;
- the 99th percentile game tick time is longer than the tick period the game exports (100 ms at
  the default `tick_hz` of 10), or the 99th percentile tick start lateness has risen by more than
  that period over the run's first sample. A host that is late while idle is judged by its rise,
  not by the absolute lateness;
- a gate's udp driver is busy more than 90 percent of the time.

The number online is the servers' own count: the players the games report online, or the gate
sessions when no game is scraped. A sample whose scrape failed adds nothing. Only when no sample
has a server count does the swarm fall back to its own robots, and it says so; in a sharded run
that is only one shard's share.

- **game N, gate N**: an interval became unhealthy. The suggestion takes the most players online
  in a healthy interval before it, keeps 20 percent of headroom, and divides it by the number of
  game servers and of gates among the scraped pages. An all-in-one counts as both.
- **not reached**: the region stayed healthy to the end. No suggestion is printed; run again with
  more robots.
- **no judgement: baseline already above budget**: the first sample's tick start lateness is
  already longer than the tick period, so the host cannot be judged. No suggestion is printed;
  find what delays the game's timers on that host first.
- **not reached: the swarm lagged**: in one interval, more than 1 percent of the lag timer's wakes
  came over 50 ms late, before the region degraded. A single stall of the host does not count.
  Later intervals say nothing about the servers; add swarm hosts or threads.

The gate's value is its `[gate] max_sessions`. The game server does not read a limit from its
configuration yet; it reports a `Load.max` of 0, which means unlimited.

> [!NOTE]
> The swarm host's own CPU limits what it can measure. The **swarm** row reports it, and a lagging
> swarm stops the `Load.max` judgement. Run the swarm on a host of its own.

### Server metrics the swarm reads

| Metric | Server | Meaning |
|---|---|---|
| `open_shen_process_cpu_milliseconds_total` | every server | CPU time, user and system |
| `open_shen_process_resident_bytes` | every server, Linux only | resident memory |
| `open_shen_game_players{state="online"}` | game | players online |
| `open_shen_game_tick_seconds` | game | one tick's run and flush |
| `open_shen_game_tick_lateness_seconds` | game | a tick's scheduled instant to its start |
| `open_shen_game_tick_period_seconds` | game | the configured tick period |
| `open_shen_game_tick_overruns_total` | game | ticks longer than the tick period |
| `open_shen_gate_sessions` | gate | live sessions |
| `open_shen_gate_udp_busy_ratio` | gate | share of the last second each udp driver was busy |
| `open_shen_gate_router_queue_depth` | gate | tunnel events waiting in each router |
| `open_shen_gate_kcp_retransmits_total` | gate | KCP segments sent again |
| `open_shen_node_message_seconds` | node | one message's handling |
| `open_shen_multi_request_seconds` | multi | one request's handling |
