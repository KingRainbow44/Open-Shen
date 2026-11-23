# Human - Compose Deploy

"In-process too"

"Yes, `open-shen` binary in the facade crate"

"Multi-region by design"

"Blob per player. Support SQLite, Postgres, MySQL, MongoDB. The other databases can be later. At the
very least SQLite and Postgres. Make sure that it supports all kinds of databases in the future
(unless NoSQL comes with too many problems)."

"External path, tool in pack repo"

"Key files under `resources/`, no linking"

---

# Agent - Compose Deploy

## Scope

Builds the container side of Open Shen:

- one Dockerfile for the whole Cargo workspace and the image it produces;
- `src/docker-compose.yml`, `resources/dev-compose.yml` and `resources/deploy-compose.yml`, which
  exist today as empty files, plus the new `resources/region-compose.yml`;
- the target topology for one region and for several;
- NATS in deployment and the socket hub in development; SQLite and Postgres volumes; the resource
  pack mount, the committed keys in the image and an optional private key mount; health checks;
  the reverse proxy; the admin server's TLS volume and the one-off CLI service;
- the CI job that publishes the image to GitHub Container Registry on every version tag;
- the CI gate workflow running fmt, clippy, tests and `docker compose config -q` on every push and
  pull request;
- the outlines of `docs/wiki/DEV_SETUP.md` and `docs/wiki/USER_RUNNING.md`, today title-only stubs.

Human decisions this plan follows, in the ledger's words: each server runs separately, Docker
Compose spins up everything and a message broker connects them; transports are NATS in
production, the socket hub, and in-process for tests and the all-in-one dev binary, which starts
every enabled server from one TOML file with SQLite and no Docker; every server but sdk and
dispatch belongs to a region; persistence is a blob per player, SQLite and Postgres first; the
resource pack is an external directory named in config; the community key files are committed
under `resources/keys/`, servers read them from `crypto.keys_dir`, and nothing links them.

Left to other plans: the all-in-one binary itself and `--health` (`022_SERVER_FACADE`), the hub
inside node (`012_TRANSPORT_BACKENDS`, `028_NODE`), each server's config keys (its plan), the
admin CLI (`035_ADMIN`), the resource pack's contents and its build (`018_RESOURCE_PACK`).

## Depends on

- `022_SERVER_FACADE`: binary names (`open-shen-<server>`, `open-shen`), `OPEN_SHEN_CONFIG`,
  `OPEN_SHEN__SECTION__KEY` overrides, `--health`, `resources/open-shen.example.toml`, the HTTP
  merge in the all-in-one.
- `012_TRANSPORT_BACKENDS`: `[broker]` keys (`kind`, `nats.urls`, `nats.token`, `hub.address`,
  `hub.serve`, `hub.secret_file`: required in every process when the hub is on TCP, unused on a
  Unix socket), the NATS server version floor (2.2 for no-responders; this plan pins 2.15), the
  10 MiB payload limit (`011_TRANSPORT_BROKER`). The hub's secret authenticates both ends but does
  not encrypt the traffic.
- `013_TRANSPORT_TUNNEL`: `[game.tunnel] listen` and `advertise`. A `tcp:` tunnel runs TLS with a
  single-use token and needs no certificate file: each game process generates its own
  certificate at start and the gate pins it through `tunnel.open`. A `unix:` tunnel, the dev
  stack's, stays plaintext, guarded by who can reach its volume.
- `014_DATA_STORAGE`: `[sdk.database]` and `[dbgate.database]` `url`, one SQLite file per role.
- `022_SERVER_FACADE` and `030_GAME_RUNTIME`: every server's Prometheus `/metrics` endpoint, from
  the bootstrap crate, under `[metrics]` (`enabled`, default true; `metrics.listen`, env
  `OPEN_SHEN__METRICS__LISTEN`, default `0.0.0.0:9464`). The health check stays `--health` over
  the broker for the regional servers; sdk and dispatch are global kinds with no broker ping
  (011, human), so theirs is HTTP `GET /healthz`.
- `016_RESOURCES_READER`: `resources.path`.
- `004_CRYPTO`: `crypto.keys_dir` (default `resources/keys`, 022) and its layout (`server.pem`,
  `client/<id>.pem`, `password.pem`); the committed community set lives there.
- `023_SDK_ACCOUNTS`: `sdk.http.listen`, `sdk.http.trusted_proxies`, `trusted_proxy_count`,
  `trust_cf_connecting_ip` (default off), `sdk.registration`, `[sdk.turnstile] site_key` and
  `secret_file` (required when registration is open), `GET /healthz`.
- `024_SDK_ENDPOINTS`: `sdk.static_dir` (stub overrides, announcement files), `[sdk.geoip]`; the
  lookup calls out to the internet, so the sdk container needs outbound access and the image's
  `ca-certificates`.
