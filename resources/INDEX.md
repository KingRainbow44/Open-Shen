# Index of `resources/`

Files the servers and their deployments read at run time: config, keys, compose files.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `Caddyfile`: The HTTP origin of the dev and deployment stacks: dispatch's paths to
  `dispatch:8081`, the rest to `sdk:8080`, `CF-Connecting-IP` stripped, `x-rpc-device_id` let
  through Caddy 2.11's underscore header filter; `SITE_ADDRESS` picks the address.
  - [ ] **In-game:** with the dev stack up, point the patched client at `http://127.0.0.1:8080`
    and log in with an account password; the login passes instead of failing with -3001.
- `Dockerfile`: One image with every `open-shen*` binary, the committed keys as its default
  `keys_dir`, `OPEN_SHEN_CONFIG=/etc/open-shen/open-shen.toml`, no entrypoint; `/data`,
  `/run/open-shen` and `/admin-tls` belong to its uid 10001 user.
- `Dockerfile.dockerignore`: Keeps `target/`, `.git`, `docs/`, `pack/`, `data/`, SQLite files and
  a top-level `/keys` out of the build context; `resources/keys/` stays in.
- `deploy-compose.yml`: The global deployment stack, project `open-shen`: NATS with
  `nats.conf`, the accounts Postgres, sdk, dispatch and Caddy on 80 and 443, on the pinned
  `open-shen` network the regions join; `REGIONS` and `DISPATCH_REGIONS` replace the config's
  `dev` region, the image is `OPEN_SHEN_IMAGE`.
  - [ ] **In-game:** with `deploy.env` and one region's env filled in, export Cloudflare's
    always-pass Turnstile test keys (`TURNSTILE_SITE_KEY=1x00000000000000000000AA`, and
    `TURNSTILE_SECRET_FILE` naming a file holding `1x0000000000000000000000000000000AA`), `docker
    compose -f resources/deploy-compose.yml -f resources/registration-override.yml --env-file
    resources/deploy.env up -d`, then `docker compose -p open-shen-eu -f
    resources/region-compose.yml --env-file resources/eu.env up -d`, register an account at
    `/account/register` and log in with it; the avatar spawns. Take the region down first,
    `docker compose -p open-shen-eu -f resources/region-compose.yml --env-file resources/eu.env
    down`, then the global stack, `docker compose -f resources/deploy-compose.yml --env-file
    resources/deploy.env down`, and bring them up again global first; the same account logs in to
    the same position.
  - [ ] **In-game:** with `PUBLIC_DOMAIN` set on a host whose DNS points at it, the patched client
    pointed at `https://<domain>` logs in.
- `deploy-keys-override.yml`: Mounts the private key folder `OPEN_SHEN_KEYS` read-only at
  `/keys` in sdk and dispatch and points `OPEN_SHEN__CRYPTO__KEYS_DIR` there; added after
  `deploy-compose.yml`.
  - [ ] **In-game:** with a private key set in the layout of `keys/` exported as
    `OPEN_SHEN_KEYS`, bring up the global stack with this override and one region with
    `region-keys-override.yml`; the stock patch logs in and the avatar spawns.
- `deploy.env.example`: The variables `deploy-compose.yml` reads; copied to `deploy.env`, which
  git ignores.
- `dev-compose.yml`: The dev stack: node hosting the hub on a Unix socket in the `hub` volume,
  sdk, dispatch, dbgate, game (tunnel on that volume too), gate, multi, admin on
  `127.0.0.1:22400` (token `ops` from `ADMIN_TOKEN`, a local default; certificate in the
  `admin-tls` volume), the `tools`-profile `cli` and the Caddy proxy on
  8080; SQLite in the `data` volume, `OPEN_SHEN_PACK` (absolute path to the folder holding `pack.toml`,
  mounted in game and multi) required, `PUBLIC_IP` the gate's advertised IP (a host name goes in `advertise_domain`).
  - [ ] **In-game:** with `OPEN_SHEN_PACK` exported, the dev stack up and healthy, pipe a password
    into `docker compose -f resources/dev-compose.yml run --rm -T cli account create tester`,
    then log in with it; the avatar spawns, which proves the CLI reached admin over TLS with the
    generated certificate.
  - [ ] **In-game:** from the repository root, `export OPEN_SHEN_PACK=$PWD/pack/7.2`, then
    `docker compose -f resources/dev-compose.yml up --build`, wait until every service is healthy
    in `docker compose -f resources/dev-compose.yml ps`, point the patched client at
    `http://127.0.0.1:8080` and log in; the avatar spawns. Then `docker compose -f
    resources/dev-compose.yml restart node` while in the world; walking continues and a second
    client can still log in afterwards.
