# Running the Server

This guide is for operators: people running Open Shen for players. Contributors setting up a
development machine want [DEV_SETUP.md](DEV_SETUP.md) instead.

## Choosing a mode

| Mode | For | Runs |
|---|---|---|
| The all-in-one binary | Trying it out, or a small server on one machine | Every server in one process, SQLite files, no Docker |
| `src/docker-compose.yml` | The same, in a container | The all-in-one in one container, SQLite in a volume |
| `resources/deploy-compose.yml` with `resources/region-compose.yml` | A server for players | Every server in its own container, NATS, Postgres, a TLS proxy |

Every mode needs a resource pack for the 7.2 client, a folder holding `pack.toml`. The compose
files ask for its absolute path in `OPEN_SHEN_PACK`.

The all-in-one container needs nothing else:

```sh
OPEN_SHEN_PACK=/srv/open-shen/pack/7.2 docker compose -f src/docker-compose.yml up --build
```

## Quick start: the all-in-one binary

This takes you from nothing to logged in, with every server in one process on your own machine.

1. **The server.** From the Open Shen release page, download `open-shen-linux-x86_64.tar.gz`
   (Linux) or `open-shen-windows-x86_64.zip` (Windows) and unpack it. Its folder holds the
   `open-shen` binary (`open-shen.exe` on Windows) beside `resources/`, which carries the example
   config and the keys: the server looks for its keys in `resources/keys/`, relative to the
   folder you start it from.
2. **The resource pack.** Download the 7.2.0 pack from the releases of `Open-Shen-Resources`. The
   server reads the `.zip` as it is; unpacking it is optional.
3. **The config.** Copy `resources/open-shen.example.toml` to `open-shen.toml` in the unpacked
   folder, and set `[resources] path` to the pack: the `.zip` file, or the unpacked folder holding
   `pack.toml`. Relative paths are taken from the folder you start the server in.
4. **Run it** from that folder:

   ```sh
   ./open-shen
   ```

   On Windows, run `.\open-shen.exe`. With no `--config`, it reads `./open-shen.toml`
   (`--config <path>` or `OPEN_SHEN_CONFIG` name another file;
   [CONFIGURATION.md](CONFIGURATION.md)). The first start loads the pack, which
   takes a while, and logins are refused until the log shows `game serving tunnels at`. The
   SQLite databases land in `data/`, created on first start. Stop it with Ctrl+C, which saves
   every player first.
5. **The client.** Players connect with the 7.2 client and the Open Shen patch,
   `openshen-windows-x86_64.zip` from the same release page, which holds `openshen.dll` and
   `config.example.toml`.
   In the client's Unity data folder, move `Plugins/Astrolabe.dll` beside the game executable as
   `AstrolabeOrig.dll`, then copy `openshen.dll` into `Plugins/` as `Astrolabe.dll`. Copy the
   patch's `config.example.toml` beside the executable as `config.toml`. Move
   `AstrolabeOrig.dll` back before an official update.
6. **Log in.** Start the game and log in with any name and password: the example config sets
   `[sdk] auto_create = true`, so an unknown name becomes a new account with the password typed.

The patch's defaults (`address = "localhost"`, `port = 8080`, `https = false`) reach a server on
the same machine. For a server on another machine:

- In `open-shen.toml`, set `[gate] advertise_host` to the IP players reach the server on (an IP,
  not a host name) and `[sdk] gate_address` to the same IP with port 22102.
- In each player's `config.toml`, set `address` to that IP or a host name pointing at it.
- Open TCP 8080 and UDP 22102 to players (Host requirements and ports below).

`[sdk] auto_create` lets anyone who reaches port 8080 make an account. Before opening the server
to people you don't know, turn it off and create accounts with the admin CLI (Accounts below).

## The published image

Each release tag publishes one image holding every server binary, the all-in-one `open-shen`
included, and the community key set:

```sh
docker pull ghcr.io/<owner>/open-shen:<version>
```

`<version>` is the release without its `v` (`0.1.0`); `0.1` follows the newest patch release of
that minor version, and `latest` the most recently tagged release. The image runs as uid 10001,
works in `/data`, reads its config from `/etc/open-shen/open-shen.toml` (`OPEN_SHEN_CONFIG`) and
has no default command: name the binary to run.