- `025_DISPATCH`: `dispatch.http.listen`, `dispatch.http.trusted_proxies` (with
  `trusted_proxy_count` and `trust_cf_connecting_ip`, the same keys as sdk's),
  `dispatch.cur_region_limit_per_minute` (default 30), `dispatch.public_url`,
  `GET /healthz`.
- `026_GATE_SESSION`: `gate.listen` (UDP, default `0.0.0.0:22102`), `gate.advertise_host`,
  `gate.advertise_port`.
- `035_ADMIN`: `admin.listen` (gRPC, default `127.0.0.1:22400`); containers override it to
  `0.0.0.0:22400`, which 035 allows only with `[admin.tls] dir`, so every container sets it to the
  `admin-tls` volume, where the server generates its certificate on first start. `admin.tokens`
  with `token_env`; the CLI's `OPEN_SHEN_ADMIN_ENDPOINT`, `OPEN_SHEN_ADMIN_TOKEN` and
  `OPEN_SHEN_ADMIN_CA`. Its code generation uses `protox`, so the build stage needs no `protoc`.
- `036_MULTI_SERVICES`: multi partitioned by uid, `multi.partitions` and `multi.serve`
  (`OPEN_SHEN__MULTI__PARTITIONS`, `OPEN_SHEN__MULTI__SERVE`); region-wide services run only on
  the process serving partition 0.
- Images, tags checked on Docker Hub 2026-11-16: `rust:1.100-slim-trixie` (build stage; the pinned
  nightly comes from `rust-toolchain.toml`), `debian:trixie-slim` (runtime), `nats:2.15-alpine`,
  `postgres:18-alpine`, `caddy:2.11-alpine`. The files use no `include`, so any Docker
  Compose 2 release reads them.

## Design

### M1 slice

`002_ROADMAP` puts the dev compose and the published image in M1, the deployment and region
files in M6. M1 builds `resources/Dockerfile`, `Dockerfile.dockerignore`,
`open-shen.compose.toml`, `Caddyfile`, `dev-compose.yml`, `src/docker-compose.yml`,
`.github/workflows/image.yml`, `.github/workflows/ci.yml`, and the tests below that read one of
those files.

- Waits for M6: `deploy-compose.yml`, `region-compose.yml`, `nats.conf` (transport has no NATS
  backend yet), the key overrides, `registration-override.yml`, both env examples, and
  `nats_max_payload_matches_the_broker_payload_limit`.
- Waited for their binaries, built since: the dev stack's `multi`, `admin` and `cli` services,
  the image's `/admin-tls` folder and the three admin tests. Any later server that mounts `hub`
  gets its own `*hub` line in `dev-hub-override.yml`, as `admin` has.
- Unblocked, not built yet: sdk's pack mount. sdk now reads `[sdk] pack_path` for the
  `listPriceTier` tiers (024), so the dev stack can mount the pack in sdk with
  `OPEN_SHEN__SDK__PACK_PATH`.
- Left out: `docs/wiki/DEV_SETUP.md` and `docs/wiki/USER_RUNNING.md`, since `002_ROADMAP`'s M1
  line names only the dev compose and the published image.
- The dev game's tunnel is `unix:/run/open-shen/game-1.sock` on the `hub` volume, which the gate
  mounts too. It was chosen while `TunnelEndpoint` took only an IP; 013 now resolves
  `tcp:<host>:<port>` at dial time, so `tcp:game:22301` would also work, inside TLS.
- sdk and dispatch wait for node to be healthy, since both connect to its hub.
- sdk and dispatch trust no proxy in the dev stack (its network's subnet is not pinned), so both
  see Caddy's address as every client's: sdk's `login_failures_per_address` (20) and dispatch's
  `cur_region_limit_per_minute` (30) are shared by every client of one dev stack, so 20 failed
  password logins from one tester lock out password logins for all of them (agent).
- No health check sets `start_interval`: it needs Docker Engine 25 or later, and the files keep
  to what any Compose 2 release reads (Depends on).
- The game's health check has `start_period: 60s`: its ping answers only once the pack is loaded.
- The dockerignore also drops `data/` and `pack/`, the example config's SQLite and pack folders,
  so a pack inside the checkout never enters the build context.
- The `docker compose config -q` step lives in `.github/workflows/ci.yml` (CI gate below) and
  checks `src/docker-compose.yml` and `resources/dev-compose.yml`; `deploy-compose.yml` is still
  empty, which Compose refuses, so it joins the step with the M6 files.

### Files

```
resources/
  Dockerfile                  multi-stage build of every binary into one image
  Dockerfile.dockerignore     BuildKit reads it next to the Dockerfile
  dev-compose.yml             split servers, socket hub, SQLite, one region, built from source
  deploy-compose.yml          global stack: NATS, accounts Postgres, sdk, dispatch, proxy
  region-compose.yml          one region: node, dbgate, game, gate, multi, admin, region Postgres
  open-shen.compose.toml      the config every container mounts (`[resources] path = "/pack"`);
                              env sets the rest
  dev-keys-override.yml       optional, one per stack: mounts private keys at /keys in the
  deploy-keys-override.yml    stack's sdk, dispatch and gates and points keys_dir there
  region-keys-override.yml
  dev-hub-override.yml        optional: the dev hub folder bound from the host, for cargo run
  registration-override.yml   optional: opens registration with the Turnstile secret file
  Caddyfile                   path routing and TLS for the HTTP origin
  nats.conf                   max_payload 10MB, monitoring port, token auth
  region.env.example          per-region variables for region-compose.yml
  deploy.env.example          global variables for deploy-compose.yml
  INDEX.md                    entries for the above
src/docker-compose.yml        the all-in-one binary in one container, built from source
.github/workflows/ci.yml      fmt, clippy, tests and `docker compose config -q` on push and PR
.github/workflows/image.yml   builds resources/Dockerfile and pushes it to ghcr.io on version tags
```

The three existing compose files keep their paths; each gets one job (agent):

- `src/docker-compose.yml`: someone trying it out. All-in-one binary, in-process broker, SQLite
  volume, image built from the checkout.
- `resources/dev-compose.yml`: a developer, every server in its own container. Socket hub in node,
  SQLite volume, image built from the checkout.
- `resources/deploy-compose.yml` plus `resources/region-compose.yml`: an operator. NATS,
  Postgres, the image tag published to GitHub Container Registry.

### The image (`resources/Dockerfile`)

One image holds every binary; each service picks one with `command` (agent). One build serves
every service, BuildKit caches it, and the binaries share most of their dependency tree.

```dockerfile
# syntax=docker/dockerfile:1
FROM rust:1.100-slim-trixie AS build
WORKDIR /src
COPY rust-toolchain.toml .
RUN rustup toolchain install
COPY . .
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/usr/local/cargo/git \
    --mount=type=cache,target=/src/target \
    cargo build --release --locked --workspace --bins \
 && mkdir /out \
 && find target/release -maxdepth 1 -type f -perm -u+x -name 'open-shen*' -exec cp {} /out/ \;

FROM debian:trixie-slim
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates curl \
 && rm -rf /var/lib/apt/lists/* \
 && useradd --uid 10001 --create-home open-shen \
 && mkdir -p /data /run/open-shen /etc/open-shen /admin-tls \
 && chown open-shen /data /run/open-shen /admin-tls
COPY --from=build /out/ /usr/local/bin/
COPY --from=build /src/resources/keys/ /usr/share/open-shen/keys/
USER open-shen
WORKDIR /data
ENV OPEN_SHEN_CONFIG=/etc/open-shen/open-shen.toml \
    OPEN_SHEN__CRYPTO__KEYS_DIR=/usr/share/open-shen/keys
```

- `target/` is a cache mount, so the binaries are copied out in the same `RUN`.
- `rustup toolchain install` with no argument installs what `rust-toolchain.toml` pins; rustup no
  longer installs it on first use (verify the exact behaviour when writing the file).
- `sqlx` is built with `sqlite-bundled` and rustls (`014_DATA_STORAGE`), so the runtime image
  needs no `libsqlite3` or OpenSSL; `ca-certificates` is for NATS or Postgres over TLS, `curl`
  for the sdk and dispatch health checks.
- `crates/open-shen-proto` is a git submodule; the build context must have it checked out
  (`git submodule update --init`), which the wiki says. `.git` itself is not needed.
- No `ENTRYPOINT`; there is no default binary.
- The committed community keys (`resources/keys/`) are copied into the image and are its
  default `crypto.keys_dir`, so the stock patch connects to a stock image with no mount.
- `Dockerfile.dockerignore` excludes `target/`, `.git/`, `.idea/`, `.vscode/`, `docs/`,
  `AGENTS.local.md`, any `*.db`, and a top-level `/keys/` folder, the conventional place for an
  operator's private keys, so those never enter an image. `resources/keys/` stays in the
  context.

### Shared container conventions

| Path in container | Holds | Mounted from |
|---|---|---|
| `/etc/open-shen/open-shen.toml` | `resources/open-shen.compose.toml`, read-only | bind |
| `/pack` | the resource pack, read-only | bind of `${OPEN_SHEN_PACK}`, an absolute path to the folder holding `pack.toml` (required) |
| `/usr/share/open-shen/keys` | the committed community set, the default `keys_dir` | in the image |
| `/keys` | private keys in 004's layout, optional | bind of `${OPEN_SHEN_KEYS}` from the stack's `*-keys-override.yml` |
| `/data` | SQLite files | named volume `data` |
| `/run/open-shen` | `hub.sock` and the game's tunnel `game-1.sock` (dev only) | named volume `hub`, or a bind of `${OPEN_SHEN_HUB_DIR}` from `dev-hub-override.yml` |
| `/run/secrets/hub_secret` | the hub's shared secret, only when the hub is on TCP | Compose secret from `${HUB_SECRET_FILE}` |
| `/run/secrets/turnstile_secret` | sdk's Turnstile secret, only with registration open | Compose secret from `${TURNSTILE_SECRET_FILE}` in `registration-override.yml` |
| `/admin-tls` | the admin server's `cert.pem` and `key.pem`; read-only in `cli` | named volume `admin-tls` |
| `/etc/open-shen/sdk-static` | `sdk.static_dir`: stub overrides, announcement files, optional | bind of `${OPEN_SHEN_SDK_STATIC}` |

Every server service also sets `OPEN_SHEN__SERVER__REGION` (regional ones) and
`OPEN_SHEN__SERVER__ID`, and has:

```yaml
healthcheck:
  test: ["CMD", "open-shen-gate", "--health"]   # its own binary
  interval: 10s
  timeout: 5s
  retries: 3
  start_period: 30s
restart: unless-stopped
stop_grace_period: 100s     # above the game's 60 s save drain and the all-in-one's 90 s budget
```

sdk and dispatch answer no `--health` (no broker ping for global kinds, 011), so their check is
`test: ["CMD", "curl", "-fsS", "http://127.0.0.1:8080/healthz"]`, port 8081 for dispatch.

`docker compose stop` sends SIGTERM, which is the graceful shutdown of `022_SERVER_FACADE`; the
grace period keeps Docker from killing a game server that is still saving players. A split game
server is bounded by 031's `[game.login_save] save_drain_timeout_ms` (60 s); split servers ignore
`[server] shutdown_timeout_ms`, which bounds the all-in-one's whole teardown only (90 s, 022). That
is one budget across its stages (human): `Edge` gets it less `World`'s save drain and a 10 s
margin, so an `Edge` that overruns still leaves `World` its 60 s drain and the steps around it
before SIGKILL. A budget at or below that reserve is refused at startup when a game is planned
(assumed, recommended), so the all-in-one never starts with no time for `Edge`.

Hub secret: whenever a file serves the hub on TCP (`hub.address = "tcp:..."`), every server
container gets the same secret file, since 012 requires it on TCP and a secret on one side only
fails the first connect:

```yaml
secrets:
  hub_secret: { file: "${HUB_SECRET_FILE:?set HUB_SECRET_FILE to a file of at least 32 bytes}" }
x-server: &server
  secrets: [hub_secret]
  environment:
    OPEN_SHEN__BROKER__HUB__SECRET_FILE: /run/secrets/hub_secret
```

The shipped dev stack serves the hub on a Unix socket in a shared volume, which needs no secret,
and the deployment stacks use NATS; the TCP form is for an operator who moves the hub off the
shared volume.

Metrics: every server container serves Prometheus `/metrics` on 9464 (022's default). No file
publishes it; a deployment that scrapes adds its Prometheus to the compose network, or publishes
the port per service, as it needs.

Ports (agent where no plan fixed them):

| Port | Who | Published |
|---|---|---|
| 8080/tcp | HTTP origin: the proxy (compose) or sdk with dispatch merged (all-in-one) | yes |
| 8080/tcp, 8081/tcp | sdk, dispatch inside compose | no |
| 22102/udp | gate KCP; further gates take 22103 and up | yes |
| 22301/tcp | game tunnel listener | no |
| 22400/tcp | admin gRPC over TLS (035's port; `0.0.0.0:22400` inside the container) | `127.0.0.1` only |
| 9464/tcp | each server's `/metrics` (022's `metrics.listen`, `OPEN_SHEN__METRICS__LISTEN`) | no; scraped on the compose network or published as the deployment needs |
| 4222/tcp, 8222/tcp | NATS client, NATS monitoring | no |
| 5432/tcp | Postgres | no |

### All-in-one (`src/docker-compose.yml`)

```yaml
name: open-shen-solo
services:
  open-shen:
    build: { context: .., dockerfile: resources/Dockerfile }
    image: open-shen:local
    command: ["open-shen"]
    ports: ["8080:8080", "22102:22102/udp"]
    volumes:
      - ../resources/open-shen.example.toml:/etc/open-shen/open-shen.toml:ro
      - ${OPEN_SHEN_PACK:?set OPEN_SHEN_PACK to the absolute path of the pack folder holding pack.toml}:/pack:ro
      - data:/data
    environment:
      OPEN_SHEN__RESOURCES__PATH: /pack
      OPEN_SHEN__GATE__ADVERTISE_HOST: ${PUBLIC_IP:-127.0.0.1}
      OPEN_SHEN__SDK__DATABASE__URL: sqlite:///data/accounts.db
      OPEN_SHEN__DBGATE__DATABASE__URL: sqlite:///data/region-dev.db
    stop_grace_period: 100s
volumes: { data: {} }
```

No health check: the all-in-one runs on the in-process broker, which a second process cannot
reach, so `--health` does not apply (agent).

### Development (`resources/dev-compose.yml`)

One region named `dev`, every server in its own container, the socket hub hosted by node on a
shared volume, SQLite on another.

```yaml
name: open-shen-dev
x-server: &server
  build: { context: .., dockerfile: resources/Dockerfile }
  image: open-shen:dev
  restart: unless-stopped
  stop_grace_period: 100s
  volumes: &volumes
    - ./open-shen.compose.toml:/etc/open-shen/open-shen.toml:ro
    - hub:/run/open-shen
    - data:/data
  environment: &env
    OPEN_SHEN__BROKER__KIND: hub
    OPEN_SHEN__BROKER__HUB__ADDRESS: unix:/run/open-shen/hub.sock
    OPEN_SHEN__SERVER__REGION: dev
    OPEN_SHEN__SERVER__ID: "1"
    RUST_LOG: ${RUST_LOG:-info}
  depends_on: &after-node
    node: { condition: service_healthy }

services:
  node:
    <<: *server
    command: ["open-shen-node"]
    environment: { <<: *env, OPEN_SHEN__BROKER__HUB__SERVE: "true" }
    depends_on: {}
    healthcheck: { test: ["CMD", "open-shen-node", "--health"], interval: 5s, retries: 10 }
  sdk:
    <<: *server
    command: ["open-shen-sdk"]
    volumes:                          # the three shared mounts again, plus the pack (wish pages)
      - ./open-shen.compose.toml:/etc/open-shen/open-shen.toml:ro
      - hub:/run/open-shen
      - data:/data
      - ${OPEN_SHEN_PACK:?set OPEN_SHEN_PACK to the absolute path of the pack folder holding pack.toml}:/pack:ro
    environment:
      <<: *env
      OPEN_SHEN__SDK__AUTO_CREATE: "true"
      OPEN_SHEN__SDK__PACK_PATH: /pack
    healthcheck: { test: ["CMD", "curl", "-fsS", "http://127.0.0.1:8080/healthz"] }
  # dbgate and multi: the same four lines with their own binary and `--health`;
  # dispatch: its binary and curl on http://127.0.0.1:8081/healthz
  game:
    <<: *server
    command: ["open-shen-game"]
    volumes:                          # the three shared mounts again, plus the pack
      - ./open-shen.compose.toml:/etc/open-shen/open-shen.toml:ro
      - hub:/run/open-shen
      - data:/data
      - ${OPEN_SHEN_PACK:?set OPEN_SHEN_PACK to the absolute path of the pack folder holding pack.toml}:/pack:ro
    environment:
      <<: *env
      OPEN_SHEN__RESOURCES__PATH: /pack
      OPEN_SHEN__GAME__TUNNEL__LISTEN: unix:/run/open-shen/game-1.sock
    depends_on: { <<: *after-node, dbgate: { condition: service_healthy } }
  gate:
    <<: *server
    command: ["open-shen-gate"]
    ports: ["22102:22102/udp"]
    environment: { <<: *env, OPEN_SHEN__GATE__ADVERTISE_HOST: "${PUBLIC_IP:-127.0.0.1}" }
    depends_on: { <<: *after-node, game: { condition: service_healthy } }
  admin:
    <<: *server
    command: ["open-shen-admin"]
    ports: ["127.0.0.1:22400:22400"]
    volumes:                          # config and hub, plus the TLS folder; no `data`
      - ./open-shen.compose.toml:/etc/open-shen/open-shen.toml:ro
      - hub:/run/open-shen
      - admin-tls:/admin-tls
    environment:
      <<: *env
      OPEN_SHEN__ADMIN__LISTEN: "0.0.0.0:22400"
      OPEN_SHEN__ADMIN__TLS__DIR: /admin-tls
      OPEN_SHEN__ADMIN__TOKENS: '[{ name = "ops", token_env = "ADMIN_TOKEN", permissions = "*" }]'
      ADMIN_TOKEN: ${ADMIN_TOKEN:-open-shen-dev-admin-token-0123456789}
  cli:                                # docker compose run --rm cli <args>
    image: open-shen:dev
    entrypoint: ["open-shen-cli"]
    profiles: ["tools"]               # never started by `up`
    volumes: ["admin-tls:/admin-tls:ro"]
    environment:
      OPEN_SHEN_ADMIN_ENDPOINT: https://admin:22400
      OPEN_SHEN_ADMIN_CA: /admin-tls/cert.pem
      OPEN_SHEN_ADMIN_TOKEN: ${ADMIN_TOKEN:-open-shen-dev-admin-token-0123456789}
    depends_on: { admin: { condition: service_healthy } }   # cert.pem exists once it is healthy
  proxy:
    image: caddy:2.11-alpine
    ports: ["8080:80"]
    volumes: ["./Caddyfile:/etc/caddy/Caddyfile:ro"]
    environment: { SITE_ADDRESS: ":80" }
    depends_on: [sdk, dispatch]
volumes: { hub: {}, data: {}, admin-tls: {} }
```

Notes for the file's author:

- YAML merge keys merge mappings, not sequences, so the game service lists the shared volumes
  again instead of extending `*volumes`.
- Every server service also gets the health check of the conventions section with its binary;
  sdk and dispatch probe `/healthz` with `curl` instead.
- `/run/open-shen` must be writable by uid 10001 in every container; the image creates it owned
  by `open-shen`, and a fresh named volume copies that ownership.
- The hub is on a Unix socket, so no service sets `hub.secret_file` (012: optional on a socket).
- `PUBLIC_IP` must be an IP literal, since `gate.advertise_host` is an `IpAddr` and a name stops
  the gate at load; a host name goes in `OPEN_SHEN__GATE__ADVERTISE_DOMAIN` (026).
- sdk and dbgate share the `data` volume but different files (`/data/accounts.db`,
  `/data/region-dev.db`), one SQLite file per role (`014_DATA_STORAGE`).
- Each admin service declares one token through `OPEN_SHEN__ADMIN__TOKENS`, `name = "ops"`,
  `token_env = "ADMIN_TOKEN"`, `permissions = "*"`, rather than `open-shen.compose.toml`, which
  every server of every stack mounts (agent); the dev value of `ADMIN_TOKEN` is a default for a
  local machine only, and the deployment files require it.
- The admin certificate is generated on the first `up` with the names `localhost` and `admin`
  (035's defaults), so the `cli` container reaches `https://admin:22400` and a CLI on the host
  reaches `https://localhost:22400` after `docker compose cp admin:/admin-tls/cert.pem .`.
- Registration stays closed in dev (no Turnstile keys needed); to try the page, add
  `registration-override.yml` with Cloudflare's published test keys, the secret written to a file.
- `dev-hub-override.yml` (human: a bind-mounted hub folder) replaces the `hub` volume on every
  server with a bind of `${OPEN_SHEN_HUB_DIR}` and runs them as `10001:${OPEN_SHEN_GID}`, the
  developer's group: the hub and tunnel sockets are mode 0660 (012, 013), so a shared group is
  what lets a `cargo run` process and the containers open each other's sockets, while uid 10001
  keeps the `data` volume writable. The folder must be group-writable (`chmod 770`) and
  persistent (`DEV_SETUP.md` suggests `${XDG_STATE_HOME:-$HOME/.local/state}/open-shen-hub`): the
  bind sets `create_host_path: false`, so after a reboot a missing folder stops the stack instead
  of coming back owned by root. A host game listens on the host path and advertises
  `unix:/run/open-shen/game-1.sock`, the gate container's view of it; sdk, dispatch and the gate
  cannot run from the host this way (agent). Every server that mounts `hub` takes a `*hub` line,
  `admin` included. Rootful Docker on Linux only: rootless Docker and
  Podman remap the ids, and Docker Desktop does not pass the sockets through its VM.

### Deployment, global stack (`resources/deploy-compose.yml`)

```yaml
name: open-shen
networks:
  open-shen:                            # the regions join it from their own projects
    name: open-shen
    ipam: { config: [{ subnet: "${OPEN_SHEN_SUBNET:-172.30.0.0/16}" }] }
x-server: &server
  image: ${OPEN_SHEN_IMAGE:?set OPEN_SHEN_IMAGE, e.g. ghcr.io/<owner>/open-shen:0.1.0}
  restart: unless-stopped
  stop_grace_period: 100s
  networks: [open-shen]
  volumes:
    - ./open-shen.compose.toml:/etc/open-shen/open-shen.toml:ro
  environment: &env
    OPEN_SHEN__BROKER__KIND: nats
    OPEN_SHEN__BROKER__NATS__URLS: '["nats://nats:4222"]'
    OPEN_SHEN__BROKER__NATS__TOKEN: ${NATS_TOKEN:?set NATS_TOKEN}
    OPEN_SHEN__SERVER__ID: "1"
services:
  nats:
    image: nats:2.15-alpine
    command: ["-c", "/etc/nats/nats.conf"]
    environment: { NATS_TOKEN: "${NATS_TOKEN}" }
    volumes: ["./nats.conf:/etc/nats/nats.conf:ro"]
    networks: [open-shen]
    healthcheck: { test: ["CMD", "wget", "-qO-", "http://127.0.0.1:8222/healthz"], interval: 5s }
  accounts-db:
    image: postgres:18-alpine
    environment: { POSTGRES_DB: accounts, POSTGRES_USER: open_shen,
                   POSTGRES_PASSWORD: "${ACCOUNTS_DB_PASSWORD:?set ACCOUNTS_DB_PASSWORD}" }
    volumes: ["accounts-pg:/var/lib/postgresql"]   # postgres 18 mounts the parent of its PGDATA
    healthcheck: { test: ["CMD", "pg_isready", "-U", "open_shen", "-d", "accounts"], interval: 5s }
  sdk:
    <<: *server
    command: ["open-shen-sdk"]
    environment:
      <<: *env
      OPEN_SHEN__SDK__DATABASE__URL: >-
        postgres://open_shen:${ACCOUNTS_DB_PASSWORD}@accounts-db/accounts
      OPEN_SHEN__SDK__HTTP__TRUSTED_PROXIES: '["${OPEN_SHEN_SUBNET:-172.30.0.0/16}"]'
    depends_on:
      nats: { condition: service_healthy }
      accounts-db: { condition: service_healthy }
    healthcheck: { test: ["CMD", "curl", "-fsS", "http://127.0.0.1:8080/healthz"] }
  dispatch:
    <<: *server
    command: ["open-shen-dispatch"]
    environment:
      <<: *env
      OPEN_SHEN__DISPATCH__HTTP__TRUSTED_PROXIES: '["${OPEN_SHEN_SUBNET:-172.30.0.0/16}"]'
    depends_on: { nats: { condition: service_healthy } }
    healthcheck: { test: ["CMD", "curl", "-fsS", "http://127.0.0.1:8081/healthz"] }
  proxy:
    image: caddy:2.11-alpine
    ports: ["80:80", "443:443"]
    environment: { SITE_ADDRESS: "${PUBLIC_DOMAIN:-:80}" }
    volumes: ["./Caddyfile:/etc/caddy/Caddyfile:ro", "caddy-data:/data"]
    networks: [open-shen]
    depends_on: [sdk, dispatch]
volumes: { accounts-pg: {}, caddy-data: {} }
```

- `accounts-db` sits on the shared network because sdk does; the region stacks never use its name.
- sdk trusts the whole `open-shen` network as its proxy (`trusted_proxy_count` 1, Caddy's hop):
  sdk publishes no port, so only containers on that network reach it, Caddy among them. A
  network clash on the host is fixed by setting `OPEN_SHEN_SUBNET`.
- Registration stays closed unless `registration-override.yml` is added (below); sdk refuses to
  start open without a Turnstile secret file (023), so an open page is never unguarded.
- The wish pages read the pack (024's optional `pack_path`): the operator adds
  `- ${OPEN_SHEN_PACK}:/pack:ro` to sdk's volumes and sets `OPEN_SHEN__SDK__PACK_PATH=/pack`.
  Without it the history lists item ids and the details page says it is unavailable.
- An operator who overrides stub bodies or serves announcements adds
  `- ${OPEN_SHEN_SDK_STATIC}:/etc/open-shen/sdk-static:ro` to sdk's volumes and sets
  `OPEN_SHEN__SDK__STATIC_DIR=/etc/open-shen/sdk-static` (a wiki recipe, not a separate file).
- sdk needs outbound internet for the GeoIP lookup and Turnstile; without it both fall back
  (country `sdk.country`, registration refused), and logins keep working.
- Regions are declared by two required variables of `deploy.env` (agent): `REGIONS`, a TOML
  list set as `OPEN_SHEN__SDK__REGIONS`, and `DISPATCH_REGIONS`, a TOML inline table set as
  `OPEN_SHEN__DISPATCH__REGIONS`, which replaces the shared config's `[dispatch.regions]` whole,
  so the dev stack's `dev` region is not listed. A region not declared there is ignored by
  dispatch even when its node lists gates.

`resources/nats.conf`:

```
port: 4222
http_port: 8222
max_payload: 10MB
authorization { token: $NATS_TOKEN }
```

`resources/Caddyfile`:

```
{
    servers {
        # Caddy 2.11 drops request headers holding an underscore unless they are listed here.
        expected_underscore_headers x-rpc-device_id
    }
}

{$SITE_ADDRESS} {
    request_header -CF-Connecting-IP
    @dispatch path /query_region_list /query_cur_region /query_cur_region/* /query_security_file
    reverse_proxy @dispatch dispatch:8081
    reverse_proxy sdk:8080
}
```

With `PUBLIC_DOMAIN` set to a name, Caddy obtains a certificate and serves HTTPS on 443; with the
default `:80` it serves plain HTTP. Caddy replaces `X-Forwarded-For`, `-Proto` and `-Host` from an
untrusted client, and sdk and dispatch believe them only because the compose config tells them to
(`trusted_proxies` in both `[sdk.http]` and `[dispatch.http]`). Caddy also strips `CF-Connecting-IP`
(human), so a client cannot name its own address even if sdk's `trust_cf_connecting_ip` is on.
Behind Cloudflare, the operator drops that line, limits Caddy to Cloudflare's ranges and sets
`OPEN_SHEN__SDK__HTTP__TRUST_CF_CONNECTING_IP=true` (023) and
`OPEN_SHEN__DISPATCH__HTTP__TRUST_CF_CONNECTING_IP=true` (025): without the second, dispatch sees
a Cloudflare edge as the client, so its per-address `query_cur_region` limit lumps players
together and a stop window's `allow_ips` never matches.

### Deployment, one region (`resources/region-compose.yml`)

Run once per region, each as its own Compose project:

```sh
docker compose -f resources/deploy-compose.yml --env-file resources/deploy.env up -d
docker compose -p open-shen-eu -f resources/region-compose.yml --env-file resources/eu.env up -d
docker compose -p open-shen-na -f resources/region-compose.yml --env-file resources/na.env up -d
```

```yaml
name: open-shen-${REGION:?set REGION}           # a run without -p still gets its own project
networks:
  open-shen: { external: true, name: open-shen }
  region: {}                                   # this project's own
x-server: &server
  image: ${OPEN_SHEN_IMAGE:?set OPEN_SHEN_IMAGE}
  restart: unless-stopped
  stop_grace_period: 100s
  networks: [open-shen, region]
  environment: &env
    OPEN_SHEN__BROKER__KIND: nats
    OPEN_SHEN__BROKER__NATS__URLS: '["${NATS_URL:-nats://nats:4222}"]'
    OPEN_SHEN__BROKER__NATS__TOKEN: ${NATS_TOKEN:?set NATS_TOKEN}
    OPEN_SHEN__SERVER__REGION: ${REGION:?set REGION}
    OPEN_SHEN__DBGATE__DATABASE__URL: postgres://open_shen:${REGION_DB_PASSWORD}@db/region
services:
  db:      postgres:18-alpine on network `region` only, POSTGRES_DB region, volume region-pg
  node:    open-shen-node,   id 1
  dbgate:  open-shen-dbgate, id 1, after db and node healthy
  game-1:  open-shen-game,   id 1, /pack mounted,
           OPEN_SHEN__GAME__TUNNEL__LISTEN: tcp:0.0.0.0:22301,
           OPEN_SHEN__GAME__TUNNEL__ADVERTISE: tcp:${REGION}-game-1:22301,
           networks: { region: { aliases: ["${REGION}-game-1"] }, open-shen: {} }
  gate-1:  open-shen-gate,   id 1, ports "${GATE_1_PORT:-22102}:22102/udp",
           OPEN_SHEN__GATE__ADVERTISE_HOST: ${PUBLIC_IP},
           OPEN_SHEN__GATE__ADVERTISE_PORT: ${GATE_1_PORT:-22102}
  multi:   open-shen-multi,  id 1 (the region's first uid partition, 036)
  admin:   open-shen-admin,  id 1, ports "127.0.0.1:${ADMIN_PORT:-22400}:22400",
           OPEN_SHEN__ADMIN__LISTEN: 0.0.0.0:22400, OPEN_SHEN__ADMIN__TLS__DIR: /admin-tls,
           OPEN_SHEN__ADMIN__TOKENS: the dev stack's `ops` token,
           ADMIN_TOKEN: ${ADMIN_TOKEN:?set ADMIN_TOKEN}, volume admin-tls:/admin-tls
  cli:     entrypoint open-shen-cli, profiles ["tools"], network region only,
           admin-tls:/admin-tls:ro, OPEN_SHEN_ADMIN_ENDPOINT https://admin:22400,
           OPEN_SHEN_ADMIN_CA /admin-tls/cert.pem, OPEN_SHEN_ADMIN_TOKEN ${ADMIN_TOKEN},
           after admin healthy
volumes: { region-pg: {}, admin-tls: {} }
```

- Service names repeat in every region project; on the shared `open-shen` network that makes a
  bare name like `game-1` ambiguous across regions. Nothing addresses another server by name
  except the gate dialing the game's advertised tunnel endpoint and dbgate reaching `db`, so the
  advertised name carries the region prefix and `db` stays off the shared network (agent).
- Scaling a region is copying `game-1` and `gate-1` blocks to `game-2`, `gate-2` with the next
  `OPEN_SHEN__SERVER__ID` and gate port. `deploy.replicas` is not used: every replica needs its
  own `ServerId` (`011_TRANSPORT_BROKER`) and every gate its own published UDP
  port, which replicas cannot give (agent).
- One `node` per region (`028_NODE`). multi is partitioned by uid (`036_MULTI_SERVICES`): the
  file ships one partition. A second is a `multi-2` block with the next `OPEN_SHEN__SERVER__ID`;
  both multi services then set `OPEN_SHEN__MULTI__PARTITIONS: "2"`, `multi` sets
  `OPEN_SHEN__MULTI__SERVE: "[0]"` and `multi-2` sets `OPEN_SHEN__MULTI__SERVE: "[1]"`. The
  region-wide services run only on `multi`, the process serving partition 0, which keeps
  `activity`, `blueprint`, `mp` and `match` in its `multi.services`.
- `admin` and `cli` are both called by their bare names inside the region project; `cli` stays
  on the `region` network only, so `admin` always resolves to this region's admin server, and
  the certificate's `admin` name matches it.
- Several hosts: each region project runs where its players are and sets `NATS_URL` to the global
  NATS, which then must be published with TLS; that is a wiki section, not a compose file.

### Private keys (`resources/*-keys-override.yml`)

The image's committed set is what the stock patch expects; it also fetches the server's public
keys from sdk at start (024, 077), so a private set works with the same patch. sdk, dispatch and
gate are the servers that read keys (004). Compose refuses an override that names a service its
base file lacks, so there is one override per stack (human): `dev-keys-override.yml` (sdk,
dispatch, gate), `deploy-keys-override.yml` (sdk, dispatch) and `region-keys-override.yml`
(`gate-1`). An operator adds the stack's file to every command on that project (`-f
deploy-compose.yml -f deploy-keys-override.yml`):

```yaml
x-keys: &keys
  volumes: ["${OPEN_SHEN_KEYS:?set OPEN_SHEN_KEYS to the absolute path of the private key folder}:/keys:ro"]
  environment: { OPEN_SHEN__CRYPTO__KEYS_DIR: /keys }
services:
  sdk: *keys
  dispatch: *keys
```

Compose merges these into the base services (volumes append, environment overrides). A gate
copied into a region (`gate-2`) needs its own line in `region-keys-override.yml`. The all-in-one
(`src/docker-compose.yml`) has no override; its single service takes the same two lines by hand.

### Open registration (`resources/registration-override.yml`)

Registration needs Turnstile, and 023 reads its secret only from a file, never from config or the
environment. An operator who opens the page adds this file (`-f deploy-compose.yml -f
registration-override.yml`, or with `dev-compose.yml`):

```yaml
secrets:
  turnstile_secret: { file: "${TURNSTILE_SECRET_FILE:?set TURNSTILE_SECRET_FILE}" }
services:
  sdk:
    secrets: [turnstile_secret]
    environment:
      OPEN_SHEN__SDK__REGISTRATION: open
      OPEN_SHEN__SDK__TURNSTILE__SITE_KEY: ${TURNSTILE_SITE_KEY:?set TURNSTILE_SITE_KEY}
      OPEN_SHEN__SDK__TURNSTILE__SECRET_FILE: /run/secrets/turnstile_secret
```

### Published image (`.github/workflows/image.yml`)

The deployment files run `${OPEN_SHEN_IMAGE}`, which a CI job publishes to GitHub Container
Registry as `ghcr.io/<owner>/open-shen`, `<owner>` being the repository owner in lowercase.

```yaml
name: image
on:
  push:
    tags: ["v*.*.*"]
permissions: { contents: read, packages: write }
jobs:
  image:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@<sha>            # with: submodules recursive, token below
      - uses: docker/setup-buildx-action@<sha>
      - uses: docker/login-action@<sha>         # ghcr.io, github.actor, secrets.GITHUB_TOKEN
      - id: meta
        uses: docker/metadata-action@<sha>      # images: ghcr.io/${{ github.repository_owner }}/open-shen
        with:
          tags: |
            type=semver,pattern={{version}}
            type=semver,pattern={{major}}.{{minor}}
      - uses: docker/build-push-action@<sha>
        with:
          context: .
          file: resources/Dockerfile
          platforms: linux/amd64
          push: true
          tags: ${{ steps.meta.outputs.tags }}
          labels: ${{ steps.meta.outputs.labels }}
          cache-from: type=gha
          cache-to: type=gha,mode=max
```

- A tag `v0.1.0` publishes `0.1.0`, `0.1` and `latest` (metadata-action's default for semver
  tags); nothing is pushed for branches or pull requests.
- Each action is pinned by commit SHA, looked up when the file is written; `<sha>` above is a
  placeholder, not a version.
- `submodules: recursive` checks out `crates/open-shen-proto`, which the build needs (Image
  section). `GITHUB_TOKEN` reads only this repository, so while the protocol repository is
  private the checkout takes `token: ${{ secrets.PROTOCOL_REPO_TOKEN || github.token }}`: a
  repository secret `PROTOCOL_REPO_TOKEN` that can read both, or the default token once it is
  public.
- `GITHUB_TOKEN` with `packages: write` is enough for the repository's own package; the package's
  visibility (public or private) is set once on GitHub after the first push.
- `linux/amd64` only (agent): the dev hosts and the 7.2 client's platform are x86-64, and an
  arm64 build under emulation would multiply the build time.

### CI gate (`.github/workflows/ci.yml`)

Runs on every branch push and every pull request (human, the recommended option), with
`permissions: contents: read` and two jobs:

- `rust`: `actions/checkout` with `submodules: recursive` and the same
  `secrets.PROTOCOL_REPO_TOKEN || github.token` token as `image.yml`, `rustup toolchain install`
  (no argument, so it installs what `rust-toolchain.toml` pins), `Swatinem/rust-cache`, then
  `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and
  `cargo test --workspace`, the gate `rust.md` gives.
- `compose`: a plain checkout, then `docker compose -f <file> config -q` on
  `src/docker-compose.yml`, `resources/dev-compose.yml`, `resources/deploy-compose.yml`,
  `resources/region-compose.yml` and `deploy-compose.yml` with `registration-override.yml`, with
  dummy values for every required variable; `config` only interpolates them.

- Each action is pinned by commit SHA with its version in a comment above the `uses`, as in
  `image.yml`: checkout v7.0.1, rust-cache v2.9.3.
- `CARGO_PROFILE_DEV_DEBUG=line-tables-only` keeps `target/` within the runner's disk and the
  Actions cache limit (agent).
- The submodule URL in `.gitmodules` is relative (`../Open-Shen-Protocol.git`), so on GitHub it
  resolves to `Open-Shen-Protocol` under the same owner. That repository must exist there, and
  while it is private the `PROTOCOL_REPO_TOKEN` secret must be able to read it. Pull requests
  from forks get no secrets, so their `rust` job cannot fetch a private submodule.
- The GitHub protocol repository must also hold every commit a pushed open-shen commit pins:
  push its `main` there, and mirror each protocol push there before pushing the pointer bump.
  Otherwise the `rust` checkout fails on an unknown ref even with a working token.

### Topology

```
one region (dev or deploy)            several regions (deploy)

        proxy :8080/:443                      proxy
        /         \                          /     \
     sdk        dispatch                  sdk    dispatch        global project
        \         /                          \     /
   hub in node | NATS          ============ NATS ============== shared network
     /   |    |    \   \               /                  \
  gate game dbgate multi admin     region "eu" project   region "na" project
   :22102/udp    |                 node dbgate game-n     node dbgate game-n
                SQLite | Postgres  gate-n multi admin db  gate-n multi admin db
```

### Wiki outlines

`docs/wiki/DEV_SETUP.md` (contributors):

1. Prerequisites: rustup (`rustup toolchain install` installs the nightly `rust-toolchain.toml`
   pins; rustup's auto-install on first use is deprecated), git with submodules
   (`git clone --recurse-submodules`), Docker with Compose 2 (optional), bun (only for
   the protocol scripts of `008_PROTO_REPO`).
2. Building and the CI gate: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets
   -- -D warnings`, `cargo test --workspace`; the optional `OPEN_SHEN_TEST_NATS_URL` and
   `OPEN_SHEN_TEST_POSTGRES_URL` suites.
3. A resource pack: where to get a built pack (`018_RESOURCE_PACK`), `resources.path`.
4. Keys: the committed community set under `resources/keys/` works with the stock patch and is
   the default `crypto.keys_dir`; to use private keys, point `crypto.keys_dir` at a folder in the
   same layout (004) kept out of the repository. The patch fetches the public halves from sdk at
   start, so it needs no rebuild.
5. Running: the all-in-one with `cargo run -p open-shen --bin open-shen -- --config
   resources/open-shen.example.toml`; or, from the repository root, `export
   OPEN_SHEN_PACK=$PWD/pack/7.2` and `docker compose -f resources/dev-compose.yml up --build`.
6. Running one server from `cargo run` against the dev compose hub: the stack started with
   `dev-hub-override.yml`, `OPEN_SHEN_HUB_DIR` and `OPEN_SHEN_GID`, the container stopped, the
   host process on `OPEN_SHEN__BROKER__HUB__ADDRESS=unix:$OPEN_SHEN_HUB_DIR/hub.sock` with its
   container paths overridden, for debugging one server in a split setup.
7. Connecting the 7.2 client: point the patched client at `http://127.0.0.1:8080`; `RUST_LOG`
   recipes for login problems.
8. Where to read next: `AGENTS.md`, `docs/agents/`.

`docs/wiki/USER_RUNNING.md` (operators):

1. Choosing a mode: the all-in-one, `src/docker-compose.yml`, or the deployment stack (the table
   under Files above).
2. Host requirements and the ports to open (the ports table), UDP for gates in particular.
3. Configuration: one TOML file, `OPEN_SHEN__SECTION__KEY` overrides, quoting numeric strings,
   secrets through environment variables only.
4. Keys and the patched client: the image carries the community set; each stack's
   `*-keys-override.yml` mounts a private set.
5. Accounts: `sdk.auto_create`, the registration page and its Turnstile keys, creating the first
   administrator with the admin CLI (`docker compose run --rm cli account create ...`), permission
   sets with `-` denials, the grant guard.
6. Deploying: the published image (`ghcr.io/<owner>/open-shen:<version>`), `deploy.env`, one
   `region.env` per region, the two commands, TLS with `PUBLIC_DOMAIN`, the admin TLS volume and
   fetching its `cert.pem` for a CLI outside the stack. Server-to-server security: hub traffic is
   authenticated by the shared secret but not encrypted, so across untrusted networks use NATS
   with TLS; a hub on TCP needs the secret file mounted in every container. The gate-to-game
   tunnel runs TLS with no certificate files to manage: each game process generates its own
   certificate, pinned by the gate through `tunnel.open`.
7. Adding a region; adding a game or gate to a region.
8. Operating: health states, logs (`docker compose logs`, JSON format), metrics (`/metrics` on
   9464 of every container, scraped on the compose network or published as needed), updating (pull, then restart
   regions before the global stack; mixed builds interoperate, so one region at a time is fine),
   backups (`pg_dump` for Postgres, copying the SQLite files while stopped), maintenance windows
   (`025_DISPATCH`: a default in config, switched at runtime with `cli maintenance set` and
   `clear`), the audit log (`cli audit list`), stub overrides and announcements in
   `sdk.static_dir`.
9. Troubleshooting: the client stuck on the region list, on the door screen, after the door
   screen; what each one means.

## Persistence

Volumes only: `data` (SQLite), `accounts-pg` (global Postgres), `region-pg` (one per region
project), `hub` (dev socket), `caddy-data` (certificates), `admin-tls` (the admin server's
generated certificate and key, one per dev stack and per region project). Schemas are `014_DATA_STORAGE`'s.

## Events and intents

None.

## Packets

None.

## Data

Mounts the resource pack at `/pack`, read-only, for the game containers and for sdk (024's
`pack_path`, the wish pages' names); contents are `018_RESOURCE_PACK`'s.

## Tests

No compose file runs under `cargo test`, but values that must agree across files are pinned by
tests in `src/open-shen/tests/deploy_files.rs` (`rust.md`: pin cross-file constants):

- `compose_files_publish_the_default_gate_port` (the `22102` of 026's default appears in every
  compose file)
- `the_caddyfile_routes_every_dispatch_path` (each route of `025_DISPATCH`'s HTTP table appears)
- `every_regional_server_health_check_runs_its_own_binary`
- `sdk_and_dispatch_health_checks_probe_healthz` (curl on each one's listen port)
- `the_caddyfile_strips_cf_connecting_ip`
- `stop_grace_period_exceeds_the_shutdown_bounds` (above the split game's
  `[game.login_save] save_drain_timeout_ms`, 60 s, and the all-in-one's
  `[server] shutdown_timeout_ms`, 90 s)
- `nats_max_payload_matches_the_broker_payload_limit` (10 MiB, `012_TRANSPORT_BACKENDS`)
- `the_dockerignore_keeps_the_committed_keys_and_excludes_databases`
- `compose_files_publish_the_default_admin_port` (035's `22400`)
- `every_containerised_admin_sets_a_tls_dir` (035 refuses a non-loopback listen without one)
- `admin_and_cli_share_the_admin_tls_volume`
- `the_image_workflow_builds_resources_dockerfile_on_version_tags`

M1 builds all but the NATS test and the three admin tests (M1 slice above). With no YAML parser
in the workspace, the tests read each compose service as the lines under its name, so each
service writes its own health check `test:` line; only the timings merge from the `x-health`
anchor (agent).

CI step (a task below, not a Rust test, in `ci.yml`): `docker compose -f <file> config -q` for
every compose file that has content, with dummy values for the required variables, so a YAML or
interpolation error fails CI.

In-game checks, recorded on `resources/INDEX.md` under the file named (`src/INDEX.md` for
`src/docker-compose.yml`):

- [ ] **In-game:** (`src/docker-compose.yml`) from the repository root,
  `OPEN_SHEN_PACK=$PWD/pack/7.2 docker compose -f src/docker-compose.yml up --build`, point the
  patched client at `http://127.0.0.1:8080`, log in; the avatar spawns.
- [ ] **In-game:** (`dev-compose.yml`) from the repository root, `export
  OPEN_SHEN_PACK=$PWD/pack/7.2`, then `docker compose -f resources/dev-compose.yml up --build`,
  wait until every service is healthy in `docker compose -f resources/dev-compose.yml ps`, log in;
  the avatar spawns. Then `docker compose -f resources/dev-compose.yml restart node` while in the
  world; walking continues and a second client can still log in afterwards.
- [ ] **In-game:** (`deploy-compose.yml`, `region-compose.yml`) bring up the global stack, with
  `registration-override.yml` and Cloudflare's always-pass Turnstile test keys, and one region on
  NATS and Postgres, register an account and log in; the avatar spawns. `docker compose down` the
  region, then the global stack (each command with its project's `-p`, `-f` and `--env-file`),
  and up again global first; the same account logs in to the same position.
- [ ] **In-game:** (`region-compose.yml`) add a second region project; the client's region list
  shows both, and a login to each reaches a gate of that region (gate logs).
- [ ] **In-game:** (`region-compose.yml`) `docker compose stop game-1`, with the region's `-p`,
  `-f` and `--env-file`, while logged in; the container stops within 100 s and the game log shows
  the players saved before exit.
- [ ] **In-game:** (`deploy-compose.yml`) with `PUBLIC_DOMAIN` set on a host with DNS, the
  patched client pointed at `https://<domain>` logs in.
- [ ] **In-game:** (`dev-compose.yml`) with `OPEN_SHEN_PACK` exported as above, `docker compose -f
  resources/dev-compose.yml run --rm cli account create tester` with a password on stdin, then
  log in with it; the avatar spawns, which proves the CLI reached admin over TLS with the
  generated certificate.
- [ ] **In-game:** (`dev-keys-override.yml`) with a private key set exported as `OPEN_SHEN_KEYS`,
  the dev stack with this override; the stock patch logs in and the avatar spawns.
- [ ] **In-game:** (`deploy-keys-override.yml`, `region-keys-override.yml`) the same with the
  global stack and one region, each with its key override.
- [ ] **In-game:** (`dev-hub-override.yml`) the dev stack with this override, the game container
  stopped and `open-shen-game` run from `cargo run` as `DEV_SETUP.md` gives it; log in, the
  avatar spawns and the host game's log shows the player.
- [ ] **In-game:** (`image.yml`) push a `v0.0.1-test`-style tag on a fork, then run
  `deploy-compose.yml` and `region-compose.yml` with `OPEN_SHEN_IMAGE` set to the published tag;
  login works with no local build.

## References

- Starlight: `Source/Starlight/Program.cs` (one all-in-one host), `Source/Starlight/Config.cs`
  (no default config written inside a container), `Libraries/Starlight.Common/Constants.cs`
  (`Env.IsContainerized`).
- AstaPS: `Dockerfile` and `docker-compose.yaml` (one game server image, data and keys mounted).
- Grasscutter: `src/main/java/emu/grasscutter/Grasscutter.java` (dispatch and game run modes, the
  split this plan does with separate containers).
- hk4e-sources (under `data/jenkins/jenkins_hk4e/workspace/hk4e_3.4_dev/`): `dispatch/src/main.cpp`
  and the other `*/src/main.cpp` (one binary per server process, the deployment unit this plan
  maps onto containers).

## Tasks

- [x] `resources/Dockerfile` and `Dockerfile.dockerignore`; build once locally and note the image
  size in progress notes.
- [x] `resources/open-shen.compose.toml`, `nats.conf`, `Caddyfile`, `deploy.env.example`,
  `region.env.example`, the three key overrides, `dev-hub-override.yml`,
  `registration-override.yml`. Built: every file is in `resources/`.
- [x] `src/open-shen/tests/deploy_files.rs` with the tests above, failing against empty files.
- [x] `src/docker-compose.yml`, then `resources/dev-compose.yml`, until the tests pass and
  `docker compose config -q` is clean.
- [x] `resources/deploy-compose.yml` and `resources/region-compose.yml`, each added to the
  `compose` job in `ci.yml` with the dummy variables and overrides it needs.
- [x] Add the `docker compose config -q` step to CI.
- [x] Add `docker compose -f <base> -f <override> config -q` steps for the three key overrides
  and `dev-hub-override.yml` to the `compose` job, with `OPEN_SHEN_KEYS`, `OPEN_SHEN_HUB_DIR` and
  `OPEN_SHEN_GID` dummies.
- [ ] `.github/workflows/image.yml`, actions pinned by SHA; tag a pre-release on a fork to see it
  push.
- [x] Create `resources/INDEX.md` (agent-index skill) with every file and the in-game checks.
- [x] Write `docs/wiki/DEV_SETUP.md` and `docs/wiki/USER_RUNNING.md` from the outlines, the
  admin and CLI items included, with `admin` and `cli` in `dev-compose.yml` and
  `region-compose.yml`; update their entry in `docs/INDEX.md`.
- [x] The rest of the admin slice: `/admin-tls` in the Dockerfile, then the admin mounts moved
  from `/data` to it; `admin: *hub` in `dev-hub-override.yml`; `ADMIN_TOKEN` and `ADMIN_PORT` in
  `region.env.example`; the three admin tests in `deploy_files.rs`.
- [x] Full gate from `rust.md`.

## Open questions

Answered: 2. `013_TRANSPORT_TUNNEL` resolves host names (human): `region-compose.yml`'s
`OPEN_SHEN__GAME__TUNNEL__ADVERTISE: tcp:${REGION}-game-1:22301` is resolved by the gate at every
dial, over TLS with the pin. The game's `listen` stays an IP and port (`tcp:0.0.0.0:22301`),
since a name is never bound.

Answered: 3. One override per stack (human): `keys-override.yml` as sketched named `sdk`,
`dispatch` and `gate-1` in one file, which Compose refuses ("service "gate-1" has neither an image
nor a build context specified"), so each stack gets its own `*-keys-override.yml` (Private keys).

Answered: 4. A bind-mounted hub folder dev override (human): the hub socket lived in a named
volume under Docker's root-only folder, owned by uid 10001, so a host process needed root.
`dev-hub-override.yml` binds `${OPEN_SHEN_HUB_DIR}` in its place and runs the servers in the
developer's group (Development), and `DEV_SETUP.md` gains outline item 6.

## Progress

- [11-16-2026] (14:36:40) From `022_SERVER_FACADE`: `[server] shutdown_timeout_ms` now defaults
  to 90 s and bounds only the all-in-one's stages, so the "(30 s)" note on `stop_grace_period`
  and `stop_grace_period_exceeds_the_default_shutdown_timeout` are stale, and 40 s is already
  below 031's 60 s save drain. The grace period is an open question in 022. The node's own hub
  stops on the process token, so the node must stop after every server that uses its hub.
- [11-17-2026] (19:30:52) From 023's branch, on the human's answers to 023's client address,
  Turnstile secret and 011's global ping: sdk's keys are `trusted_proxies` (the pinned
  `open-shen` subnet in the deploy stack), `trusted_proxy_count` and `trust_cf_connecting_ip`
  (off) in place of `trust_forwarded_for`; the Turnstile secret is a Compose secret file in the
  new `registration-override.yml` in place of `secret_env`; the Caddyfile strips
  `CF-Connecting-IP` (human); sdk and dispatch are probed with `curl` on `/healthz` in place of
  `--health`, so the image gains `curl`. The deploy-file tests are renamed and extended to match.
- [11-17-2026] (20:37:31) From 025's branch, on the human's answer to 025's client address
  question: dispatch reads sdk's proxy keys through the shared `HttpConfig`, so
  `dispatch.trust_forwarded` is gone; the deploy stack sets
  `OPEN_SHEN__DISPATCH__HTTP__TRUSTED_PROXIES` to the same pinned subnet as sdk. Dispatch also
  gains `cur_region_limit_per_minute` (default 30).
- [11-17-2026] (21:33:46) From 025's fix round: behind Cloudflare dispatch's
  `trust_cf_connecting_ip` is switched on too; the dev stack mounts the pack read-only in sdk with
  `OPEN_SHEN__SDK__PACK_PATH`, the global stack names it as an operator step; the region note no
  longer says gates beat. The compose files in `resources/` gain the sdk mount once sdk reads
  `pack_path` (`deny_unknown_fields` would refuse it before).
- [11-17-2026] (21:59:05) Post-merge cleanup: `nats.conf` sets `max_payload: 10MB` to match
  the broker's 10 MiB default (011), and `nats_max_payload_matches_the_broker_payload_limit`
  pins 10 MiB. The compose files in `resources/` are still empty, so no file changed with it.
- [11-17-2026] (22:07:49) Post-merge cleanup, on the human's grace answer (022, 038): every server's
  `stop_grace_period` is 100 s, above the 90 s `[server] shutdown_timeout_ms` default, which
  `stop_grace_period_exceeds_the_default_shutdown_timeout` compares against. This settles the
  14:36:40 note. `[game.login_save] shutdown_timeout_ms` is now `save_drain_timeout_ms` (031). sdk
  does not read `[sdk] pack_path` yet, so the dev stack's sdk pack mount stays in the plan only.
- [11-17-2026] (22:21:47) Post-merge cleanup, from review, correcting the 22:07:49 note: split
  servers ignore `[server] shutdown_timeout_ms`, so the grace period's justification names the key
  each process honours (split game: `save_drain_timeout_ms`; all-in-one:
  `[server] shutdown_timeout_ms` per stage), the planned test is
  `stop_grace_period_exceeds_the_shutdown_bounds`, and open question 1 asks whether the
  all-in-one's limit becomes one total budget.
- [11-18-2026] (03:10:07) From `022_SERVER_FACADE`'s review fixes: the all-in-one service sets
  both SQLite URLs to absolute `/data` paths, since the example config's are relative to the
  working directory and would land in `/data/data/`. The all-in-one now drops
  `game.tunnel.advertise` with its forced `mem` listen, so a shared environment block carrying
  `OPEN_SHEN__GAME__TUNNEL__ADVERTISE` no longer stops its game. sdk serves dispatch's routes on
  its own listener there, so port 8080 alone is published.
- [11-18-2026] (04:20:00) M1 slice built: `resources/Dockerfile`, `Dockerfile.dockerignore`,
  `open-shen.compose.toml`, `Caddyfile`, `dev-compose.yml`, `src/docker-compose.yml`,
  `.github/workflows/image.yml` (checkout v7.0.1, setup-buildx v4.4.1, login v4.8.0, metadata
  v6.2.0, build-push v7.4.0, each pinned by commit SHA) and the eight M1 tests in
  `deploy_files.rs`, seen failing against empty files first. Both compose files pass
  `docker compose config -q`. Smoke-run without Docker: node, dbgate, sdk, dispatch, game and gate
  as separate processes on `open-shen.compose.toml` with the dev stack's environment, the hub and
  the game's tunnel on Unix sockets; every `--health` exited 0 (the game's after its 2.4 s pack
  load), both `/healthz` answered and `/query_region_list` returned 200. Not run: the image build
  (its base images were not pulled), the tagged push, and every in-game check. Waiting, per the M1
  slice above: the M6 files, multi, admin and cli, sdk's pack mount, the CI config step, the wiki
  pages. The game stage of the all-in-one now waits 60 s for its ping (022, assumed).
- [11-18-2026] (12:05:18) Review fixes: `OPEN_SHEN_PACK`'s error and the in-game checks ask for an
  absolute path to the folder holding `pack.toml` (`$PWD/pack/7.2` from the repository root) and
  pass `-f` to the M1 in-game checks' `docker compose` commands; `PUBLIC_HOST` is now `PUBLIC_IP`,
  since `gate.advertise_host` takes an IP; the dev health checks drop `start_interval`; `image.yml`
  checks out with `secrets.PROTOCOL_REPO_TOKEN`, falling back to the default token, so a private
  protocol repository needs that secret; the gate port test compares against `GateConfig`'s default
  and the Caddyfile test fails on a `.route(` call it cannot read. Open question 2 gains the
  shared-volume Unix socket option. Gate after merging main: `cargo fmt --all --check`, `cargo
  clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` all passed; both
  compose files pass `docker compose config -q`. The image build, the tagged push and every in-game
  check are still not run, and the CI config step still waits for a CI workflow.
- [11-18-2026] (13:10:00) Second review fixes: the dev in-game checks and the wiki outline export
  `OPEN_SHEN_PACK` once, so the later `ps`, `restart` and `run` commands parse the file too, and
  the cli check passes `-f`; the M1 note on the dev stack's untrusted proxy names sdk's
  `login_failures_per_address` next to dispatch's per-address limit.
- [11-18-2026] (16:55:30) CI gate built: `.github/workflows/ci.yml` runs fmt, clippy and tests
  and `docker compose config -q` on `src/docker-compose.yml` and `resources/dev-compose.yml`,
  checkout and rust-cache pinned by commit SHA; `.github/INDEX.md` lists it. Not run on GitHub
  yet: the workflow's first run, and whether `PROTOCOL_REPO_TOKEN` reaches the protocol
  repository, wait for the branch to be pushed. Both compose commands pass locally with the dummy
  `OPEN_SHEN_PACK`; `deploy-compose.yml` is empty and joins the step in M6.
- [11-18-2026] (17:05:27) CI review fixes: the CI gate notes that the GitHub protocol repository
  must hold every pinned submodule commit, the M6 compose task covers adding its files to the
  `compose` job, the Scope and M1 slice name `ci.yml`, and the toolchain step's comment and the
  DEV_SETUP outline say rustup's auto-install is deprecated, not gone. Workflow still not run on
  GitHub.
- [11-18-2026] (17:06:24) Open question 1 answered (human): one total shutdown budget, built in
  022's `StageRunner`; `World` keeps the game's save drain from it, so the 100 s grace still covers
  the all-in-one's 90 s and the split game's 60 s.
- [11-18-2026] (17:07:57) Corrected the review-fix progress line's time to when it was
  written.
- [11-18-2026] (17:24:49) From 022's review fixes: `World`'s reserve is the game's save drain plus a 10 s
  margin for the world stops before it and the `Offline` publishes after it, so an overrunning
  `Edge` gets 20 s of the 90 s default.
- [11-18-2026] (17:43:05) Budget check taken as recommended (assumed, the human deferred it): the
  all-in-one refuses `[server] shutdown_timeout_ms` at or below the game's
  `save_drain_timeout_ms` plus the 10 s world stop margin when a game is planned, built in 022's
  `configure`. The 90 s default stays above the 60 s drain and its margin.
- [11-18-2026] (18:21:44) Open question 2 answered (human): `013_TRANSPORT_TUNNEL` resolves host
  names, so the region file's `tcp:${REGION}-game-1:22301` advertise is valid. The region sketch's
  `game-1` now sets `OPEN_SHEN__GAME__TUNNEL__LISTEN: tcp:0.0.0.0:22301`, since `[game.tunnel]`
  has no default and a name advertise needs a `tcp:` listen. The dev stack's Unix socket tunnel
  is unchanged; moving it to `tcp:` is this plan's call. The comment above the game's tunnel
  `LISTEN` in `dev-compose.yml` still says a `tcp:` endpoint takes only an IP; it is now false.
- [11-19-2026] (17:17:48) M6 files built now that NATS (012) is merged: `nats.conf`
  (`max_payload: 10MB`, which NATS 2.15.3 reports as 10485760 in `/varz`), `deploy-compose.yml`,
  `region-compose.yml`, `deploy.env.example`, `region.env.example`, `registration-override.yml`,
  and `multi` in the dev and region stacks (its binary now runs; `open-shen.compose.toml` lists
  every multi service). `deploy_files.rs` gains `nats_max_payload_matches_the_broker_payload_limit`
  and covers the new files and multi, each seen failing first. The `compose` CI job checks every
  compose file and the registration override; `.gitignore` drops `resources/*.env`. Regions in
  the deploy stack come from `REGIONS` and `DISPATCH_REGIONS` (Deployment section). The image
  built once locally (4 CPUs, about 9.5 min cold): 671 MB on disk, 146 MB compressed, eight
  binaries. Smoke run of that image with the 7.2 pack: the global stack and region `eu` all
  healthy, `/query_region_list` lists only `eu`, `/query_cur_region/eu` answers 200, the gate
  resolves `eu-game-1`, and an idle `stop game-1` takes 3.5 s; everything removed after. Wiki
  pages written from the outlines, less item 6 of `DEV_SETUP.md` (open question 4). Not built:
  `keys-override.yml` (open question 3), and still waiting for their binaries: admin, cli,
  `/admin-tls`, the three admin tests, sdk's pack mount. Gate with `OPEN_SHEN_TEST_PACK` set:
  `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and
  `cargo test --workspace` all passed. Not run: the tagged push on a fork and every in-game
  check.
- [11-19-2026] (17:32:38) First review fixes: `region-compose.yml` names its project
  `open-shen-${REGION}`, so a region started without `-p` gets its own project and database.
  `USER_RUNNING.md` and the in-game checks stop every region before the global stack, start the
  global stack first, and repeat each project's `-p`, `-f` and `--env-file` on every command;
  the deploy check opens registration with Cloudflare's always-pass Turnstile test keys, since
  the stack has no other way to an account. The guide's Keys section gives the manual key mount
  (sdk, dispatch and every gate, `OPEN_SHEN__CRYPTO__KEYS_DIR`). `USER_RUNNING.md` still leaves
  out outline item 4's `keys-override.yml` (open question 3) and, waiting for the admin and CLI
  binaries, item 5's first administrator, permission sets and grant guard, item 6's admin TLS
  volume and `cert.pem`, and item 8's `cli maintenance` and `cli audit list`. Gate with
  `OPEN_SHEN_TEST_PACK` set: fmt, clippy and `cargo test --workspace` (5398 passed) passed;
  every compose file and the override pass `docker compose config -q`. In-game checks not run.
- [11-20-2026] (11:33:26) Open questions 3 and 4 answered (human) and built:
  `dev-keys-override.yml`, `deploy-keys-override.yml` and `region-keys-override.yml` mount
  `OPEN_SHEN_KEYS` at `/keys` in each stack's sdk, dispatch and gates; `dev-hub-override.yml` binds
  `OPEN_SHEN_HUB_DIR` in place of the `hub` volume and runs the dev servers as
  `10001:${OPEN_SHEN_GID}`, since the sockets are 0660. `USER_RUNNING.md` gives the key overrides
  and `DEV_SETUP.md` gains item 6. Each override passes `docker compose -f <base> -f <override>
  config -q` with its own base and is refused with another stack's base. Not run: the containers
  themselves and the three new in-game checks. The CI `compose` job does not check the new overrides
  yet (`ci.yml` was outside this change).
- [11-20-2026] (11:53:04) Review fixes: `dev-hub-override.yml` binds the hub folder with
  `create_host_path: false`, and `DEV_SETUP.md` suggests a folder under `XDG_STATE_HOME` instead
  of `/tmp` and says the recipe needs rootful Docker on Linux. `USER_RUNNING.md` gives the key
  lines for `src/docker-compose.yml` by hand. A `*hub` line for `admin` is noted, and the CI
  check for the four overrides is a task. Gate with `OPEN_SHEN_TEST_PACK` set: fmt, clippy and
  `cargo test --workspace` (6330 passed) passed; the hub override passes `config -q` with the bind
  in long form. In-game checks not run.
- [11-21-2026] (02:08:59) Admin slice in the compose files, on `feat/game-console-specs`:
  `dev-compose.yml` and `region-compose.yml` gain `admin` (`open-shen-admin --health`, published
  on `127.0.0.1:22400`, `ADMIN_PORT` in the region file, `ADMIN_TOKEN` required there and a local
  default in dev) and the `tools`-profile `cli` (region network only in the region file), with an
  `admin-tls` volume each. Agent picks: the `ops` token is set with `OPEN_SHEN__ADMIN__TOKENS`
  in each admin service rather than in `open-shen.compose.toml`, which this change did not own;
  the image has no `/admin-tls` folder yet (Dockerfile outside this change), so admin mounts
  `admin-tls` at `/data`, which the image already gives to uid 10001, and sets
  `OPEN_SHEN__ADMIN__TLS__DIR=/data`; `cli` still mounts it at `/admin-tls`. The `compose` CI
  job checks the four overrides with their bases (`ADMIN_TOKEN`, `OPEN_SHEN_KEYS`,
  `OPEN_SHEN_HUB_DIR`, `OPEN_SHEN_GID` dummies); all nine steps pass locally. `USER_RUNNING.md`
  gains outline item 5's first administrator, permission sets and grant guard, item 6's admin
  server, its volume and copying `cert.pem` out, and item 8's `cli maintenance` and `cli audit
  list`. Not done here, held as a task: the Dockerfile folder, `admin: *hub` in
  `dev-hub-override.yml` (until then the hub override leaves admin on the empty `hub` volume),
  the env example lines and the three admin tests. The tagged pre-release push of the image task
  waits for the end of the codebase. In-game checks for the dev and region CLI recorded unticked
  in `resources/INDEX.md`, not run.
- [11-21-2026] (02:44:08) Review fixes, the rest of the admin slice: the image creates
  `/admin-tls` owned by `open-shen`, and admin mounts `admin-tls` there with
  `OPEN_SHEN__ADMIN__TLS__DIR=/admin-tls` in both stacks, replacing the `/data` pick;
  `dev-hub-override.yml` gains `admin: *hub`; `cli` waits for admin to be healthy, not just
  started; `region.env.example` gains `ADMIN_TOKEN` and `ADMIN_PORT`, and `USER_RUNNING.md`'s
  Deploying step 3 says `ADMIN_TOKEN` is required. `deploy_files.rs` gains
  `compose_files_publish_the_default_admin_port`, `every_containerised_admin_sets_a_tls_dir` and
  `admin_and_cli_share_the_admin_tls_volume`; the last failed against the `/data` mount first.
  All nine `compose` CI steps pass `config -q` locally. No image built; in-game checks not run.
- [11-21-2026] (10:17:37) From `fix/proto-v72-recovered-ids`: sdk reads `[sdk] pack_path` (the
  `listPriceTier` tiers, 024) and the all-in-one defaults it to `[resources] path`, so the dev
  stack's sdk pack mount noted at 21:33:46 is unblocked; no compose file changed with it.
- [11-22-2026] (11:13:51) Task boxes synced with main: the compose files task ticked (each named
  file is in `resources/`, with `deploy-keys-override.yml`, `dev-keys-override.yml` and
  `region-keys-override.yml` as the three key overrides). Left open: `.github/workflows/image.yml`
  exists with its actions pinned by SHA, but no pre-release has been tagged on a fork, which waits
  for the end-of-codebase push. Docs only.
- [11-23-2026] (05:42:19) M6 exit run setup: Caddy 2.11 drops request headers holding an
  underscore, so `x-rpc-device_id` never reached sdk and password logins failed with -3001
  behind the compose proxy. The `Caddyfile` now lists it under the global `servers`
  `expected_underscore_headers` option. Checked with `caddy:2.11-alpine` in front of an echo
  backend on a throwaway network: the header arrived empty with the old file and intact with the
  new one, on both the sdk and the dispatch route; `the_caddyfile_lets_the_device_id_header_through`
  pins the line. In-game check added on `resources/INDEX.md`, not run.
