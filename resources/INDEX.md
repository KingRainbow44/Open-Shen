# Index of `resources/`

Files the servers and their production deployments read at run time: config, keys, image and
compose files.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `Dockerfile`: One build stage, a `runtime` base (committed keys as its default `keys_dir`,
  `OPEN_SHEN_CONFIG`, `curl`, `/data`, `/run/open-shen` and `/admin-tls` owned by uid 10001), one
  target per server with its binary as entrypoint, and the default `bin` with every binary.
- `Dockerfile.dockerignore`: Keeps `target/`, `.git`, `docs/`, `pack/`, `data/`, SQLite files and
  a top-level `/keys` out of the build context; `resources/keys/` stays in.
- `compose/`: The production composes on the per-server images at `OPEN_SHEN_TAG`, configs inlined
  under `configs:` except the all-in-one's mounted example config; git ignores `*.env` and
  `*.local.yml` placed here.
- `compose/all-deploy.yml`: The all-in-one in one container, project `open-shen-solo`: example
  config mounted, SQLite in `data`, `auto_create` off, loopback admin with `ADMIN_TOKEN`.
- `compose/infra-deploy.yml`: The global stack, project `open-shen`, on the pinned `open-shen`
  network: NATS (user `open_shen` in account `infra`, 10 MiB payload, JetStream domain `hub`
  in `nats-js`, capped by `NATS_JS_MAX_FILE` and `NATS_JS_MAX_MEMORY`), accounts Postgres, sdk, dispatch, Caddy on 80 and 443 (`PUBLIC_DOMAIN` and
  `DISPATCH_DOMAIN`, the client address from `CLOUDFLARE_RANGES` and `WEBSITE_IP` peers handed on
  as the only `X-Forwarded-For`).
- `compose/infra-leaf.yml`: Infra override: NATS starts through a script that writes one account
  and user `leaf_<region>` per `NATS_LEAF_USERS` pair, importing only `sdk::REGION_RPCS`,
  `sdk::REGION_TOPICS` and the sdk and dispatch plugin messages, then opens a TLS leaf node listener on `NATS_LEAF_BIND:NATS_LEAF_PORT`
  (`cert.pem` and `key.pem` from `NATS_LEAF_TLS`).
- `compose/region-deploy.yml`: One region, project `open-shen-<REGION>`: its Postgres `db`, node
  (its state in JetStream domain `hub`), dbgate, `game-1`, `gate-1` on `GATE_1_PORT`, multi,
  admin on `ADMIN_PORT`, the `tools` `cli`.
- `compose/region-leaf.yml`: Region override: a `leaf` NATS on the region network only, JetStream
  domain `REGION` in `leaf-js` (same caps as infra's), linked over TLS to `NATS_HUB` as
  `leaf_<REGION>` with `NATS_LEAF_PASSWORD` (a Compose secret) and checked against
  `NATS_HUB_CA`; every server's broker URL is set to `nats://leaf:4222`, `node` waits for it and
  keeps its state in domain `REGION`.
- `compose/website-deploy.yml`: Infra override for an account website: registration open,
  Turnstile, `[sdk.frontend]` with `FRONTEND_URL` and the `FRONTEND_KEY_FILE` key file.
- `docker-bake.hcl`: Builds every `Dockerfile` target in one bake as
  `ghcr.io/<OWNER>/open-shen/<target>` under each of `TAGS`; the image workflow pushes it.
- `keys/`: The committed community key set (`server.der`, `password.der`, `client/<id>.der`),
  the default `[crypto] keys_dir`.
- `open-shen.example.toml`: Every section the all-in-one starts, on the in-process broker with
  SQLite under `data/`; `[admin]` commented, its token read from `OPEN_SHEN_ADMIN_TOKEN`.
