# Configuration

Every Open Shen server, and the all-in-one `open-shen` binary, reads one TOML document: a config
file, with environment variables laid over it. `resources/open-shen.example.toml` is a complete
example to start from.

## Where the file comes from

The server looks in three places and takes the first that applies:

1. `--config <path>` on the command line.
2. The `OPEN_SHEN_CONFIG` environment variable.
3. `open-shen.toml` in the working directory.

A file named by `--config` or `OPEN_SHEN_CONFIG` must exist; if it does not, the server stops
with a read error. Only the default `./open-shen.toml` may be missing. The document then starts
empty and every value comes from the environment, which suits a container configured entirely
through its environment.

The startup log says which case it hit: `config from <path>`, or `no config file, environment
only`.

## Environment overrides

A variable named `OPEN_SHEN__<SECTION>__<KEY>` sets one key of the document, on top of the file:

| Variable | Sets |
|---|---|
| `OPEN_SHEN__SERVER__ID=2` | `id = 2` in `[server]` |
| `OPEN_SHEN__GAME__RUNTIME__TICK_HZ=20` | `tick_hz = 20` in `[game.runtime]` |
| `OPEN_SHEN__METRICS__LISTEN=0.0.0.0:9465` | `listen = "0.0.0.0:9465"` in `[metrics]` |

The rules:

- The prefix is exactly `OPEN_SHEN__`, upper case, two underscores. `open_shen__server__id` is
  ignored, and `OPEN_SHEN_CONFIG` (one underscore) is the file path, never an override.
- The rest of the name splits on double underscores, and each part is lowercased. Single
  underscores stay inside a key: `TICK_HZ` is `tick_hz`.
- Tables that do not exist yet are created. A variable whose path runs through a key that holds
  a plain value, not a table, is an error.
- Variables apply in name order, so a longer path wins over a table a shorter one set:
  `OPEN_SHEN__METRICS='{ enabled = true, listen = "0.0.0.0:9464" }'` together with
  `OPEN_SHEN__METRICS__LISTEN=0.0.0.0:9465` listens on port 9465.
- Two variables that differ only in case name the same key, and the server refuses to start. So
  does a `.` inside a part (`OPEN_SHEN__DB.PORT__X`).
- Values may be secrets, so they are never logged. The startup log lists only the keys the
  environment set (`set from the environment: server.id, metrics.listen`), and a section that
  fails to load because of an environment value is reported by its name alone.

### Quoting values

Each value is read as a TOML value, exactly as it would be written after `key = ` in the file:

- `20` is an integer, `1.5` a float, `true` and `false` booleans, `2026-11-18` a date.
- `["a", "b"]` is an array and `{ a = 1 }` an inline table.
- `"text"`, with its quotes, is a string.

Text that is not a valid TOML value is taken as a string as it stands, so
`OPEN_SHEN__SERVER__REGION=dev` and `OPEN_SHEN__METRICS__LISTEN=0.0.0.0:9465` need no quotes.

A string that looks like a number, a boolean or a date must carry its own quotes, because a value
is never converted to the type the key expects. `OPEN_SHEN__SERVER__REGION=123` is the integer
`123`, and `[server]` then fails to load; the region named `123` is written with the quotes inside
the value:

```sh
OPEN_SHEN__SERVER__REGION='"123"'
```

The outer single quotes are for the shell, which strips them and leaves `"123"`. In a Compose
`environment:` block the same value is `OPEN_SHEN__SERVER__REGION: '"123"'`.

## Idle group scripts (`[game.groups]`)

The game server keeps what it reads out of each group script it has run (the group's monsters,
gadgets, triggers and suites), and drops it once no world has used the group for a while, as the
official server does.

```toml
[game.groups]
script_idle_ms = 300000          # the default: unused for 5 minutes
script_evict_every_ms = 120000   # the default: looked for every 2 minutes
```

- A dropped group is read again from its script, which stays compiled in memory, the next time
  a world loads it.
- `script_evict_every_ms = 0` is refused at startup.

## Daily reset time zone (`[game.daily]`)