- `dev-hub-override.yml`: Swaps the `hub` volume for a bind of `OPEN_SHEN_HUB_DIR`, which must
  already exist, and runs every server as uid 10001 in group `OPEN_SHEN_GID`, so a server from
  `cargo run` on the host joins the dev stack without root (DEV_SETUP); added after
  `dev-compose.yml`.
  - [ ] **In-game:** follow DEV_SETUP's "Running one server from `cargo run`" for the game: stop
    the game container, start `open-shen-game` on the host, log in; the avatar spawns and the
    host game's log shows the player.
- `dev-keys-override.yml`: Mounts the private key folder `OPEN_SHEN_KEYS` read-only at `/keys` in
  sdk, dispatch and gate and points `OPEN_SHEN__CRYPTO__KEYS_DIR` there; added after
  `dev-compose.yml`.
  - [ ] **In-game:** with a private key set in the layout of `keys/` exported as
    `OPEN_SHEN_KEYS`, bring up the dev stack with this override; the stock patch logs in and the
    avatar spawns.
- `keys/`: The committed community key set (`server.der`, `password.der`, `client/<id>.der`),
  the default `[crypto] keys_dir`.
- `nats.conf`: The deployment NATS: client port 4222, monitoring on 8222, `max_payload` at the
  broker's 10 MiB, token auth from `NATS_TOKEN`.
- `open-shen.compose.toml`: The config every server container mounts: listen ports, `/pack`,
  SQLite under `/data`, region `dev`, every multi service; broker, region, id and the deployment
  databases come from each service's environment.
- `open-shen.example.toml`: Every section the all-in-one starts, on the in-process broker with
  SQLite under `data/`; `[admin]` commented, its token read from `OPEN_SHEN_ADMIN_TOKEN`.
- `region-compose.yml`: One region of the deployment, one Compose project per region, named
  `open-shen-<region>` after `REGION`: its Postgres `db` on the project's own network, node,
  dbgate, `game-1` (TLS tunnel advertised as `<region>-game-1`), `gate-1` on `GATE_1_PORT`,
  multi (game and multi mount `OPEN_SHEN_PACK`) and admin on `127.0.0.1:${ADMIN_PORT}` (token
  `ops` from the required `ADMIN_TOKEN`, certificate in the `admin-tls` volume), joined to
  `open-shen`'s NATS; the `tools`-profile `cli` stays on the project's own network.
  - [ ] **In-game:** with the global stack and region `eu` up, pipe a password into `docker
    compose -p open-shen-eu -f resources/region-compose.yml --env-file resources/eu.env run --rm
    -T cli account create admin --permissions '*'`, log in with it and send the Server contact
    `give 202 1000`; the Mora count rises by 1000.
  - [ ] **In-game:** with the global stack and one region up, start a second region project with
    its own env file and add it to `REGIONS` and `DISPATCH_REGIONS`; the client's region list
    shows both, and a login to each reaches a gate of that region (gate logs).
  - [ ] **In-game:** logged in, `docker compose -p open-shen-eu -f resources/region-compose.yml
    --env-file resources/eu.env stop game-1`; the container stops within 100 s and the game log
    shows the players saved before exit.
- `region-keys-override.yml`: Mounts the private key folder `OPEN_SHEN_KEYS` read-only at `/keys`
  in `gate-1` and points `OPEN_SHEN__CRYPTO__KEYS_DIR` there; added after `region-compose.yml`,
  and a copied gate needs its own line.
- `region.env.example`: The variables `region-compose.yml` reads; copied to one `<region>.env`
  per region, which git ignores.
- `registration-override.yml`: Opens sdk's registration page with the Turnstile site key and the
  secret as a Compose secret file; added after `deploy-compose.yml` or `dev-compose.yml`.
