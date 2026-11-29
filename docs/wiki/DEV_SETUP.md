# Setting Up a Development Environment

This guide gets a contributor from a fresh clone to a running server and a client logged in to
it. Operators running a server for players want [USER_RUNNING.md](USER_RUNNING.md) instead.

## Prerequisites

- **rustup.** The repository pins a nightly toolchain in `rust-toolchain.toml`. Run
  `rustup toolchain install` once from the repository root to install it; rustup's habit of
  installing a pinned toolchain on first use is deprecated, so don't rely on it.
- **git with submodules.** The protocol definitions live in a submodule at
  `crates/open-shen-proto`, and nothing builds without it. Clone with
  `git clone --recurse-submodules`, or run `git submodule update --init` in an existing clone.
  To check a clone, run `git submodule status crates/open-shen-proto`: a line starting with `-`
  means the submodule is not checked out, and every cargo command fails with "failed to load
  manifest for workspace member `crates/open-shen-proto`" until you run the update.
- **Docker with Compose 2**, optional. Only needed for the compose stacks below.
- **bun**, optional. Only needed for the scripts in the protocol repository.

## Building and the CI gate

CI runs three commands on every push and pull request. Run the same three before you push:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

A few test suites need something outside the repository and are skipped when it isn't there:

- `OPEN_SHEN_TEST_NATS_URL`, for example `nats://127.0.0.1:4222`, runs the transport tests
  against a real NATS server.
- `OPEN_SHEN_TEST_POSTGRES_URL`, for example `postgres://user:password@127.0.0.1/open_shen_test`,
  runs the storage tests against Postgres as well as SQLite.
- `OPEN_SHEN_TEST_MYSQL_URL`, for example `mysql://user:password@127.0.0.1`, runs them against
  MySQL or MariaDB; the user creates and drops databases, creates triggers and reads lock waits
  (`PROCESS`, and `SELECT` on `performance_schema`), so root on a throwaway server is simplest.
- `OPEN_SHEN_TEST_MONGODB_URL`, for example `mongodb://127.0.0.1/?replicaSet=rs0`, runs them
  against MongoDB. It must reach a replica set or `mongos` and name no database; each test makes
  its own. A run opens thousands of files, so `mongod` needs an open-file limit of at least
  64000 (`docker run --ulimit nofile=64000:64000`); the tests refuse a lower one on a replica
  set's primary or a standalone `mongod`, never through `mongos`. The check needs the
  `clusterMonitor` role and is skipped for a user without it.
- `OPEN_SHEN_TEST_MONGODB_STANDALONE_URL`, for example `mongodb://127.0.0.1:27018/`, a standalone
  `mongod`, checks that the storage appends, trims and purges there without transactions.
- `OPEN_SHEN_TEST_PACK`, the path of a resource pack folder, runs the tests that read real game
  data.

## A resource pack

The server reads game data from a resource pack: a folder holding `pack.toml` and the data next
to it. Packs are built and published from their own repository, `Open-Shen-Resources`; download
a built pack for 7.2 rather than building one.

The config key `[resources] path` names the pack folder. The example config expects it at
`pack/7.2` inside the repository; `pack/` is kept out of Docker builds, so a pack stored there
never ends up in an image.

## Keys

The committed community key set under `resources/keys/` works with the stock client patch, and
it is the default `[crypto] keys_dir`, so there is nothing to set up.

To use private keys, keep a folder with the same layout as `resources/keys/` outside the
repository and point `crypto.keys_dir` at it. The patch fetches the public halves from sdk when
the game starts, so it needs no rebuild.

In the dev stack, export `OPEN_SHEN_KEYS` as the absolute path of that folder and add
`resources/dev-keys-override.yml` with a second `-f`. It mounts the folder in sdk, dispatch and
gate, which read the keys, and the containers' user (uid 10001) must be able to read it.

## Running

The all-in-one binary runs every server in one process, on the in-process broker, with SQLite
files under `data/`:

```sh
cargo run -p open-shen --bin open-shen -- --config resources/open-shen.example.toml
```

To run every server in its own container instead, the way a deployment does, use the dev
compose stack from the repository root. `OPEN_SHEN_PACK` must be an absolute path to the folder
holding `pack.toml`:

```sh
export OPEN_SHEN_PACK=$PWD/pack/7.2
docker compose -f resources/dev-compose.yml up --build
```