The 4 am daily reset (shop and tower refreshes, a friend's "Today", days offline) runs on the
host's clock, as the official server does.

```toml
[game.daily]
timezone = "America/New_York"   # optional: any IANA name, used instead of the host's zone
```

- With no `timezone`, the game server reads the host's zone once at startup: `TZ` if set, else
  `/etc/localtime`. If neither names a zone, it uses UTC.
- A container sees UTC unless it is given one. Pass `TZ` (for example `TZ: America/New_York` in
  the Compose `environment:` block), mount the host's `/etc/localtime`, or set `timezone`.
- Every game server of a region should end up on the same zone, so all its players roll over
  together. When a region's game servers run on more than one host, set `timezone` rather than
  trusting each host's zone.
- Older installs reset at 04:00 UTC whatever the host. Upgrading on a host whose zone is not UTC
  moves the reset to the host's 04:00, and players can get a second reset that day. Set
  `timezone = "UTC"` to keep the old time.
- An unknown name is refused at startup.

## Free top-ups (`[game.shop]`)

There is no payment provider. A purchase that would cost real money is completed by the game
server itself, for free, and delivered as a paid order would be.

```toml
[game.shop]
free_recharge = true   # the default
```

- Genesis Crystal packs give their crystals, with the first-purchase bonus the first time a pack
  is bought and the normal bonus after that.
- The Blessing of the Welkin Moon gives its crystals at once and its primogems every day. Once a
  player has more than 180 days left, another purchase is refused, as in the official game.
- The battle pass products unlock the Gnostic Hymn, the Gnostic Chorus with its extra levels and
  reward, or the upgrade from one to the other, for the season that is running.
- With `free_recharge = false`, every purchase is refused and nothing is granted. Products can
  still be granted with the `recharge` console command or the admin API.

## Quest conditions the server cannot read (`[game.quest]`)

Some quest steps wait on a condition the server has no reading for yet (a newer condition type,
or one tied to a system that is not built). The official server lets such a condition pass, and
so does Open Shen by default.

```toml
[game.quest]
strict_unsupported_cond = false   # the default
```

- With the default, a step whose accept conditions include one the server cannot read is
  accepted once its other conditions hold. The server logs the condition's type once per process
  at debug level.
- With `strict_unsupported_cond = true`, such a condition never holds, so the step is never
  accepted on its own. Stricter than the official server; a step can still be started with
  `quest accept <id> --force`.
- Only accept conditions are affected. A step's finish and fail objectives of a type the server
  cannot read never move, as on the official server.
- A main quest that uses a type the server cannot read is still held back by the startability
  gate and listed by `quest-report`.

## Skipping the born screen (`[game.debug]`)

For testing with fresh accounts, the game server can skip the character choice screen.

```toml
[game.debug]
auto_born = false   # the default
```

- With `auto_born = true`, a player who logs in without an avatar is born on the spot as Aether,
  the boy traveler, with the nickname `Traveler`, and goes straight into the world. The name can
  be changed in game afterwards.
- The born nickname audit (`[game.audit] url`) is not asked for this name.
- If the resource pack refuses the born, the server logs a warning and shows the normal character
  choice screen.
- Keep it off on a server players use: nobody gets to pick their traveler.

## Metrics (`[metrics]`)

Every server process serves `GET /metrics` in the Prometheus text format.

```toml
[metrics]
enabled = true            # the default
listen = "0.0.0.0:9464"   # the default
```

- With no `[metrics]` section, both defaults apply, so metrics are on at `0.0.0.0:9464`.
- `enabled = false` opens no metrics port at all.
- If the port cannot be bound, the server stops at startup.
- Every metric carries the labels `process` (the server kind, or `all-in-one`), `server_id` and,
  for regional servers with `[server] region` set, `region`.
- The all-in-one serves a single `/metrics` for every server it runs.

Two servers on one host cannot share the port. When several of them start from the same file,
give each process its own address through the environment:

```sh
OPEN_SHEN__METRICS__LISTEN=0.0.0.0:9465 open-shen-gate --config open-shen.toml
OPEN_SHEN__METRICS__LISTEN=0.0.0.0:9466 open-shen-game --config open-shen.toml
```

Under Compose each container has its own network, so the default port never collides there.
