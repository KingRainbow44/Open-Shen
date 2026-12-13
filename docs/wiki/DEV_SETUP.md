# Setting Up a Development Environment

This page covers building Open Shen from a fresh clone, connecting a client to the build, running
the CI gate and the development compose stack, and debugging a single server.

## Prerequisites

### rustup and the pinned toolchain

The repository pins a nightly toolchain in `rust-toolchain.toml`. Install it once from the
repository root:

```sh
rustup toolchain install
```

Do not rely on rustup to install the toolchain the first time cargo runs.

### The submodules

The protocol definitions and the client patch are in git submodules at `crates/open-shen-proto`
and `src/open-shen-client`, and nothing builds without them. Clone with submodules:

```sh
git clone --recurse-submodules https://github.com/KingRainbow44/Open-Shen.git
```

In an existing clone, fetch it with:

```sh
git submodule update --init
```

To check a clone, run `git submodule status`. A line that starts with `-` means that submodule
is not checked out. Until it is, every cargo command fails with an error like this one:

```
failed to load manifest for workspace member `crates/open-shen-proto`
```

### Optional tools

- **Docker with Compose 2.23.1 or newer.** Required only for the dev compose stack described
  below.
- **bun.** Required only for the scripts in the protocol repository.

## A resource pack

The server reads its game data from a resource pack: a folder that holds `pack.toml`. Packs are
built and published in the `Open-Shen-Resources` repository.
Download a built pack for 7.2 from its releases; there is no need to build one.

The configuration key `[resources] path` names the pack. The example configuration expects it at
`pack/7.2` inside the repository, so unpacking it there requires no edits. From the repository
root:

```sh
mkdir -p pack && unzip <file>.zip -d pack/7.2 && ls pack/7.2/pack.toml
```

If `ls` cannot find `pack.toml`, the zip contained a folder of its own. Move that folder's contents
up into `pack/7.2`, or point `[resources] path` at it.

## Keys

The community key set is committed under `resources/keys/`. It works with the stock client patch
and is the default `[crypto] keys_dir`, so it needs no setup.

