# Index of `resources/`

Files the servers and their deployments read at run time: config, keys, compose files.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `Caddyfile`: The HTTP origin of the dev and deployment stacks: dispatch's paths to
  `dispatch:8081`, the rest to `sdk:8080`, `CF-Connecting-IP` stripped, `x-rpc-device_id` let
  through Caddy 2.11's underscore header filter; `SITE_ADDRESS` picks the address.
- `Dockerfile`: One image with every `open-shen*` binary, the committed keys as its default
  `keys_dir`, `OPEN_SHEN_CONFIG=/etc/open-shen/open-shen.toml`, no entrypoint; `/data`,
  `/run/open-shen` and `/admin-tls` belong to its uid 10001 user.
- `Dockerfile.dockerignore`: Keeps `target/`, `.git`, `docs/`, `pack/`, `data/`, SQLite files and
  a top-level `/keys` out of the build context; `resources/keys/` stays in.
- `deploy-compose.yml`: The global deployment stack, project `open-shen`: NATS with
  `nats.conf`, the accounts Postgres, sdk, dispatch and Caddy on 80 and 443, on the pinned
  `open-shen` network the regions join; `REGIONS` and `DISPATCH_REGIONS` replace the config's
  `dev` region, `GATE_ADDRESS` is sdk's `gate_address`, the image is `OPEN_SHEN_IMAGE`.
- `deploy-keys-override.yml`: Mounts the private key folder `OPEN_SHEN_KEYS` read-only at
  `/keys` in sdk and dispatch and points `OPEN_SHEN__CRYPTO__KEYS_DIR` there; added after
  `deploy-compose.yml`.
- `deploy.env.example`: The variables `deploy-compose.yml` reads; copied to `deploy.env`, which
  git ignores.
- `dev-compose.yml`: The dev stack: node hosting the hub on a Unix socket in the `hub` volume,
  sdk, dispatch, dbgate, game (tunnel on that volume too), gate, multi, admin on
  `127.0.0.1:22400` (token `ops` from `ADMIN_TOKEN`, a local default; certificate in the
  `admin-tls` volume), the `tools`-profile `cli` and the Caddy proxy on
  8080; SQLite in the `data` volume, `OPEN_SHEN_PACK` (absolute path to the folder holding `pack.toml`,
  mounted in game and multi) required, `PUBLIC_IP` the gate's advertised IP and sdk's `gate_address` host (a host name goes in
  `advertise_domain`).
- `dev-hub-override.yml`: Swaps the `hub` volume for a bind of `OPEN_SHEN_HUB_DIR`, which must
  already exist, and runs every server as uid 10001 in group `OPEN_SHEN_GID`, so a server from
  `cargo run` on the host joins the dev stack without root (DEV_SETUP); added after
  `dev-compose.yml`.
- `dev-keys-override.yml`: Mounts the private key folder `OPEN_SHEN_KEYS` read-only at `/keys` in
  sdk, dispatch and gate and points `OPEN_SHEN__CRYPTO__KEYS_DIR` there; added after
  `dev-compose.yml`.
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
- `region-keys-override.yml`: Mounts the private key folder `OPEN_SHEN_KEYS` read-only at `/keys`
  in `gate-1` and points `OPEN_SHEN__CRYPTO__KEYS_DIR` there; added after `region-compose.yml`,
  and a copied gate needs its own line.
- `region.env.example`: The variables `region-compose.yml` reads; copied to one `<region>.env`
  per region, which git ignores.
- `registration-override.yml`: Opens sdk's registration page with the Turnstile site key and the
  secret as a Compose secret file; added after `deploy-compose.yml` or `dev-compose.yml`.
