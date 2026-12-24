# Deploying

This page is the reference for the three production stacks in `resources/compose/`: their
variables and overrides, private keys, registration, HTTPS, adding regions and servers, updates,
backups and logs.

Every command on this page runs from the root of the release's source archive, as in the
[quick start](ADMIN_QUICK_START.md).

## The three stacks

| File | Project name | What it runs |
|---|---|---|
| `all-deploy.yml` | `open-shen-solo` | The all-in-one in one container, SQLite in a volume |
| `infra-deploy.yml` | `open-shen` | NATS, accounts Postgres, sdk, dispatch, Caddy |
| `region-deploy.yml` | `open-shen-<REGION>` | One region (see below) |

Infra also creates the `open-shen` network every region joins. A region runs its own Postgres
`db`, node, dbgate, `game-1`, `gate-1`, multi, admin and the `cli` tool.

> [!WARNING]
> `src/docker-compose.yml` is a different file: the development stack, for contributors
> ([DEV_SETUP.md](DEV_SETUP.md)). Do not run it for players.

Each server runs from its own image, `<OPEN_SHEN_REGISTRY>/open-shen/<server>:<OPEN_SHEN_TAG>`,
which starts that server's binary: `sdk`, `dispatch`, `node`, `dbgate`, `game`, `gate`, `multi`,
`admin` and `cli`. The all-in-one runs from `bin`, which holds every binary and has no default
command. Every image:

- runs as uid 10001 and works in `/data`;
- reads its config from `/etc/open-shen/open-shen.toml` (the `OPEN_SHEN_CONFIG` variable);
- carries the community key set and points `OPEN_SHEN__CRYPTO__KEYS_DIR` at it;
- includes `curl` and `ca-certificates`.

The split stacks keep their server config, NATS config and Caddyfile inline, as Compose
`configs:` with `content:`. This requires Docker Compose 2.23.1 or newer. The all-in-one mounts
`resources/open-shen.example.toml` instead.

The split stacks ship NATS 2.15. A NATS server you run yourself must be 2.12 or newer: servers
that share partition state write it with JetStream atomic batches, which older servers lack. On an
older server, such a server stops at startup with
`partition state needs NATS 2.12 or newer for atomic batches`.

> [!IMPORTANT]
> After editing a `configs:` block by hand, run `up -d --force-recreate <service>`. Compose does
> not detect a change to a config's content, so a plain `up -d` keeps the old one.

## Env files and `COMPOSE_FILE`

Each stack is driven by one env file in `resources/compose/`, which you write yourself. The quick
start and this page both use `solo.env`, `infra.env` and one `<region>.env` per region (`eu.env`).

Compose reads `COMPOSE_FILE` from inside the env file. Paths in it are relative to the folder
`docker compose` runs from, and a `:` separates one file from the next. For example, this line in
`eu.env`:

```dotenv
COMPOSE_FILE=resources/compose/region-deploy.yml
```

turns every command on that region into:

```sh
docker compose --env-file resources/compose/eu.env <command>
```

### Overrides: `.local.yml` files

Some changes need more than a variable: mounting your private keys, opening registration, adding
a game server. These changes go in a small Compose file of your own:

1. Save the YAML as `resources/compose/<name>.local.yml`.
2. Append it to `COMPOSE_FILE` in the stack's env file, after the stack's own file:

   ```dotenv
   COMPOSE_FILE=resources/compose/infra-deploy.yml:resources/compose/infra-keys.local.yml
   ```

3. Apply it: `docker compose --env-file resources/compose/infra.env up -d`.

An override stays in effect because it is listed in the env file.

> [!WARNING]
> If you remove an override from `COMPOSE_FILE` and run `up -d`, Compose restores the services to
> the stack's own file without warning. For keys, this means the community keys return.

Inside an override, a relative path is resolved from `resources/compose/`. Absolute paths avoid
this issue.

## Variables

"Required" means Compose refuses to start the stack without it.

### All-in-one (`solo.env`)

| Variable | Default | What it does |
|---|---|---|
| `COMPOSE_FILE` | required | `resources/compose/all-deploy.yml`, plus your overrides |
| `OPEN_SHEN_TAG` | required | The image tag, such as `0.1.0` |
| `OPEN_SHEN_REGISTRY` | `ghcr.io/kingrainbow44` | The registry and owner the images are pulled from |
| `OPEN_SHEN_PACK` | required | Absolute path to the pack folder holding `pack.toml` |
| `PUBLIC_IP` | required | The IP players reach the host on, also sdk's `PUBLIC_IP:22102` |
| `ADMIN_TOKEN` | required | The admin token `ops`, holding every permission: 32 bytes or more |
| `RUST_LOG` | `info` | Log detail |

The file fixes the rest:

- ports 8080/tcp and 22102/udp on the host;
- `auto_create` off;
- the admin server on `127.0.0.1:22400` inside the container, so only `docker compose exec` reaches
  it;
- the SQLite databases at `/data/accounts.db` and `/data/region-dev.db`, in the `data` volume;
- every other setting from `resources/open-shen.example.toml`, mounted read-only.

### Infra (`infra.env`)

| Variable | Default | What it does |
|---|---|---|
| `COMPOSE_FILE` | required | `resources/compose/infra-deploy.yml`, plus your overrides |
| `OPEN_SHEN_TAG` | required | The image tag; use the same one as the regions |
| `OPEN_SHEN_REGISTRY` | `ghcr.io/kingrainbow44` | The registry and owner the images are pulled from |
| `NATS_TOKEN` | required | The NATS password, repeated in every region. Hex only |
| `ACCOUNTS_DB_PASSWORD` | required | The accounts Postgres password. Hex only |
| `REGIONS` | required | Every region, as a TOML list: `'["eu", "na"]'` |
| `DISPATCH_REGIONS` | required | Every region's region list entry, as a TOML table (below) |
| `GATE_ADDRESS` | required | sdk's `gate_address`: one region's `PUBLIC_IP:GATE_1_PORT` |
| `GATE_ADDRESSES` | `{}` | sdk's `gate_addresses`: a gate per region, as a TOML table (below) |
| `PUBLIC_DOMAIN` | empty | A domain pointing here gets HTTPS on 443; empty serves HTTP on 80 |
| `DISPATCH_DOMAIN` | empty | A second domain for dispatch, served by the same proxy; needs `PUBLIC_DOMAIN` |
| `CLOUDFLARE_RANGES` | empty | Cloudflare's address ranges, separated by spaces, when Cloudflare proxies the domains |
| `WEBSITE_IP` | empty | The outgoing address of an account website's server that calls the API for its players |
| `OPEN_SHEN_SUBNET` | `172.30.0.0/16` | The `open-shen` network's subnet |
| `NATS_JS_MAX_FILE` | `10G` | The JetStream disk limit of infra's NATS |
| `NATS_JS_MAX_MEMORY` | `512M` | The JetStream memory limit of infra's NATS |
| `RUST_LOG` | `info` | Log detail |