To use private keys, keep a folder with the same layout as `resources/keys/` outside the
repository, and point `crypto.keys_dir` at it. The patch does not need a rebuild. In the compose
stack, keys are supplied through a second compose file; see [Private keys in the stack](#private-keys-in-the-stack).

## Running the all-in-one

The all-in-one binary runs every server in one process. From the repository root:

```sh
cargo run -p open-shen --bin open-shen -- --config resources/open-shen.example.toml
```

Wait for `game serving tunnels at` in the log before logging in. The example configuration has
`auto_create` enabled, so any name and password logs in, and the first login with a new name
creates that account. The databases are written to `data/`.

The release profile uses link-time optimisation and one codegen unit, so a `--release` build is
slow. For a quicker local release build, prefix the command with
`CARGO_PROFILE_RELEASE_LTO=false CARGO_PROFILE_RELEASE_CODEGEN_UNITS=256 CARGO_PROFILE_RELEASE_STRIP=false`.

## Connecting the 7.2 client

Build the patch DLL in `src/open-shen-client`. On Windows:

```sh
cargo build --release -p open-shen-client
```

This produces `target/release/openshen.dll`. On Linux, cross-build it with `cargo xwin`, after
installing it and adding the target once:

```sh
cargo install cargo-xwin
rustup target add x86_64-pc-windows-msvc
cargo xwin build -p open-shen-client --release --target x86_64-pc-windows-msvc
```

This produces `target/x86_64-pc-windows-msvc/release/openshen.dll`.

Install it with `src/open-shen-client/config.example.toml` as [CLIENT.md](CLIENT.md) describes.
The patch's defaults (`localhost`, port 8080, plain HTTP) already reach both the all-in-one and the
dev stack.

## The CI gate

CI runs these commands on every push and pull request. Run the same commands before pushing:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

`cargo test --workspace` also checks that [COMMANDS.md](COMMANDS.md) matches the server's
commands. A targeted `cargo test -p open-shen-game` skips that check. After you change a command,
regenerate the page:

```sh
OPEN_SHEN_BLESS_COMMANDS=1 cargo test -p open-shen -p open-shen-game command_reference
```

CI also builds the protocol loader. If you change the gate, the protocol crates or the protobuf
compiler, also run these two commands:

```sh
cargo clippy -p open-shen-gate -p open-shen-proto -p open-shen-protobuf-compiler \
    -p open-shen-protobuf-fixtures --all-targets \
    --features open-shen-gate/runtime-schema,open-shen-protobuf-compiler/runtime \
    --features open-shen-protobuf-fixtures/runtime-schema -- -D warnings
cargo test -p open-shen-gate -p open-shen-proto -p open-shen-protobuf-compiler \
    -p open-shen-protobuf-fixtures \
    --features open-shen-gate/runtime-schema,open-shen-protobuf-compiler/runtime \
    --features open-shen-protobuf-fixtures/runtime-schema
```

CI also checks that every compose file parses, with its required variables set to dummy values:
`docker compose -f <file> config -q`.

## Optional test suites

Some tests depend on something outside the repository. They are skipped unless the variable that
enables them is set:

| Variable | Example | Runs |
|---|---|---|
| `OPEN_SHEN_TEST_NATS_URL` | `nats://127.0.0.1:4222` | The transport tests against a real NATS server |
| `OPEN_SHEN_TEST_JETSTREAM_URL` | `nats://127.0.0.1:4222` | The key-value and lease tests against a NATS server running JetStream in domain `hub` |
| `OPEN_SHEN_TEST_JETSTREAM_CONTAINER` | `kv-nats` | The docker container behind `OPEN_SHEN_TEST_JETSTREAM_URL`, which the lease tests pause |
| `OPEN_SHEN_TEST_POSTGRES_URL` | `postgres://user:password@127.0.0.1/open_shen_test` | The storage tests against Postgres, as well as SQLite |
| `OPEN_SHEN_TEST_MYSQL_URL` | `mysql://user:password@127.0.0.1` | The storage tests against MySQL or MariaDB |
| `OPEN_SHEN_TEST_MONGODB_URL` | `mongodb://127.0.0.1/?replicaSet=rs0` | The storage tests against MongoDB |
| `OPEN_SHEN_TEST_MONGODB_STANDALONE_URL` | `mongodb://127.0.0.1:27018/` | The storage tests against a standalone `mongod` |
| `OPEN_SHEN_TEST_PACK` | the path of a pack folder | The tests that read real game data |

The database suites have the following requirements:

- **MySQL.** The user creates and drops databases, creates triggers and reads lock waits. This
  requires `PROCESS` and `SELECT` on `performance_schema`. The simplest option is root on a
  disposable server.
- **MongoDB.** The URL must reach a replica set or `mongos`, and must not name a database: each
  test creates its own. A run opens thousands of files, so `mongod` needs an open-file limit of at
  least 64000 (`docker run --ulimit nofile=64000:64000`).
- **The open-file check.** The tests refuse a lower limit on a replica set's primary or a
  standalone `mongod`, but never check through `mongos`. The check requires the `clusterMonitor`
  role, and it is skipped for a user without it.
- **JetStream.** The key-value tests are marked ignored instead of skipped, so they show in every
  run. They run with `cargo test -p open-shen-transport --test kv --test kv_partition -- --ignored`
  and fail when a variable is missing. The server needs `jetstream { domain: hub }` in its config
  file, and the tests in `kv_partition` pause its container, so it must not be shared.

## Running the dev compose stack

`src/docker-compose.yml` builds every server from your checkout and runs each in its own
container. It is intended for development. The production compose files are in
`resources/compose/`, and [ADMIN_QUICK_START.md](ADMIN_QUICK_START.md) covers them.

From the repository root, with `OPEN_SHEN_PACK` set to the absolute path of the folder that holds
`pack.toml`:

```sh
export OPEN_SHEN_PACK=$PWD/pack/7.2
docker compose -f src/docker-compose.yml up --build
```

The stack has one region, `dev`:

- node hosts the message hub on a Unix socket in the `hub` volume.
- sdk, dispatch, dbgate, game, gate, multi and admin each run in their own container. They keep
  their SQLite files in the `data` volume.
- A Caddy proxy serves the HTTP side on port 8080, and the gate listens on UDP 22102.
- sdk has `auto_create` enabled, so any name and password logs in.

The configuration every server reads is written inline under `configs:` at the top of the file.
The remaining settings come from each service's environment.

`docker compose -f src/docker-compose.yml ps` shows when every service is healthy. The game becomes
healthy only after it has loaded the pack, so it is the last.

If the client reaches your machine on an IP other than `127.0.0.1`, set `PUBLIC_IP` to that IP
before `up`. It must be an IP, not a host name.

The admin server listens on `127.0.0.1:22400`. It uses a fixed development token unless
`ADMIN_TOKEN` is set. The `cli` service connects to it, and `up` never starts that service:

```sh
docker compose -f src/docker-compose.yml run --rm cli server list
```

### Private keys in the stack

The stack's image points `OPEN_SHEN__CRYPTO__KEYS_DIR` at the community keys, so setting
`crypto.keys_dir` alone has no effect there. Mount your folder with a second compose file instead.

1. Save this as `resources/compose/dev-keys.local.yml`. Git ignores every `*.local.yml` in that
   folder, so it stays out of your commits:

   ```yaml
   # Mounts private keys in sdk, dispatch and gate; add it after src/docker-compose.yml.
   x-keys: &keys
       volumes:
           - ${OPEN_SHEN_KEYS:?set OPEN_SHEN_KEYS to the absolute path of the private key folder}:/keys:ro
       environment:
           OPEN_SHEN__CRYPTO__KEYS_DIR: /keys

   services:
       sdk: *keys
       dispatch: *keys
       gate: *keys
   ```

2. Make the folder readable by uid 10001.
3. Export `OPEN_SHEN_KEYS` as the folder's absolute path, and pass the file with a second `-f`:

   ```sh
   export OPEN_SHEN_KEYS=/path/to/your/keys
   docker compose -f src/docker-compose.yml -f resources/compose/dev-keys.local.yml up --build
   ```

> [!WARNING]
> Pass the second `-f` on every later command on the stack as well. An `up` without it restores
> the community keys without warning.

## Running one server from `cargo run`

To debug one server under a debugger or with a fresh build, run it on your machine against the
rest of the dev stack.

The hub socket normally sits in a Docker volume that only root can reach. A second compose file
moves it to a folder of yours.

> [!IMPORTANT]
> This requires rootful Docker on Linux. Rootless Docker, Podman and Docker Desktop do not work.

1. Save this as `resources/compose/dev-hub.local.yml`:

   ```yaml
   # Puts the hub folder on the host, for a server run with `cargo run`; add it after src/docker-compose.yml.
   x-hub: &hub
       # Your group, since the hub and tunnel sockets are 0660.
       user: "10001:${OPEN_SHEN_GID:?set OPEN_SHEN_GID to your group id, from id -g}"
       volumes:
           # Docker would create a missing folder owned by root, locking you out of it.
           - type: bind
             source: ${OPEN_SHEN_HUB_DIR:?set OPEN_SHEN_HUB_DIR to the absolute path of a folder your group can write}
             target: /run/open-shen
             bind:
                 create_host_path: false

   services:
       node: *hub
       sdk: *hub
       dispatch: *hub
       dbgate: *hub
       game: *hub
       gate: *hub
       multi: *hub
       admin: *hub
   ```

2. Set the three variables, create the folder and start the stack with both files:

   ```sh
   export OPEN_SHEN_PACK=$PWD/pack/7.2 OPEN_SHEN_GID=$(id -g)
   export OPEN_SHEN_HUB_DIR=${XDG_STATE_HOME:-$HOME/.local/state}/open-shen-hub
   mkdir -p "$OPEN_SHEN_HUB_DIR" && chmod 770 "$OPEN_SHEN_HUB_DIR"
   docker compose -f src/docker-compose.yml -f resources/compose/dev-hub.local.yml up --build -d
   ```

   Keep the folder out of `/tmp`. The stack restarts after a reboot, and the compose file refuses
   to start when the folder is missing.

3. Stop the server's container, then start it from `cargo run` with the same settings the
   container had. For the game:

   ```sh
   docker compose -f src/docker-compose.yml -f resources/compose/dev-hub.local.yml stop game
   OPEN_SHEN__BROKER__KIND=hub \
   OPEN_SHEN__BROKER__HUB__ADDRESS=unix:$OPEN_SHEN_HUB_DIR/hub.sock \
   OPEN_SHEN__SERVER__REGION=dev OPEN_SHEN__SERVER__ID=1 \
   OPEN_SHEN__RESOURCES__PATH=$OPEN_SHEN_PACK \
   OPEN_SHEN__GAME__TUNNEL__LISTEN=unix:$OPEN_SHEN_HUB_DIR/game-1.sock \
   OPEN_SHEN__GAME__TUNNEL__ADVERTISE=unix:/run/open-shen/game-1.sock \
       cargo run -p open-shen-game -- --config /dev/null
   ```

   `--config /dev/null` gives the server an empty file, so every value comes from these
   environment variables. The game listens on the host path, but advertises the path that the
   gate container sees.

4. When your process has stopped, restore the container:

   ```sh
   docker compose -f src/docker-compose.yml -f resources/compose/dev-hub.local.yml start game
   ```

Every `docker compose` command on the stack repeats both `-f` options and needs the three
variables.

The other servers that support this take the same broker, region and id variables, plus the
settings their container had:

- **multi:** `OPEN_SHEN__RESOURCES__PATH`, and the service list the inline configuration gave it:

  ```sh
  OPEN_SHEN__MULTI__SERVICES='["mail", "social", "offline", "activity", "blueprint", "mp", "match", "gcg"]'
  ```

- **dbgate:** an `OPEN_SHEN__DBGATE__DATABASE__URL` on your machine. It starts as an empty
  database.
- **node:** `OPEN_SHEN__BROKER__HUB__SERVE=true`, so that it hosts the hub.

sdk, dispatch and gate cannot run this way.

## Debugging a failed login

Raise the log level of the server involved. `RUST_LOG` accepts the standard filter syntax:

| Where the client stops | Filter |
|---|---|
| The login itself: account and token problems | `RUST_LOG=open_shen_sdk=debug` |
| The region list | `RUST_LOG=open_shen_dispatch=debug` |
| After the door screen | `RUST_LOG=open_shen_gate=debug,open_shen_game=debug` |

In the dev stack, set `RUST_LOG` before `docker compose up`, and every server reads it.
[TROUBLESHOOTING.md](TROUBLESHOOTING.md) lists the common causes for each stop.

## Where to read next

- `AGENTS.md` describes the repository layout and the conventions every change follows.
- `docs/agents/` holds the design plan of each part of the server.
- [CONFIGURATION.md](CONFIGURATION.md) explains the configuration file and its environment
  overrides.