For every server in its own container, with NATS, Postgres and a TLS proxy, use the deployment
stack below ([Deploying](#deploying)), run from the root of the release's source archive, with
`OPEN_SHEN_IMAGE` set to the image. For the all-in-one in one container, run the image directly,
with `resources/open-shen.example.toml` from the release's source archive copied to
`open-shen.toml` and the pack in a folder:

```sh
docker run -d --name open-shen --stop-timeout 100 \
    -p 8080:8080 -p 22102:22102/udp \
    -v "$PWD/open-shen.toml:/etc/open-shen/open-shen.toml:ro" \
    -v /srv/open-shen/pack/7.2:/pack:ro \
    -v open-shen-data:/data \
    -e OPEN_SHEN__RESOURCES__PATH=/pack \
    -e OPEN_SHEN__SDK__DATABASE__URL=sqlite:///data/accounts.db \
    -e OPEN_SHEN__DBGATE__DATABASE__URL=sqlite:///data/region-dev.db \
    -e OPEN_SHEN__GATE__ADVERTISE_HOST=203.0.113.7 \
    -e OPEN_SHEN__SDK__GATE_ADDRESS=203.0.113.7:22102 \
    ghcr.io/<owner>/open-shen:<version> open-shen
```

- The config mount is required: the image sets `OPEN_SHEN_CONFIG`, so a missing file stops the
  server with a read error.
- A pack `.zip` mounts the same way as a file (`-v /srv/open-shen/7.2.0.zip:/pack.zip:ro` and
  `OPEN_SHEN__RESOURCES__PATH=/pack.zip`). The mount must be readable by uid 10001.
- The two database URLs put the SQLite files in the `open-shen-data` volume. Copy them only while
  the container is stopped.
- `OPEN_SHEN__GATE__ADVERTISE_HOST` and `OPEN_SHEN__SDK__GATE_ADDRESS` carry the IP players
  reach the host on; leave both out when the client runs on the same machine.
- `--stop-timeout 100` gives the server time to save every player on `docker stop`.
- The image's `OPEN_SHEN__CRYPTO__KEYS_DIR` points at its community keys; private keys need a
  mount and that variable, as Keys and the patched client below says.
- Further settings go in the config file or as more `-e OPEN_SHEN__SECTION__KEY` variables
  ([CONFIGURATION.md](CONFIGURATION.md)); `-e RUST_LOG=...` raises the log level.

Follow the log with `docker logs -f open-shen`. To update, pull the new tag, `docker stop` and
`docker rm` the container, then run the same command with the new tag; the volume keeps the
databases. `src/docker-compose.yml` runs the same all-in-one, built from a source checkout
instead of pulled.

## Host requirements and ports

An x86-64 Linux host with Docker and Compose 2 runs the compose files; the published image is
built for x86-64 only. These are the ports the
stacks use:

| Port | Who | Open it to players |
|---|---|---|
| 80/tcp, 443/tcp | The HTTP proxy of the deployment stack (443 only with a domain) | yes |
| 8080/tcp | The HTTP side of the all-in-one and the dev stack | yes |
| 22102/udp | The first gate; further gates take 22103 and up | yes |
| 9464/tcp | Every server's Prometheus `/metrics` | no |
| 4222/tcp, 8222/tcp | NATS and its monitoring | no |
| 5432/tcp | Postgres | no |
| 22301/tcp | The game servers' tunnel | no |
| 22400/tcp | Each region's admin server, gRPC over TLS, published on `127.0.0.1` only | no |

The gates speak UDP. A firewall rule or port forward that only covers TCP lets the client
through the login screens and then fails at the door.

Keep every host's clock synced (NTP or chrony). Node orders logins and server restarts by the
wall clock: a node restarted on a clock more than about 71 minutes behind the one it replaces
refuses every login epoch its games re-announce, so they kick everyone, and a server restarted
within node's 15 s server TTL on a clock behind its dead process is told it is superseded and
shuts down. sdk hosts count too: with several sdk instances, gates and games order account
changes (bans, deletes, permission changes) by the stamp each instance writes from its own clock.

## Configuration

Every server reads one TOML file, with environment variables laid over it; the compose stacks
mount `resources/open-shen.compose.toml` and set the rest from the environment.
[CONFIGURATION.md](CONFIGURATION.md) covers both in full. The parts that catch operators out:

- A variable `OPEN_SHEN__SECTION__KEY` sets `key` in `[section]`.
- Values are read as TOML, so a string that looks like a number needs its own quotes:
  `OPEN_SHEN__SERVER__REGION='"123"'`.
- Secrets (database passwords, the NATS token) belong in environment variables or the env files
  below, never in the TOML file. The server never logs an environment value.
- `[sdk] gate_address` is the gate sdk names when the 7.2 client asks before its login, as
  `ip:port`. The dev and all-in-one compose files set it from `PUBLIC_IP`, the deployment from
  `GATE_ADDRESS` in `deploy.env` (any one region's `PUBLIC_IP:GATE_1_PORT`). Left unset, sdk
  answers 404 and the client tries official addresses instead.

## Keys and the patched client

Players connect with the 7.2 client and the Open Shen patch, whose `config.toml` names your
server: `address` (your domain or IP), `port`, and `https = true` when the proxy serves TLS.

The image carries the committed community key set, which the stock patch expects. A server with
its own private keys sets `crypto.keys_dir` to a folder in the same layout as `resources/keys/`;
the patch fetches the public halves from the server's sdk when the game starts, so players need
no rebuilt patch.

In the compose stacks that folder has to be inside the containers. sdk, dispatch and every gate
read keys, so each stack has an override that mounts it read-only at `/keys` in its own servers
and points `OPEN_SHEN__CRYPTO__KEYS_DIR` there. Export `OPEN_SHEN_KEYS` as the folder's absolute
path, or put it in the env file, and make the folder readable by the containers' user (uid
10001):

```sh
docker compose -f resources/deploy-compose.yml -f resources/deploy-keys-override.yml \
    --env-file resources/deploy.env up -d
docker compose -p open-shen-eu -f resources/region-compose.yml \
    -f resources/region-keys-override.yml --env-file resources/eu.env up -d
```

`dev-keys-override.yml` does the same for `dev-compose.yml`. Like the registration override, a
key override goes on every later command on its project: an `up -d` without it puts the
community keys back, with no warning. A `gate-2` copied into `region-compose.yml` needs its own
line in `region-keys-override.yml`.

`src/docker-compose.yml` has no override: add `${OPEN_SHEN_KEYS}:/keys:ro` to its service's
volumes and `OPEN_SHEN__CRYPTO__KEYS_DIR: /keys` to its environment by hand. The image sets that
variable to the community keys, so `crypto.keys_dir` in the TOML file alone is ignored.

## Accounts

Two settings decide how players get an account:

- `[sdk] auto_create = true` creates an account the first time someone logs in with a name the
  server doesn't know, with the password they typed. The dev stack turns it on; leave it off on
  a public server.
- The registration page at `/account/register` lets players sign up themselves. It is closed by
  default and needs a Cloudflare Turnstile site key and secret to open. Write the secret to a
  file, then add the override when starting the global stack:

```sh
export TURNSTILE_SITE_KEY=<site key> TURNSTILE_SECRET_FILE=/srv/open-shen/turnstile-secret
docker compose -f resources/deploy-compose.yml -f resources/registration-override.yml \
    --env-file resources/deploy.env up -d
```

sdk refuses to start with registration open and no secret file, so the page is never open
without its captcha.

The deployment stack leaves both closed, so its first account comes through this page. To try
it before you have your own Turnstile keys, use Cloudflare's test keys, which pass every captcha:
site key `1x00000000000000000000AA` and secret `1x0000000000000000000000000000000AA`. Swap in
your own before players arrive.

### The first administrator

Each region project runs an admin server and a `cli` service that talks to it (see
[The admin server](#the-admin-server)). The admin server accepts one token, `ops`, which holds
every permission; its value is `ADMIN_TOKEN` in the region's env file, 32 bytes or more
(`openssl rand -base64 24`). The `cli` service sends it for you, so an administrator account is
one command. The password is read from stdin, one line, never from an argument:

```sh
printf '%s\n' 'a long password' | docker compose -p open-shen-eu \
    -f resources/region-compose.yml --env-file resources/eu.env \
    run --rm -T cli account create admin --permissions '*'
```

Accounts live in the global stack, so an account made through any region's admin server can log
in to every region.

### Permission sets

An account's permissions are a comma-separated list of nodes:

- `command.give` lets the player run `give` on themselves; `command.give.others` aims it at
  another player too.
- A trailing `.*` grants everything under it: `command.*` is every game command, `*` is
  everything.
- A leading `-` takes a node away whatever else grants it: `command.*,-command.give.others` gives
  every command, but `give` only to oneself.

Set one account's permissions, or swap one set for another on every account holding exactly it:

```sh
docker compose -p open-shen-eu -f resources/region-compose.yml --env-file resources/eu.env \
    run --rm cli account permissions 7 'command.*,-command.give.others'
docker compose -p open-shen-eu -f resources/region-compose.yml --env-file resources/eu.env \
    run --rm cli account permissions-replace 'command.give' 'command.give,command.tp'
```

In the game the same is `permission set <account_id> <set>` and `permission replace <from> <to>`,
typed on a game server's console or sent to the Server contact by a player holding
`admin.account.permissions`. A change reaches players who are online without a relog.

Whoever changes a set is held to the grant guard: every node handed out, and every node the
account held before, must be covered by the changer's own set. A moderator with `command.*` and
`admin.account.permissions` can hand out game commands, but cannot make an administrator, nor
change an administrator's account. The `ops` token and the game's console hold everything.

## Deploying

A deployment is one global Compose project (NATS, the accounts database, sdk, dispatch and the
proxy) and one Compose project per region (node, dbgate, the game and gate servers, multi and the
region's own database). Run each command from the repository root.

1. Pick the image: `ghcr.io/<owner>/open-shen:<version>`, published for each release tag.
2. Copy `resources/deploy.env.example` to `resources/deploy.env` and fill it in. `REGIONS` and
   `DISPATCH_REGIONS` list every region you will run. Use long random hex strings for the token
   and passwords (`openssl rand -hex 32`); other symbols break the URLs they are put into.
3. Copy `resources/region.env.example` to one file per region, `resources/eu.env` for a region
   named `eu`, with the same image and NATS token. `ADMIN_TOKEN` is required: 32 bytes or more
   (`openssl rand -base64 24`), or the region project refuses to start.
4. Start the global stack first, since it creates the network the regions join:

```sh
docker compose -f resources/deploy-compose.yml --env-file resources/deploy.env up -d
docker compose -p open-shen-eu -f resources/region-compose.yml --env-file resources/eu.env up -d
```

Every later command on a project (`ps`, `logs`, `exec`, `pull`, `stop`, `down`) repeats its
`-p`, `-f` and `--env-file`: Compose reads the whole file for each of them and refuses to run
while a required variable is missing. For the global stack that is `-f
resources/deploy-compose.yml --env-file resources/deploy.env`, plus `-f
resources/registration-override.yml` (with `TURNSTILE_SITE_KEY` and `TURNSTILE_SECRET_FILE`
exported) while registration is open. An `up -d` without the override closes the registration
page, with no warning.

Git ignores the `.env` files under `resources/`, so the secrets in them stay out of commits.

With `PUBLIC_DOMAIN` set to a domain whose DNS points at the host, the proxy obtains a
certificate and serves HTTPS on 443. Left empty, it serves plain HTTP on port 80.

### Server-to-server security

The deployment stacks connect every server through NATS, with the token from `deploy.env`. NATS
traffic inside one host's Docker network is not encrypted; a region on another host reaches NATS
across the network, so publish NATS with TLS before setting that region's `NATS_URL` to it.

The development stack uses the message hub instead. A hub on a TCP address authenticates every
connection with a shared secret, which every container needs as a file, but it does not encrypt
the traffic. Keep it on a trusted network, or use NATS with TLS.

The tunnel between a gate and a game server always runs TLS when it crosses TCP, with no
certificate files to manage: each game process generates its own certificate at start and the
gate pins it.

### The admin server

Each region runs `admin`, the operator API the `cli` service calls. It listens on port 22400,
published on the host's loopback only; set `ADMIN_PORT` in the env file to give a second region
on one host another port. On its first start it generates a TLS certificate for the names
`localhost` and `admin` and keeps it, with its key, in the project's `admin-tls` volume, so it
survives restarts and image updates. Removing the volume makes a new one.

The `cli` service mounts that volume and trusts the certificate, and is never started by `up`:

```sh
docker compose -p open-shen-eu -f resources/region-compose.yml --env-file resources/eu.env \
    run --rm cli server list
```

A CLI outside the stack, on the same host, needs the certificate copied out first, and reads the
token from `OPEN_SHEN_ADMIN_TOKEN`:

```sh
docker compose -p open-shen-eu -f resources/region-compose.yml --env-file resources/eu.env \
    cp admin:/admin-tls/cert.pem ./eu-admin.pem
OPEN_SHEN_ADMIN_TOKEN=<token> open-shen-cli --endpoint https://localhost:22400 \
    --ca eu-admin.pem server list
```

From another machine, forward the port over SSH (`ssh -L 22400:127.0.0.1:22400 <host>`) rather
than publishing it: the certificate names only `localhost` and `admin`.

The all-in-one binary starts admin too when its file has an `[admin]` section; the example file
holds one, commented out. Left on `127.0.0.1` it needs no certificate, and the CLI reaches it with
its defaults: set `OPEN_SHEN_ADMIN_TOKEN` to a token of at least 32 bytes for both, then run
`open-shen-cli server list`. Any other `listen` needs `[admin.tls] dir`, or the binary exits 2.

## Adding a region, a game or a gate

**A region** is another region project. Add its name to `REGIONS` and `DISPATCH_REGIONS` in
`deploy.env`, restart sdk and dispatch with the same `docker compose ... up -d` command as
before, then start the region with its own env file and `-p open-shen-<region>`. Each region
publishes its own gate port: give the second region on one host a different `GATE_1_PORT`.

**Another game or gate** in a region is a copy of the `game-1` or `gate-1` block in
`region-compose.yml`, renamed `game-2` or `gate-2`, with the next `OPEN_SHEN__SERVER__ID`. A game
copy also changes the `game-1` in its tunnel address and network alias; a gate copy publishes
the next UDP port and advertises it with `OPEN_SHEN__GATE__ADVERTISE_PORT`. `deploy.replicas`
does not work here, since every copy needs its own id and every gate its own port.

## Operating

- **Health.** Every server container has a health check; `docker compose ps` shows it. The game
  server reports healthy only once it has loaded the pack, which takes a while on a cold start.
- **Logs.** `docker compose logs <service>`. For a log collector, switch every server to JSON
  lines with `OPEN_SHEN__LOGGING__FORMAT=json` and adjust detail with `RUST_LOG`.
- **Metrics.** Every server serves Prometheus `/metrics` on port 9464 inside its container. No
  file publishes it: add your Prometheus to the `open-shen` network, or publish the port of the
  services you scrape.
- **Updating.** Change `OPEN_SHEN_IMAGE`, `docker compose pull`, then `up -d` each region before
  the global stack. Servers of different builds work together, so regions can move one at a time.
- **Stopping.** `docker compose stop` gives each server 100 seconds to save players and shut
  down cleanly before Docker kills it. Stop or `down` every region project before the global
  stack, and start the global stack first: a region's game server saves through NATS, so it loses
  unsaved progress if NATS is gone, and the global stack's `down` cannot remove the `open-shen`
  network while a region is still on it.
- **Backups.** `pg_dump` the accounts database and each region's database:
  `docker compose -p open-shen-eu -f resources/region-compose.yml --env-file resources/eu.env
  exec db pg_dump -U open_shen region > eu.sql`. SQLite files are safe to copy only while their
  servers are stopped.
- **Maintenance windows.** A region's `stop_server` entry in its dispatch config (`begin`, `end`,
  `message`, `allow_ips`) shows players the maintenance notice for that window. To open or end
  one without a restart, `cli maintenance set <region> --begin <time> --end <time> --message
  <text>` (times in RFC 3339, `--allow-ip` once per address that may still log in) and `cli
  maintenance clear <region>`; a window set this way takes the place of the config's.
- **Audit log.** Every admin call, and every console or chat command that got as far as a
  decision, leaves a row: `cli audit list` shows the newest first, narrowed with `--since`,
  `--until`, `--caller 'token ops'` or `--caller 'player <uid>'`, `--uid` and `--limit`.
- **Stub overrides and announcements.** sdk serves the files in `[sdk] static_dir`. To use one in
  the global stack, mount a folder into the sdk container read-only and set
  `OPEN_SHEN__SDK__STATIC_DIR` to its path there.

## Troubleshooting

- **The client stops right after the password login, the Start button grey.** sdk refused the
  login because its `x-rpc-device_id` header never arrived; sdk's log warns that a login was
  refused without it. A proxy in front of sdk has to pass headers holding an underscore: Caddy
  2.11 needs `expected_underscore_headers x-rpc-device_id` in its global `servers` block (the
  shipped `Caddyfile` has it), nginx needs `underscores_in_headers on`.
- **The client stays on the region list.** Dispatch has no live gate to offer for the region, or
  does not know the region. Check `docker compose ps` in the region project, and that the region
  is in `DISPATCH_REGIONS`; dispatch ignores a region it has no entry for.
- **The client stops at the door screen.** Dispatch handed out a gate the client can't reach.
  Check that `PUBLIC_IP` is the address players reach the host on, and that the gate's UDP port
  is open and forwarded.
- **The client gets past the door, then disconnects.** The gate reached no game server. Check the
  game server's health and its log; a missing or wrong pack stops it at startup.