Overrides add more: `OPEN_SHEN_KEYS` ([Private keys](#private-keys)),
`TURNSTILE_SITE_KEY` and `TURNSTILE_SECRET_FILE` ([Opening registration](#opening-registration)),
`FRONTEND_URL` and `FRONTEND_KEY_FILE`
([Cloudflare and an account website](#cloudflare-and-an-account-website)), and `NATS_LEAF_TLS`,
`NATS_LEAF_USERS`, `NATS_LEAF_BIND` and `NATS_LEAF_PORT`
([Regional NATS (leaf nodes)](#regional-nats-leaf-nodes)).

`DISPATCH_REGIONS` gives each region a `title` and the client versions it accepts:
`'{ eu = { title = "Europe", accept_versions = ["7.2", "7.3"] } }'`. `GATE_ADDRESS` is the gate the
7.2 client is told about before it logs in. `GATE_ADDRESSES` gives a region its own gate for that
request, keyed by the `region` query of the request, matched without case or surrounding spaces:
`'{ na = "203.0.113.7:22103" }'`. What the 7.2 client sends as `region` is unverified until its
in-game check runs, so confirm the key against the sdk `debug` log. A region missing from the
table gets `GATE_ADDRESS`, and sdk logs the value it did not find at `debug`.
sdk and dispatch trust proxy headers from the whole `OPEN_SHEN_SUBNET` range, Caddy included.
Change the subnet only if it clashes with a network already on the host.

Dispatch ignores a region it has no `DISPATCH_REGIONS` entry for, so a region missing from it
never shows up in the client's region list.

### Region (`<region>.env`)

| Variable | Default | What it does |
|---|---|---|
| `COMPOSE_FILE` | required | `resources/compose/region-deploy.yml`, plus your overrides |
| `OPEN_SHEN_TAG` | required | The image tag; the same one as infra |
| `OPEN_SHEN_REGISTRY` | `ghcr.io/kingrainbow44` | The registry and owner the images are pulled from |
| `REGION` | required | The region's name, also in infra's `REGIONS` and `DISPATCH_REGIONS` |
| `NATS_TOKEN` | required | Infra's `NATS_TOKEN`; with `region-leaf.yml`, the leaf's own password instead |
| `NATS_URL` | `nats://nats:4222` | Infra's NATS on the same host; not read with `region-leaf.yml` |
| `REGION_DB_PASSWORD` | required | The region's own Postgres password. Hex only |
| `OPEN_SHEN_PACK` | required | Absolute path to the pack folder holding `pack.toml` |
| `PUBLIC_IP` | required | The IP players reach this host on, which `gate-1` advertises |
| `GATE_1_PORT` | `22102` | The UDP port `gate-1` publishes on the host and advertises |
| `ADMIN_TOKEN` | required | The admin token `ops`, holding every permission: 32 bytes or more |
| `ADMIN_PORT` | `22400` | Admin's port on the host's `127.0.0.1`, one per region per host |
| `NATS_LEAF_PASSWORD` | with `region-leaf.yml` | The region's leaf link password, as in infra's `NATS_LEAF_USERS` |
| `NATS_HUB` | with `region-leaf.yml` | Infra's leaf listener as `HOST:PORT` |
| `NATS_HUB_CA` | with `region-leaf.yml` | The CA file that signed the listener's certificate |
| `RUST_LOG` | `info` | Log detail |

The project name is `open-shen-<REGION>`. For a region on another host, see
[A region on another host](#a-region-on-another-host) and
[Regional NATS (leaf nodes)](#regional-nats-leaf-nodes).

Region names are lowercase letters and digits. Start the name with a letter: `REGION` is also
read as a TOML value, so an all-digit name such as `123` is read as a number rather than a name.

## Changing other settings

Every server reads one TOML file, with environment variables laid over it.
[CONFIGURATION.md](CONFIGURATION.md) covers both in full. In these stacks, the TOML is either
inline in the compose file (infra and region) or the shipped example file (all-in-one), so the
recommended way to change a setting is a variable in an override:

```yaml
services:
    game-1:
        environment:
            OPEN_SHEN__GAME__SHOP__FREE_RECHARGE: "false"
```

Common pitfalls:

- `OPEN_SHEN__SECTION__KEY` sets `key` in `[section]`.
- Values are read as TOML, so a string that looks like a number needs its own quotes:
  `OPEN_SHEN__SERVER__REGION='"123"'`.
- Passwords and tokens belong in the environment, never in a TOML file.
- `[sdk] gate_address` is what sdk answers when the 7.2 client asks for a gate before its login,
  as `ip:port`. Left unset, sdk answers 404 and the client tries official addresses instead. The
  all-in-one sets it from `PUBLIC_IP`, infra from `GATE_ADDRESS`. `[sdk] gate_addresses` holds
  one such address per region and takes precedence for the regions it lists.

## Private keys

The image carries the committed community key set, which the stock client patch expects. To use
your own keys instead, prepare a folder in the same layout as `resources/keys/`: `server.der`,
`password.der` and `client/<id>.der`. Players do not need a rebuilt patch.

Which services read keys:

- in infra, sdk and dispatch;
- in a region, every gate (`gate-1`, plus any gate you add);
- in the all-in-one, the one `open-shen` container.

Give infra and every region the same key folder.

The image sets `OPEN_SHEN__CRYPTO__KEYS_DIR` to its community keys. That variable takes
precedence over the TOML file, so `crypto.keys_dir` in a TOML file alone is ignored. The
overrides below mount your folder at `/keys` and point the variable there.

1. Store the folder in a permanent location and make it readable by uid 10001:

   ```sh
   sudo mkdir -p /srv/open-shen
   sudo cp -r my-keys /srv/open-shen/keys
   sudo chown -R 10001 /srv/open-shen/keys
   ```

2. Save the override for your stack as `resources/compose/<stack>-keys.local.yml`, for example
   `infra-keys.local.yml`.

   Infra:

   ```yaml
   x-keys: &keys
       volumes:
           - ${OPEN_SHEN_KEYS:?set OPEN_SHEN_KEYS to the private key folder}:/keys:ro
       environment:
           OPEN_SHEN__CRYPTO__KEYS_DIR: /keys

   services:
       sdk: *keys
       dispatch: *keys
   ```

   A region:

   ```yaml
   x-keys: &keys
       volumes:
           - ${OPEN_SHEN_KEYS:?set OPEN_SHEN_KEYS to the private key folder}:/keys:ro
       environment:
           OPEN_SHEN__CRYPTO__KEYS_DIR: /keys

   services:
       # Every gate needs a line. A gate-2 you add needs its own.
       gate-1: *keys
   ```

   The all-in-one:

   ```yaml
   services:
       open-shen:
           volumes:
               - ${OPEN_SHEN_KEYS:?set OPEN_SHEN_KEYS to the private key folder}:/keys:ro
           environment:
               OPEN_SHEN__CRYPTO__KEYS_DIR: /keys
   ```

   Infra and a region on the same host each need their own file, because each lists different
   services. Every region can share one `region-keys.local.yml`.

3. In the stack's env file, add the folder and append the override:

   ```dotenv
   COMPOSE_FILE=resources/compose/infra-deploy.yml:resources/compose/infra-keys.local.yml
   OPEN_SHEN_KEYS=/srv/open-shen/keys
   ```

4. Apply it with `up -d`, infra first, then every region:

   ```sh
   docker compose --env-file resources/compose/infra.env up -d
   docker compose --env-file resources/compose/eu.env up -d
   ```

If a key override is removed from `COMPOSE_FILE`, the next `up -d` silently restores the
community keys in those services.

## Opening registration

Players can obtain an account in three ways: you create it with the admin CLI, `auto_create`
creates one the first time someone logs in with an unknown name, or they sign up on the
registration page at `/account/register`. [ADMINISTRATION.md](ADMINISTRATION.md#accounts)
compares them. This section opens the page.

The page is closed by default. Opening it requires a Cloudflare Turnstile site key and secret.
sdk refuses to start with registration open and no secret file.

1. In the Cloudflare dashboard, create a Turnstile widget for your domain and copy its site key
   and secret. Widgets are configured per hostname, so set up a domain before you use real keys.

   To try the page before you have your own keys, use Cloudflare's test keys, which pass every
   captcha: site key `1x00000000000000000000AA` and secret
   `1x0000000000000000000000000000000AA`. Replace them with your own before players arrive.

2. Write the secret to a file that only uid 10001 can read. sdk cannot start if it cannot read the
   file:

   ```sh
   printf '%s' '<secret>' | sudo tee /srv/open-shen/turnstile-secret > /dev/null
   sudo chown 10001 /srv/open-shen/turnstile-secret
   sudo chmod 600 /srv/open-shen/turnstile-secret
   ```

3. Save this as `resources/compose/registration.local.yml`:

   ```yaml
   secrets:
       turnstile_secret:
           file: ${TURNSTILE_SECRET_FILE:?set TURNSTILE_SECRET_FILE}

   services:
       sdk:
           secrets: [turnstile_secret]
           environment:
               OPEN_SHEN__SDK__REGISTRATION: open
               OPEN_SHEN__SDK__TURNSTILE__SITE_KEY: ${TURNSTILE_SITE_KEY:?set TURNSTILE_SITE_KEY}
               OPEN_SHEN__SDK__TURNSTILE__SECRET_FILE: /run/secrets/turnstile_secret
   ```

   For the all-in-one, change `sdk:` to `open-shen:`, because its sdk runs inside that
   container.

4. In `infra.env` (or `solo.env`), append the override and add both values:

   ```dotenv
   COMPOSE_FILE=resources/compose/infra-deploy.yml:resources/compose/registration.local.yml
   TURNSTILE_SITE_KEY=<site key>
   TURNSTILE_SECRET_FILE=/srv/open-shen/turnstile-secret
   ```

5. Apply it: `docker compose --env-file resources/compose/infra.env up -d`.

On the all-in-one, use `solo.env` and `all-deploy.yml` in steps 4 and 5 in place of `infra.env`
and `infra-deploy.yml`.

On the all-in-one, the page is at `http://<PUBLIC_IP>:8080/account/register`. On the split
layout, it is at `https://<PUBLIC_DOMAIN>/account/register` with a domain, or
`http://<host>/account/register` without one.

To close the page again, take the override out of `COMPOSE_FILE` and run `up -d`.

To send players to your own account website instead, add two variables to the override's
`environment:` block, next to the three above:

```yaml
OPEN_SHEN__SDK__FRONTEND__FRONTEND_URL: https://account.example.com
OPEN_SHEN__SDK__FRONTEND__CORS_ORIGINS: '["https://account.example.com"]'
```

The page and the client's "Register now" button then redirect to `<frontend_url>/register`. Keep
registration open and Turnstile configured: the website registers players through
`/api/v1/register`, which checks the same captcha and answers `registration_closed` without them.
Add the website's domain to the Turnstile widget's hostnames. `CORS_ORIGINS` lists the origins
the website's pages call the API from; without it, every browser call is refused.
[CONFIGURATION.md](CONFIGURATION.md#the-account-website-sdkfrontend) describes the section.

## HTTPS with a domain

Without a domain, the split layout's Caddy serves plain HTTP on port 80. To serve HTTPS:

1. Point the domain's DNS (an `A` record) at the host's public IP, and wait until it resolves.
2. Keep 80/tcp and 443/tcp open. Caddy uses 80 to redirect to HTTPS and can use it to obtain the
   certificate.
3. Set `PUBLIC_DOMAIN=play.example.com` in `infra.env`.
4. Apply it: `docker compose --env-file resources/compose/infra.env up -d`.
5. Change each player's `config.toml` to `address = "play.example.com"`, `port = 443` and
   `https = true`.

Caddy stores its certificates in the `caddy-data` volume and renews them automatically.

The all-in-one has no proxy and no HTTPS.

With `DISPATCH_DOMAIN` set as well, Caddy serves both domains, and `/server.json` names
`https://<PUBLIC_DOMAIN>` as the sdk and `https://<DISPATCH_DOMAIN>` as dispatch. Point both
domains at the host.

## Cloudflare and an account website

This layout serves the sdk and dispatch on their own domains behind Cloudflare, with a separate
account website that registers players and signs them in. The public demo runs this way, with
the sdk on `sdk.openshen.net`, dispatch on `dispatch.openshen.net` and the website on
`openshen.net`.

The sdk limits sign-in attempts per client address, so every hop in front of it must pass the
player's address on. Two hops need it:

- **Cloudflare.** Caddy believes `CF-Connecting-IP` only from the ranges in `CLOUDFLARE_RANGES`.
  Copy them from <https://www.cloudflare.com/ips-v4> and <https://www.cloudflare.com/ips-v6>,
  separated by spaces. Without them, every player shares the limit of a Cloudflare edge address.
- **The website's server.** It calls the API for its players with exactly one
  `X-Forwarded-For` value, the player's address, and never passes on a value the browser sent.
  Caddy believes it only from `WEBSITE_IP`, and reads it from the right, so an entry in front of
  the player's address is ignored. The website must reach Caddy directly, not through
  Cloudflare: give the website's server a hosts entry that maps the sdk domain to the host's
  public IP, so that HTTPS still validates.

> [!WARNING]
> Without that hosts entry, or with a wrong one, the website's calls go through Cloudflare, which
> reports the website's server as the client. Every web sign-in then shares one address limit,
> and a few failed sign-ins lock every player out of the website. Check it from the website's
> server: `curl -s -o /dev/null -w '%{remote_ip}\n' https://<PUBLIC_DOMAIN>/server.json` must
> print the host's public IP, and `curl -sI https://<PUBLIC_DOMAIN>/server.json` must show no
> `cf-ray` header.

Caddy hands the sdk only the resolved address, so the sdk keeps trusting just the
`OPEN_SHEN_SUBNET` range with `trusted_proxy_count = 1`.

1. Create the website's API key file, one `<name> <key>` pair per line, with a key of 32 to 256
   bytes. Make it readable by uid 10001 only, as for the Turnstile secret:

   ```sh
   printf 'website %s\n' "$(openssl rand -hex 32)" | sudo tee /srv/open-shen/frontend.keys > /dev/null
   sudo chown 10001 /srv/open-shen/frontend.keys
   sudo chmod 600 /srv/open-shen/frontend.keys
   ```

   Give the same key to the website's server, which sends it as `X-Api-Key`.

2. Write the Turnstile secret as in [Opening registration](#opening-registration), step 2. Add the
   website's domain to the widget's hostnames.

3. In `infra.env`, append `website-deploy.yml`, which opens registration and the `/api/v1`
   account API, and set the domains and addresses:

   ```dotenv
   COMPOSE_FILE=resources/compose/infra-deploy.yml:resources/compose/website-deploy.yml
   PUBLIC_DOMAIN=sdk.openshen.net
   DISPATCH_DOMAIN=dispatch.openshen.net
   FRONTEND_URL=https://openshen.net
   FRONTEND_KEY_FILE=/srv/open-shen/frontend.keys
   TURNSTILE_SITE_KEY=<site key>
   TURNSTILE_SECRET_FILE=/srv/open-shen/turnstile-secret
   CLOUDFLARE_RANGES=173.245.48.0/20 103.21.244.0/22 <...the rest of the list>
   WEBSITE_IP=<the website server's outgoing address>
   ```

   `FRONTEND_URL` is the website's origin, without a path or a quote character, because it also
   fills `cors_origins`. A trailing `/` is dropped.

4. In Cloudflare, proxy both sdk and dispatch domains and set the SSL mode to Full (strict).

5. Apply it: `docker compose --env-file resources/compose/infra.env up -d`.

6. Have each player start the game with `--server https://sdk.openshen.net`. Alternatively, set
   `address = "sdk.openshen.net"`, `port = 443` and `https = true` in the player's `config.toml`;
   that client keeps "Register now" in the game's browser.

The client's "Register now" button then opens `<FRONTEND_URL>/register`, and its Google, X and
Facebook buttons open `<FRONTEND_URL>/game-login` in the player's browser.
[CONFIGURATION.md](CONFIGURATION.md#game-sign-in-through-the-website) describes what the
website must do there, including the `callback` check the website must make itself.

`website-deploy.yml` also turns on `external_account_pages`, because the game's own browser cannot
pass Turnstile, so a client started with `--server` opens "Register now" and "Forgot password" in
the player's browser
([CONFIGURATION.md](CONFIGURATION.md#account-pages-in-the-players-browser-sdk-external_account_pages)).

> [!WARNING]
> Cloudflare publishes changes to its ranges rarely, but it does change them. A range missing
> from `CLOUDFLARE_RANGES` collapses the players it carries into one address.

## Adding a region

A region is another region project, with its own env file. The steps below add a region `na`
beside `eu` on the same host.

1. In `infra.env`, add the region to both lists:

   ```dotenv
   REGIONS='["eu", "na"]'
   DISPATCH_REGIONS='{ eu = { title = "Europe", accept_versions = ["7.2", "7.3"] }, na = { title = "America", accept_versions = ["7.2", "7.3"] } }'
   ```

2. Apply it, which restarts sdk and dispatch:

   ```sh
   docker compose --env-file resources/compose/infra.env up -d
   ```

3. Copy `eu.env` to `na.env` and change four lines. Two regions on one host cannot share a host
   port, so the gate and admin ports move up:

   ```dotenv
   REGION=na
   REGION_DB_PASSWORD=<new openssl rand -hex 32>
   GATE_1_PORT=22103
   ADMIN_PORT=22401
   ```

   Keep `OPEN_SHEN_TAG`, `NATS_TOKEN`, `NATS_URL`, `PUBLIC_IP` and `OPEN_SHEN_PACK` as they are.

4. Open 22103/udp to players.

5. Start it:

   ```sh
   docker compose --env-file resources/compose/na.env up -d
   ```

`GATE_ADDRESS` in `infra.env` stays on one region's gate. It is only the address the client asks
for before it logs in. After that, dispatch hands out each region's own gate. To answer that
first request with the new region's own gate, add it to `GATE_ADDRESSES` in `infra.env`:
`GATE_ADDRESSES='{ na = "<PUBLIC_IP>:22103" }'`.

## Adding a game or gate server

A region starts with one game server and one gate. To add more, add a copy of the `game-1` or
`gate-1` service. Each copy needs:

- the next server id (`OPEN_SHEN__SERVER__ID`), so `game-2` is `"2"`;
- for a game, its own tunnel address and network alias (`<region>-game-2`), since gates find it
  by that name;
- for a gate, its own UDP port on the host, advertised with `OPEN_SHEN__GATE__ADVERTISE_PORT`.

For the same reason, `deploy.replicas` does not work here: every replica would receive the same
id, and every gate the same port.

The recommended method is an override that copies the services with `extends`, so the shipped
file stays untouched for the next update. Save this as `resources/compose/scale.local.yml`:

```yaml
services:
    game-2:
        extends: { file: region-deploy.yml, service: game-1 }
        environment:
            OPEN_SHEN__SERVER__ID: "2"
            OPEN_SHEN__GAME__TUNNEL__ADVERTISE: tcp:${REGION}-game-2:22301
        networks:
            open-shen: {}
            region: { aliases: !override ["${REGION}-game-2"] }

    gate-2:
        extends: { file: region-deploy.yml, service: gate-1 }
        ports: !override ["22103:22102/udp"]
        environment:
            OPEN_SHEN__SERVER__ID: "2"
            OPEN_SHEN__GATE__ADVERTISE_PORT: 22103
```

- `!override` replaces a list instead of adding to it, so `game-2` does not also answer to
  `game-1`'s alias and `gate-2` does not try to publish 22102 a second time. It requires Compose
  2.24.4 or newer.
- Pick a gate port no other gate on the host uses. If a second region already took 22103, use the
  next free one, in both lines.
- With private keys, add `gate-2: *keys` to your region keys override.

Then append it to the region's `COMPOSE_FILE`, open the new UDP port, and run `up -d`.

If your Compose is older than 2.24.4, copy the `game-1` or `gate-1` block inside
`region-deploy.yml` instead, with the same changes.

An edit to `region-deploy.yml` must be carried across by hand on every update.

## A second sdk or dispatch

Infra runs one sdk and one dispatch. Both register with every region's node under their server
id, and `infra-deploy.yml` gives both the id `"1"`. The node keeps the newer start of an id, so a
copy started with the same id replaces the original: the original is told that it has been
superseded, and it shuts down. Each copy therefore needs its own `OPEN_SHEN__SERVER__ID`. Save
this as `resources/compose/infra-scale.local.yml`:

```yaml
services:
    sdk-2:
        extends: { file: infra-deploy.yml, service: sdk }
        environment:
            OPEN_SHEN__SERVER__ID: "2"
        networks:
            # Caddy proxies to `sdk`, so the copy answers to that name as well.
            open-shen: { aliases: [sdk] }

    dispatch-2:
        extends: { file: infra-deploy.yml, service: dispatch }
        environment:
            OPEN_SHEN__SERVER__ID: "2"
        networks:
            open-shen: { aliases: [dispatch] }
```

Then append it to `COMPOSE_FILE` in `infra.env` and run `up -d`. Docker's DNS answers `sdk` and
`dispatch` with both containers, so Caddy spreads its connections over the two copies.

- `extends` copies the service as `infra-deploy.yml` defines it, without your other overrides.
  Repeat each override's `sdk` and `dispatch` lines under `sdk-2` and `dispatch-2`: private keys
  (`sdk-2: *keys` and `dispatch-2: *keys` in the keys override), registration and the account
  website. Otherwise the copies answer players differently.
- These limits are counted in infra's JetStream, so they hold across both copies:
  - sdk's sign-in failure limits, `login_failures_per_account` and `login_failures_per_address`,
    in the `global_limits` bucket. An attempt is counted before its password is checked, so
    parallel guesses on both copies share one limit. API-key and game login ticket failures count
    against the address too, but a copy reads them back only after its own failures.
  - The website's register, sign-in, redeem and rename budgets per address, the rename budget per
    account and the registration page's 5 attempts per hour, in the `global_budgets` bucket.
- These are counted by each copy on its own, so two copies allow twice the total. Lower them if
  the total matters:
  - The website's flood guard of 120 requests per address per minute.
  - Dispatch's `cur_region_limit_per_minute` (120 per address) and `cur_region_max_in_flight`.
    A player behind one address asks once per login, so with two dispatch copies the same address
    can make 240 queries a minute. Halve the limit to hold the total.
- While JetStream does not answer within 500 ms, or a bucket is full (`limits_max_bytes`), each
  copy counts the shared limits on its own for the next 5 seconds and logs `limits fell back to
  this sdk's own count`. Its own count includes the attempts it wrote to JetStream before the
  outage, but not the other copy's. A sign-in made on one copy can take up to 2 seconds to free an
  account the other copy refused.
- Each sdk copy orders its own account and setting changes before it announces them, and does not
  order them against the other copy's. Two copies changing the same account or setting at once
  can reach the servers in either order.
- Keep the hosts' clocks in sync, as [Keeping clocks in sync](#keeping-clocks-in-sync) describes
  for more than one sdk.

## A second multi server

A region's multi server splits its mail, social, offline and card duel records into 64 partitions
(`[multi] partitions` in `region-deploy.yml`). Every multi of the region holds a share of them
through leases in the region's JetStream domain, so a copy needs only its own
`OPEN_SHEN__SERVER__ID`. Save this as `resources/compose/multi-scale.local.yml`:

```yaml
services:
    multi-2:
        extends: { file: region-deploy.yml, service: multi }
        environment:
            OPEN_SHEN__SERVER__ID: "2"
```

Then append it to the region's `COMPOSE_FILE` and run `up -d`.

- `region-deploy.yml` points multi at infra's NATS and its JetStream domain `hub`. A region on its
  own leaf ([Regional NATS (leaf nodes)](#regional-nats-leaf-nodes)) points it at the leaf
  instead, and `extends` does not read that override. Repeat the leaf's environment under
  `multi-2`, or the copy holds its leases in another domain's bucket and serves the same
  partitions as the first:

  ```yaml
  services:
      multi-2:
          extends: { file: region-deploy.yml, service: multi }
          environment:
              OPEN_SHEN__SERVER__ID: "2"
              OPEN_SHEN__BROKER__NATS__URLS: '["nats://leaf:4222"]'
              OPEN_SHEN__BROKER__NATS__JETSTREAM_DOMAIN: ${REGION:?set REGION}
  ```

  `docker compose config` shows both multis with the same URL and domain.
- A copy takes its share after about two lease ttls (12 seconds at the default `lease_ttl_ms`).
  The other copies give up the partitions it takes, and serve the rest.
- When a copy dies, the others serve its partitions again within about 15 seconds. Requests to
  those partitions answer as unavailable until then. A copy that stops normally hands its
  partitions over sooner.
- Every copy serves the calendar, the blueprint index and the co-op directory, so a copy that dies
  takes none of them down. Each copy keeps its own co-op directory from the status messages of the
  games. A copy started beside a running one answers co-op queries only after about a minute, the
  time every game takes to publish its status again, or as soon as no other copy answers them. A
  copy that is still starting does not count, so copies restarted together do not wait on each
  other.
- The match pools are split by match id over the same partitions. When a copy dies, the pools it
  held start empty on their new owner. A player queued in one of them is told the match stopped
  within 10 seconds, at the game's next check, and can queue again.
- A stalled copy that resumes cannot overwrite the new owner's records: dbgate stores a record
  only one version past the stored one, so a save made from an older copy is refused.
- `[multi] serve` is refused with leases: a multi that sets it stops at startup. Pins remain for
  the all-in-one and the hub broker.
- The partition count is fixed for the region. To change it, stop every multi of the region, change
  `partitions` and start them again. Card duels in progress do not survive the change.
- The all-in-one and the hub broker have no lease store. There, every partition stays with one
  multi, and a second multi on the same partitions stops at startup.

## A second admin server

A region runs one admin server. A copy needs its own `OPEN_SHEN__SERVER__ID`, because node
refuses a second admin with the same id, and its own port on the host. Save this as
`resources/compose/admin-scale.local.yml`:

```yaml
services:
    admin-2:
        extends: { file: region-deploy.yml, service: admin }
        ports: !override ["127.0.0.1:22401:22400"]
        environment:
            OPEN_SHEN__SERVER__ID: "2"
```

Then append it to the region's `COMPOSE_FILE` and run `up -d`.

- `extends` keeps the `admin-tls` volume, so both copies serve the same certificate and a CLI
  that trusts one trusts the other. Do not give the copy its own volume.
- When both copies start on an empty volume, the first to finish writing generates the pair and
  the other loads it. Neither replaces a pair that already exists.
- A generated certificate is valid for `localhost`, `admin` and `admin-2`. A CLI that reaches a copy
  by its service name (`https://admin-2:22400`) or through the host port (`https://localhost:22401`)
  verifies against the same `--ca` file. The shipped `cli` service targets `https://admin:22400`.
- A third copy, or any other hostname, needs its name in the certificate, which is fixed when the
  pair is generated. Set `OPEN_SHEN__ADMIN__TLS__NAMES: '["localhost", "admin", "admin-2", "admin-3"]'`
  on every admin copy before the first start. A volume that already holds a pair keeps it: stop the
  admins, delete `cert.pem` and `key.pem` from the volume and start them again, then give the CLI
  the new `cert.pem`. A copy whose certificate lacks one of its configured names logs a warning at
  start.
- A load balancer in front of the two ports is optional. Put its hostname in `names` as well.

## Several nodes

A region's node splits its players into 64 partitions by uid (`[node] partitions` in
`region-deploy.yml`). Every node of the region holds a share of them through leases, so a second
node takes half of the logins, transfers and co-op lookups, and a third takes a third. Node keeps
its state in JetStream, in the bucket `<region>_node` (more buckets with `[node] buckets`,
[CONFIGURATION.md](CONFIGURATION.md#node-partitions-node)), so when a node dies the others read its
partitions from the bucket and serve them within about 15 seconds. Servers keep their sessions,
and nobody logs in again. Save this as `resources/compose/node-scale.local.yml`:

```yaml
services:
    node-2:
        extends: { file: region-deploy.yml, service: node }
        environment:
            OPEN_SHEN__SERVER__ID: "2"
```

Then append it to the region's `COMPOSE_FILE` and run `up -d`. Add `node-3` the same way, with
its own id.

- Each copy needs its own `OPEN_SHEN__SERVER__ID`, so each copy answers its own health check.
- `region-deploy.yml` points node at infra's JetStream domain `hub`. A region on its own leaf
  ([Regional NATS (leaf nodes)](#regional-nats-leaf-nodes)) points it at its own domain: repeat
  the leaf's `node` environment under `node-2`, which sets `OPEN_SHEN__BROKER__NATS__URLS` to the
  leaf and `OPEN_SHEN__BROKER__NATS__JETSTREAM_DOMAIN` to the region.
- Game servers, gates, sdk and dispatch need no change: any node takes their requests and passes
  a player's request on to the node holding that player's partition.
- A copy takes its share after about two lease ttls (12 seconds at the default `lease_ttl_ms`,
  [CONFIGURATION.md](CONFIGURATION.md#the-shared-key-value-store-brokernats)). The other copies
  give up the partitions it takes.
- When a copy dies, only the players in its partitions wait: their logins and transfers answer as
  unavailable until another copy serves the partitions, within about 15 seconds. Everyone else
  logs in as usual. A copy that stops normally hands its partitions over sooner.
- A game server reports a logout, an aborted login or a released home without waiting for an
  answer, so a report sent while no copy serves its player's partition is lost. Each copy that
  takes partitions over asks the game servers to send their reports of the last minute again,
  which frees players who logged out during the takeover.
- Every copy keeps the list of servers. The copy holding partition 0 answers the servers'
  registrations and heartbeats, takes silent servers down and announces servers going up and
  down; the other copies follow what it announces. While partition 0 moves, servers keep running
  and only their heartbeat replies wait; the copy that takes it over announces the servers that
  registered or left meanwhile.
- A copy that takes over partitions whose state is gone asks the game servers to report their
  players in those partitions again. Only logins, transfers, home entries and lookups for players
  in those partitions wait, for one recovery window.
- The partition and bucket counts are fixed for the region, and every node must use the same
  ones. A node with other values refuses to start. To change them, stop every node of the
  region, empty its node buckets, change `partitions` or `buckets` and start them again: the game
  servers then report their players again, and logins wait out one recovery window.
- A copy that cannot read the bucket three times in a row gives its leases up for the other
  copies to try. A `meta` key that cannot be read stops the copies with an error naming it:
  delete the key only together with the rest of the bucket, since the copy that serves next
  would otherwise hand out login epochs the game servers already hold.
- Without `jetstream_domain`, and on the hub broker, node keeps its state in memory and serves
  every partition itself. A second node then refuses to start, and a restarted node waits out its
  recovery window while the servers report their players again. The same happens once when the
  bucket is lost.

## A region on another host

A region can run on a different host from infra. Its servers still need infra's NATS, and the
connection between the hosts must use TLS.
[Regional NATS (leaf nodes)](#regional-nats-leaf-nodes) is the shipped way to do this: it
replaces step 3 below with two overrides and a TLS example. Without it, step 3 is left to you.

1. On the new host, unpack the same release's source archive and the pack, and write the region's
   env file as usual, with that host's `PUBLIC_IP`.
2. The region file joins the `open-shen` network, which only the infra project creates. On a host
   without infra, create the network manually:

   ```sh
   docker network create open-shen
   ```

3. Make infra's NATS reachable from the new host **over TLS**, and set the region's `NATS_URL` to
   it. Infra's file does not publish NATS at all, and the shipped files do not set up TLS. The
   servers' broker config takes `urls` and a login
   ([CONFIGURATION.md](CONFIGURATION.md#nats-login-brokernats)), but no option for your own CA, so
   NATS needs a certificate the containers already trust, such as one from a public authority.
4. Open the new host's gate port (`GATE_1_PORT`, UDP) to players.

> [!WARNING]
> Do not publish NATS without TLS. The servers communicate with each other through it, including
> the NATS token and player saves. In plain NATS, anyone on the path can read all of it.

## Regional NATS (leaf nodes)

By default every region uses infra's NATS. For a region on another host, this means every save,
login and heartbeat of the region crosses to infra and back. Two overrides give such a region its
own NATS instead, a leaf node linked to infra's:

- `infra-leaf.yml` opens a leaf node listener on infra's NATS, over TLS, on `NATS_LEAF_PORT`,
  with one login per region.
- `region-leaf.yml` adds a `leaf` NATS to the region, which connects to that listener over TLS.

The region's servers connect to their own `leaf`. Messages between the region's own servers stay
on the region's host: saves, node, multi and the game tunnel requests. Only the messages that name
sdk or dispatch cross the link, along with sdk's and dispatch's own calls to the region. This
setup is recommended for a region on another host, and it is the shipped alternative to step 3
of [A region on another host](#a-region-on-another-host). A region on the same host as infra
gains nothing from it.

Each region logs in as its own user, `leaf_<region>`, with its own password, into a NATS account
of its own. sdk and dispatch sit in a separate account, `infra`. A region's account sees its own
region's messages, the sdk and dispatch calls a region makes and the account and setting change
notices, and nothing else. A host that is taken over can therefore not read or send another
region's traffic.

A region's account reaches only the sdk calls a region needs: token checks, account and setting
reads, the audit log, gacha history links, and its own region's clock and maintenance settings.
sdk also refuses anything else from a region's account, and any call that names another region.

The account calls (creating, banning, unbanning, deleting and reactivating accounts, permission
changes, API keys and other regions' maintenance windows) also reach sdk from a region's account,
but sdk serves them only when an operator account signed them. The admin CLI signs in with
`open-shen-cli login`, and players holding the permission nodes sign their in-game `permission`
commands with their own login. sdk checks the signature, the account's standing and its
permission nodes on each call ([ADMINISTRATION.md](ADMINISTRATION.md#signing-in-as-an-operator)).
The game server's console belongs to no account and cannot make these calls on a leaf region. A
leaf region cannot manage sdk's or dispatch's plugins.

Only the two NATS servers speak across the hosts, so the certificate may come from your own CA.

| Variable | Stack | What it does |
|---|---|---|
| `NATS_LEAF_TLS` | infra, required | Folder holding the listener's `cert.pem` and `key.pem` |
| `NATS_LEAF_USERS` | infra, required | Every leaf region's `REGION:PASSWORD`, separated by commas |
| `NATS_LEAF_BIND` | infra, `0.0.0.0` | The host address the listener is published on |
| `NATS_LEAF_PORT` | infra, `7422` | The listener's TCP port on infra's host |
| `NATS_LEAF_PASSWORD` | region, required | The region's password from `NATS_LEAF_USERS` |
| `NATS_HUB` | region, required | Infra's listener as `HOST:PORT`, the host named in `cert.pem` |
| `NATS_HUB_CA` | region, required | The CA file that signed `cert.pem` |
| `NATS_JS_MAX_FILE` | region, `10G` | The JetStream disk limit of the `leaf` |
| `NATS_JS_MAX_MEMORY` | region, `512M` | The JetStream memory limit of the `leaf` |

`region-leaf.yml` points every server of the region at `nats://leaf:4222` itself, so `NATS_URL`
is not read. `NATS_LEAF_PASSWORD` reaches the leaf as a Compose secret, so
`docker compose config` does not print it.

Each password is lowercase hex of 32 characters or more, from `openssl rand -hex 32`. Infra's NATS
does not start if a pair is malformed, and its log names the pair. The region's `NATS_TOKEN` is
now only the password of its own `leaf`. Give it a new value rather than infra's, so the region's
host never holds infra's password.

`NATS_LEAF_BIND` defaults to every address, since the regions reach the listener from other
hosts. Set it to a private or VPN address of infra's host when the regions reach infra that way.

> [!WARNING]
> Docker writes its own firewall rules for published ports, ahead of ufw and firewalld. A rule in
> either does not close `NATS_LEAF_PORT`. Limit it with `NATS_LEAF_BIND`, or with a firewall in
> front of the host, such as the provider's.

1. Create a certificate for the host name or IP address the regions use to reach infra. Put
   `cert.pem` and `key.pem` in one folder on infra's host.
2. In `infra.env`, append the override, set the folder and give each leaf region a password:

   ```dotenv
   COMPOSE_FILE=resources/compose/infra-deploy.yml:resources/compose/infra-leaf.yml
   NATS_LEAF_TLS=/srv/open-shen/nats-tls
   NATS_LEAF_USERS=eu:<openssl rand -hex 32>,na:<openssl rand -hex 32>
   ```

3. Apply it: `docker compose --env-file resources/compose/infra.env up -d`. This restarts NATS,
   and every connected server reconnects by itself.
4. Open `NATS_LEAF_PORT` (TCP) on infra's host to the region hosts only.
5. On the region's host, follow steps 1, 2 and 4 of
   [A region on another host](#a-region-on-another-host), then add these lines to the region's
   env file:

   ```dotenv
   COMPOSE_FILE=resources/compose/region-deploy.yml:resources/compose/region-leaf.yml
   NATS_TOKEN=<new openssl rand -hex 32>
   NATS_LEAF_PASSWORD=<the eu password from NATS_LEAF_USERS>
   NATS_HUB=infra.example.net:7422
   NATS_HUB_CA=/srv/open-shen/nats-ca.pem
   ```

6. Start the region. `docker compose --env-file resources/compose/<region>.env logs leaf` shows
   `Leafnode connection created` once the link is up.

For a certificate from a public authority, set `NATS_HUB_CA` to the host's system bundle, such as
`/etc/ssl/certs/ca-certificates.crt`.

To add a leaf region later, add its pair to `NATS_LEAF_USERS` and apply infra again. This restarts
infra's NATS, and every server and leaf region reconnects by itself. Removing a pair cuts that
region off.

> [!WARNING]
> The leaf link carries account data and player saves. The overrides accept only TLS for it. Do
> not change the listener or the remote to plain NATS.

### Admin calls to another region

The admin CLI's `--region` sends a call through NATS to another region. A region on its own leaf
can send only to itself, so its admin answers for its own region alone. For a call to another
region, use that region's own admin, or the admin of a region on infra's host, which reaches every
region through infra's NATS. Account commands do not need another region: a leaf region's admin
makes them once the operator has signed in with `open-shen-cli login`.

### When the link is down

The region keeps running on its own NATS. Saves, multi and players already in the game continue.
Anything that needs infra fails until the link returns:

- **Logins.** Dispatch loses the region's gates within about 15 seconds and answers "No gate
  available". A gate cannot verify a login token, and a game cannot read the account, without sdk.
- **Account commands.** `account`, ban, permission and audit commands report that the SDK server
  is unavailable, signed or not. `open-shen-cli login` does not need the link, since it calls sdk
  directly.
- **The rest of sdk.** Settings and the shared clock.
- **Calls into the region.** sdk's gacha history page for the region's players, and admin calls
  to the region from a region on infra's host.
- **Changes made meanwhile.** The notice of a ban or setting change made in infra while the link
  is down is lost, since NATS does not store it. It is not sent again when the link returns.

The link reconnects by itself. sdk and dispatch then register with the region's node again.

## A game or gate on another host

A region's game servers and gates can be spread over several hosts. A server on another host
still needs the region's NATS over TLS, and its own server id in the region.

1. On the new host, follow steps 1 to 3 of [A region on another host](#a-region-on-another-host),
   with a copy of the region's env file in which `PUBLIC_IP` and `NATS_URL` change.
2. On the new host, save the servers it runs as `resources/compose/remote.local.yml`, and append
   it to `COMPOSE_FILE` in that env file. The `main-host` profile keeps every shipped service off
   this host, so `up -d` starts only the copies:

   ```yaml
   x-main-host: &main-host
       profiles: [main-host]

   services:
       db: *main-host
       node: *main-host
       dbgate: *main-host
       game-1: *main-host
       gate-1: *main-host
       multi: *main-host
       admin: *main-host

       game-2:
           extends: { file: region-deploy.yml, service: game-1 }
           ports: ["22302:22301/tcp"]
           environment:
               OPEN_SHEN__SERVER__ID: "2"
               OPEN_SHEN__GAME__TUNNEL__ADVERTISE: tcp:${PUBLIC_IP}:22302
           networks:
               open-shen: {}
               region: { aliases: !override ["${REGION}-game-2"] }
           depends_on: !reset {}

       gate-2:
           extends: { file: region-deploy.yml, service: gate-1 }
           ports: !override ["22103:22102/udp"]
           environment:
               OPEN_SHEN__SERVER__ID: "2"
               OPEN_SHEN__GATE__ADVERTISE_PORT: 22103
           depends_on: !reset {}
   ```

   Keep only the copies this host runs. `!reset` and `!override` require Compose 2.24.4 or newer.
3. A gate reaches a game at the address the game advertises, and a gate on another host cannot
   resolve the `<region>-game-1` names of the main host's network. Every game that a gate on
   another host must reach therefore advertises an address of its own host and publishes its
   tunnel port there, as `game-2` does above. For `game-1`, add an override on the main host:

   ```yaml
   services:
       game-1:
           ports: ["22301:22301/tcp"]
           environment:
               OPEN_SHEN__GAME__TUNNEL__ADVERTISE: tcp:${PUBLIC_IP}:22301
   ```

   With this override, `gate-1` on the main host also reaches `game-1` through `PUBLIC_IP`. That
   fails on a host that cannot reach its own public address, as behind a cloud NAT. A game
   advertises one address, so there is no second one to add. Use one of these instead:

   - Advertise a host name, `tcp:game-1.example.com:22301`, and give `gate-1` on the main host
     `extra_hosts: ["game-1.example.com:host-gateway"]`. It then reaches the published port
     through the host, and the other hosts resolve the name to the public address.
   - Keep `game-1` on its internal alias, and run on the main host only gates whose games sit on
     the main host too. Gates on other hosts then reach `game-2` and later copies only.

4. Open each published tunnel port (TCP) to the hosts that run the region's gates, and each gate
   port (UDP) to players.
5. Start the copies: `docker compose --env-file resources/compose/eu.env up -d`.

- `tcp:` also takes a host name instead of an IP. Gates resolve it again at every dial, so a DNS
  name follows a changed address.
- The tunnel runs TLS, and a game accepts a tunnel only with a single-use ticket that the gate
  obtained through NATS. Keep the port closed to everyone else regardless.
- When a gate cannot reach a game, node pings the game through NATS before it takes the game down
  and removes its players. It sends up to `[node] probe_attempts` pings (3 by default), each
  waiting `probe_timeout_ms` (2000 by default). On a slower link between hosts, raise the timeout
  on node with an override, such as `OPEN_SHEN__NODE__PROBE_TIMEOUT_MS: 3000`. The attempts times
  the timeout must stay under `server_ttl_ms` (15000 by default), or node refuses to start.

## Server-to-server security

- **NATS.** The split stacks connect every server through NATS, as user `open_shen` with
  `NATS_TOKEN` as the password. NATS traffic inside one host's Docker network is not encrypted.
  This is acceptable on one host, and it is the reason a region on another host needs NATS with
  TLS.
- **The game tunnel.** The tunnel between a gate and a game server always runs TLS when it crosses
  TCP, with no certificate files to manage.
- **The admin server.** Each region's admin server speaks gRPC over TLS and is published on the
  host's `127.0.0.1` only. [ADMINISTRATION.md](ADMINISTRATION.md#the-admin-cli) covers reaching
  it.

## Keeping clocks in sync

Keep every host's clock synchronized with NTP or chrony.

> [!WARNING]
> Open Shen orders events by wall clock, and a clock that runs behind causes failures that appear
> unrelated:
>
> - Node orders logins from the wall clock when it starts without its stored state: on the hub
>   broker, without `jetstream_domain`, or after its bucket is lost. A node started that way on a
>   clock more than about 71 minutes behind the one it replaces refuses every login epoch its game
>   servers re-announce, so they kick everyone.
> - Node stores the end of each pending login and login hold as a wall-clock time. A node that
>   takes a partition over on a clock that differs from the previous holder's ends them early or
>   late by that difference.
> - A server restarted within node's 15 second server TTL is told it has been superseded and
>   shuts down if its clock is behind its dead process's clock.
> - sdk hosts count too. With more than one sdk instance, gates and game servers order account
>   changes (bans, deletes, permission changes) by the stamp each instance writes from its own
>   clock.

## Updating

Servers of different builds work together, so you can update one region at a time. The release
that moves NATS to the `open_shen` user is the exception:
[Moving to the NATS user login](#moving-to-the-nats-user-login) covers it.

1. Read the new release's notes. If its compose files changed, unpack its source archive and copy
   your `resources/compose/*.env` and `*.local.yml` files into the new `resources/compose/`. Run
   the rest from the new folder. The project names do not change, so the volumes carry over.
2. In every env file, change `OPEN_SHEN_TAG` to the new tag.
3. Update each region, then infra. Infra keeps running while the regions update:

   ```sh
   docker compose --env-file resources/compose/eu.env pull
   docker compose --env-file resources/compose/eu.env up -d
   docker compose --env-file resources/compose/infra.env pull
   docker compose --env-file resources/compose/infra.env up -d
   ```

The servers and the resource pack can be updated in either order. While one of them is older, the
game server starts, but a mode whose tables do not fit it stays closed, and the game server's log
names the mode and the release its pack comes from:

```text
the Imaginarium Theater stays closed: the resource pack built <time> does not fit this server.
```

> [!WARNING]
> Update through `docker compose` only. Each server reads its configuration from a Compose
> `configs:` entry, which Compose writes into the container when it creates it. A tool that
> recreates containers by itself, such as Watchtower, starts the new container without that file,
> and the server stops at startup with `config: read /etc/open-shen/open-shen.toml: No such file or
> directory`. To update on a schedule, run the two commands above from a timer instead.

MongoDB deployments: a release that adds a migration stamps the database, and a dbgate older than
the stamp refuses to start. Upgrade every dbgate before restarting any of them.

A release that adds a broker subject to dbgate needs dbgate updated before the servers that call it.
The blueprint share code release is one: update dbgate before multi, because an older dbgate does
not serve `multi.create` and a blueprint publish fails until it is replaced.

The release that moves multi to leases needs every multi of a region stopped before the new image
starts, because an older multi takes no part in the leases and would serve the same partitions.
Update dbgate before multi: an older dbgate accepts a save at or above the stored version and
deletes without checking it, and the new dbgate refuses an older multi's deletes, which then log a
warning and leave their records in place. It
also raises the region stack to 64 partitions, so card duels in progress end. A multi on a NATS
server you run yourself needs `[broker.nats] jetstream_domain` set, as
[CONFIGURATION](CONFIGURATION.md#the-shared-key-value-store-brokernats) describes.

The release that serves the calendar, the blueprint index and the co-op directory on every multi
needs every multi of a region stopped before the new image starts, as the lease release did. Update
the games with it: a newer game sends each match request to the partition of its match id, and an
older game sends them all to partition 0, where multi refuses every match that belongs to another
partition.

The release that splits node into partitions needs every node of a region stopped before the new
image starts. An older node holds the whole region alone and serves every player, so beside a
newer node the same players would be served twice; a newer node that finds an older one running
refuses to serve and stops with an error saying so. An older node that crashed rather than
stopped keeps its lease until the lease expires, so wait `[broker.nats] lease_ttl_ms` (6 seconds
by default) after it died before starting the new image. Update the games with it: a newer node
asks games to report the players of a partition whose state it lost, and only a newer game
answers. The older node's player, home and hold keys (`online.*`, `home.*` and `hold.*`, with no
partition prefix) stay in the bucket unused; they are harmless, and go when the bucket is
emptied.

The all-in-one uses the same two commands with `solo.env`. Volumes survive both, so databases,
the admin certificate and Caddy's certificates are preserved.

### Moving from the single image

Releases before the per-server images ran every service from one image named by
`OPEN_SHEN_IMAGE`. The compose files no longer read that variable. In every env file:

1. Delete the `OPEN_SHEN_IMAGE` line.
2. Set `OPEN_SHEN_TAG` to the release version, such as `0.1.0`.
3. If you run a fork, set `OPEN_SHEN_REGISTRY` to `ghcr.io/<owner>`, with `<owner>` in lower case.
   Without it, the compose files pull the upstream images, not your own.

Only releases published with per-server images work with the new compose files. A tag from before
that change has no `open-shen/<server>` images, so `docker compose pull` fails on it.

### Moving to the NATS user login

Earlier releases logged in to NATS with `NATS_TOKEN` as a token. This release logs in as user
`open_shen`, with `NATS_TOKEN` as the password. Old images refuse the new `user` setting, and old
NATS configs accept only the token, so old and new stacks cannot run together. Update everything
at once:

1. Stop every region, then infra, as [Stopping and start order](#stopping-and-start-order)
   describes.
2. In every stack, update the compose files and `OPEN_SHEN_TAG` as steps 1 and 2 of
   [Updating](#updating) describe, then run `docker compose --env-file <env> pull`.
3. Start infra first, so its NATS is up, then every region.

### Publishing the images

Maintainers and forks: pushing a `v*.*.*` tag runs `image.yml`, which pushes the ten packages
(`sdk`, `dispatch`, `node`, `dbgate`, `game`, `gate`, `multi`, `admin`, `cli` and `bin`) to
`ghcr.io/<owner>/open-shen/<server>`. GitHub creates each new package as private. Until its
visibility is set to Public, anonymous pulls, including from the default registry, are refused.
After the first publish, open each package's settings under the owner's Packages page and change
its visibility to Public. Later tags keep that setting.

## Stopping and start order

```sh
docker compose --env-file resources/compose/eu.env stop
docker compose --env-file resources/compose/infra.env stop
```

`stop` gives each server 100 seconds to save every player and shut down cleanly before Docker
kills it. `down` does the same, then removes the containers.

> [!IMPORTANT]
> Order matters. Stop or `down` every region before infra, and start infra before every region:
>
> - A region's game servers save players through NATS. If infra's NATS is already gone, they lose
>   unsaved progress. A region on `region-leaf.yml` saves through its own `leaf`, so its saves do
>   not depend on infra.
> - Infra's `down` cannot remove the `open-shen` network while a region is still on it.

> [!WARNING]
> `down -v` deletes the volumes, and the volumes are your databases: the accounts Postgres in
> infra, each region's Postgres, and the all-in-one's SQLite files. It also deletes the admin
> server's certificate and Caddy's certificates. Do not add `-v` unless you intend to wipe the
> server.

## Backups

Dump the accounts database and every region's database with `pg_dump`. Both are safe to run
while the server is up:

```sh
docker compose --env-file resources/compose/infra.env \
    exec -T accounts-db pg_dump -U open_shen accounts > accounts.sql
docker compose --env-file resources/compose/eu.env \
    exec -T db pg_dump -U open_shen region > eu.sql
```

> [!WARNING]
> The all-in-one's SQLite files are only safe to copy while the server is stopped.

The files are stored in the `open-shen-solo_data` volume:

```sh
docker compose --env-file resources/compose/solo.env stop
docker run --rm -v open-shen-solo_data:/data:ro -v "$PWD":/backup debian:trixie-slim \
    tar -czf /backup/open-shen-data.tar.gz -C /data .
docker compose --env-file resources/compose/solo.env start
```

### Restoring

A dump recreates every table, so load it into an empty database, such as a new install or one
wiped with `down -v`. Start only the database, load the dump, then start the rest:

```sh
docker compose --env-file resources/compose/infra.env up -d accounts-db
docker compose --env-file resources/compose/infra.env \
    exec -T accounts-db psql -U open_shen accounts < accounts.sql
docker compose --env-file resources/compose/infra.env up -d
```

A region is the same with its `db`:

```sh
docker compose --env-file resources/compose/eu.env up -d db
docker compose --env-file resources/compose/eu.env \
    exec -T db psql -U open_shen region < eu.sql
docker compose --env-file resources/compose/eu.env up -d
```

For the all-in-one, unpack the archive into the volume while the server is stopped:

```sh
docker compose --env-file resources/compose/solo.env stop
docker run --rm -v open-shen-solo_data:/data -v "$PWD":/backup debian:trixie-slim \
    tar -xzf /backup/open-shen-data.tar.gz -C /data
docker compose --env-file resources/compose/solo.env start
```

For databases that must survive the loss of a host, and for continuous backups, see
[DATABASE_HA.md](DATABASE_HA.md).

## Logs and metrics

### Health

Every server container in the split stacks has a health check, and `ps` shows it. The game server
only reports healthy once it has loaded the pack, which takes some time on a cold start. The
all-in-one has no health check. Follow its log until it shows `game serving tunnels at`.

### Logs

Follow one service with:

```sh
docker compose --env-file resources/compose/eu.env logs -f game-1
```

`RUST_LOG` in the env file sets the detail. Change it, then run `up -d`. For a log collector,
switch the servers to one JSON object per line with `OPEN_SHEN__LOGGING__FORMAT=json`, in an
override such as:

```yaml
x-json: &json
    environment:
        OPEN_SHEN__LOGGING__FORMAT: json

services:
    node: *json
    dbgate: *json
    game-1: *json
    gate-1: *json
    multi: *json
    admin: *json
```

For infra, list `sdk` and `dispatch`. For the all-in-one, list `open-shen`.

### Metrics

Every server serves Prometheus metrics at `/metrics` on port 9464 inside its
container ([CONFIGURATION.md](CONFIGURATION.md#metrics-metrics)). No compose file publishes it.
Either attach your Prometheus to the `open-shen` network, or publish the port of the services you
scrape in an override. On the network, scrape region servers by container name, for example
`open-shen-eu-game-1-1`. Service names like `game-1` repeat in every region.
