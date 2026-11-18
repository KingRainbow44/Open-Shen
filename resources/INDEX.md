# Index of `resources/`

Files the servers and their deployments read at run time: config, keys, compose files.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `Caddyfile`: The dev stack's HTTP origin: dispatch's paths to `dispatch:8081`, the rest to
  `sdk:8080`, `CF-Connecting-IP` stripped; `SITE_ADDRESS` picks the address.
- `Dockerfile`: One image with every `open-shen*` binary, the committed keys as its default
  `keys_dir`, `OPEN_SHEN_CONFIG=/etc/open-shen/open-shen.toml`, no entrypoint.
- `Dockerfile.dockerignore`: Keeps `target/`, `.git`, `docs/`, `pack/`, `data/`, SQLite files and
  a top-level `/keys` out of the build context; `resources/keys/` stays in.
- `dev-compose.yml`: The dev stack: node hosting the hub on a Unix socket in the `hub` volume,
  sdk, dispatch, dbgate, game (tunnel on that volume too), gate and the Caddy proxy on 8080; SQLite
  in the `data` volume, `OPEN_SHEN_PACK` (absolute path to the folder holding `pack.toml`)
  required, `PUBLIC_IP` the gate's advertised IP (a host name goes in `advertise_domain`).
  - [ ] **In-game:** from the repository root, `export OPEN_SHEN_PACK=$PWD/pack/7.2`, then
    `docker compose -f resources/dev-compose.yml up --build`, wait until every service is healthy
    in `docker compose -f resources/dev-compose.yml ps`, point the patched client at
    `http://127.0.0.1:8080` and log in; the avatar spawns. Then `docker compose -f
    resources/dev-compose.yml restart node` while in the world; walking continues and a second
    client can still log in afterwards.
- `keys/`: The committed community key set (`server.der`, `password.der`, `client/<id>.der`),
  the default `[crypto] keys_dir`.
- `open-shen.compose.toml`: The config every dev server container mounts: listen ports, `/pack`,
  SQLite under `/data`, region `dev`; broker, region and id come from each service's environment.
- `open-shen.example.toml`: Every section the all-in-one starts, on the in-process broker with
  SQLite under `data/`.