The stack has one region, `dev`. node hosts the message hub on a Unix socket in the `hub`
volume; sdk, dispatch, dbgate, game, gate and multi each run in their own container and keep
their SQLite files in the `data` volume. A Caddy proxy serves the HTTP side on port 8080 and the
gate listens on UDP 22102. `docker compose -f resources/dev-compose.yml ps` shows when every
service is healthy.

Set `PUBLIC_IP` to the IP the client reaches your machine on if it isn't `127.0.0.1`. It must be
an IP, not a host name.

## Running one server from `cargo run`

To debug one server under a debugger or with a fresh build, run it on your machine against the
rest of the dev stack. The hub socket normally sits in a Docker volume that only root can reach,
so start the stack with `resources/dev-hub-override.yml`: it bind-mounts a folder of yours in
place of the `hub` volume and runs the containers in your group, which is what lets your process
and theirs open each other's sockets. This needs rootful Docker on Linux: rootless Docker and
Podman map the containers' ids to other host ids, and Docker Desktop's VM does not pass a Unix
socket through a bind mount.

```sh
export OPEN_SHEN_PACK=$PWD/pack/7.2 OPEN_SHEN_GID=$(id -g)
export OPEN_SHEN_HUB_DIR=${XDG_STATE_HOME:-$HOME/.local/state}/open-shen-hub
mkdir -p "$OPEN_SHEN_HUB_DIR" && chmod 770 "$OPEN_SHEN_HUB_DIR"
docker compose -f resources/dev-compose.yml -f resources/dev-hub-override.yml up --build -d
```

Keep the folder out of `/tmp`: the stack restarts after a reboot, and the override refuses to
start when the folder is missing rather than let Docker create it owned by root. Every later
`docker compose` command on the stack repeats both `-f` and needs the three variables.

Then stop the server's container and start it from `cargo run` with the stack's settings. For the
game:

```sh
docker compose -f resources/dev-compose.yml -f resources/dev-hub-override.yml stop game
OPEN_SHEN__BROKER__KIND=hub \
OPEN_SHEN__BROKER__HUB__ADDRESS=unix:$OPEN_SHEN_HUB_DIR/hub.sock \
OPEN_SHEN__SERVER__REGION=dev OPEN_SHEN__SERVER__ID=1 \
OPEN_SHEN__RESOURCES__PATH=$OPEN_SHEN_PACK \
OPEN_SHEN__GAME__TUNNEL__LISTEN=unix:$OPEN_SHEN_HUB_DIR/game-1.sock \
OPEN_SHEN__GAME__TUNNEL__ADVERTISE=unix:/run/open-shen/game-1.sock \
    cargo run -p open-shen-game -- --config resources/open-shen.compose.toml
```

The game listens on the host path but advertises the path the gate container sees. The other
servers that work this way take the same broker variables plus whatever their container paths
were: multi `OPEN_SHEN__RESOURCES__PATH`, dbgate an `OPEN_SHEN__DBGATE__DATABASE__URL` on your
machine (an empty database), and node `OPEN_SHEN__BROKER__HUB__SERVE=true` to host the hub. sdk
and dispatch don't, since the proxy only reaches their containers, and neither does the gate,
since the game container advertises its tunnel at a path that exists only inside the containers.

`docker compose -f resources/dev-compose.yml -f resources/dev-hub-override.yml start game` puts
the container back once your process has stopped.

## Connecting the 7.2 client

Build the patch DLL in `src/open-shen-client`. Move the client's own `Astrolabe.dll`, in the
`Plugins/` folder of its Unity data folder, beside the game executable as `AstrolabeOrig.dll`,
copy `openshen.dll` into `Plugins/` as `Astrolabe.dll`, and copy `config.example.toml` beside the
executable as `config.toml`. Move `AstrolabeOrig.dll` back before an official update. The defaults (`localhost`, port 8080, plain HTTP) already point at
both the all-in-one and the dev stack.

When a login fails, raise the log level of the server involved. `RUST_LOG` takes the usual
filter syntax:

- `RUST_LOG=open_shen_sdk=debug` for account and token problems;
- `RUST_LOG=open_shen_dispatch=debug` when the client stops at the region list;
- `RUST_LOG=open_shen_gate=debug,open_shen_game=debug` when it stops after the door screen.

In the dev stack, set `RUST_LOG` before `docker compose up`; every server reads it.

## Where to read next

`AGENTS.md` describes the repository layout and the conventions every change follows, and
`docs/agents/` holds the design plan of each part of the server.
[CONFIGURATION.md](CONFIGURATION.md) explains the config file and its environment overrides.
