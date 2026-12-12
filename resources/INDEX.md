# Index of `resources/`

Files the servers and their production deployments read at run time: config, keys, image and
compose files.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `Dockerfile`: One image with every `open-shen*` binary, the committed keys as its default
  `keys_dir`, `OPEN_SHEN_CONFIG=/etc/open-shen/open-shen.toml`, no entrypoint; `/data`,
  `/run/open-shen` and `/admin-tls` belong to its uid 10001 user.
- `Dockerfile.dockerignore`: Keeps `target/`, `.git`, `docs/`, `pack/`, `data/`, SQLite files and
  a top-level `/keys` out of the build context; `resources/keys/` stays in.
- `compose/`: The production composes on the published image `OPEN_SHEN_IMAGE`, configs inlined
  under `configs:` except the all-in-one's mounted example config; git ignores `*.env` and
  `*.local.yml` placed here.
- `compose/all-deploy.yml`: The all-in-one in one container, project `open-shen-solo`: example
  config mounted, SQLite in `data`, `auto_create` off, loopback admin with `ADMIN_TOKEN`.
- `compose/infra-deploy.yml`: The global stack, project `open-shen`, on the pinned `open-shen`
  network: NATS (token, 10 MiB payload), accounts Postgres, sdk, dispatch, Caddy on 80 and 443
  (`PUBLIC_DOMAIN` and `DISPATCH_DOMAIN`, the client address from `CLOUDFLARE_RANGES` and
  `WEBSITE_IP` peers handed on as the only `X-Forwarded-For`).
- `compose/infra-leaf.yml`: Infra override: NATS also loads `leaf.conf`, a TLS leaf node listener
  on `NATS_LEAF_PORT` (`cert.pem` and `key.pem` from `NATS_LEAF_TLS`), login `open_shen_leaf` with
  `NATS_TOKEN`.
- `compose/region-deploy.yml`: One region, project `open-shen-<REGION>`: its Postgres `db`, node,
  dbgate, `game-1`, `gate-1` on `GATE_1_PORT`, multi, admin on `ADMIN_PORT`, the `tools` `cli`.
- `compose/region-leaf.yml`: Region override: a `leaf` NATS on the region network only, linked
  over TLS to `NATS_HUB` and checked against `NATS_HUB_CA`; servers use it with
  `NATS_URL=nats://leaf:4222`, `node` waits for it.
- `compose/website-deploy.yml`: Infra override for an account website: registration open,
  Turnstile, `[sdk.frontend]` with `FRONTEND_URL` and the `FRONTEND_KEY_FILE` key file.
- `keys/`: The committed community key set (`server.der`, `password.der`, `client/<id>.der`),
  the default `[crypto] keys_dir`.
- `open-shen.example.toml`: Every section the all-in-one starts, on the in-process broker with
  SQLite under `data/`; `[admin]` commented, its token read from `OPEN_SHEN_ADMIN_TOKEN`.
