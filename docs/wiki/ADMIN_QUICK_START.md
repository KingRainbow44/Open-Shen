# Administrator Quick Start

This page is for server administrators who run Open Shen in Docker on a Linux host for other
players. For individual users, see [Quick Start](QUICK_START.md) instead.

[DEPLOYING.md](DEPLOYING.md) is the reference behind every step on this page.
[ADMINISTRATION.md](ADMINISTRATION.md) covers operating the server once it is running.

## What you need

- **An x86-64 Linux host.** The published image is built for x86-64 only.
- **Docker Engine with Compose 2.23.1 or newer.** Install it from
  <https://docs.docker.com/engine/install/>. The scaling snippet in [DEPLOYING.md](DEPLOYING.md)
  requires 2.24.4 or newer. Check the version with `docker compose version`.
- **The release's source archive.** On the Open Shen release page, download "Source code
  (tar.gz)" and unpack it. Its `resources/` folder holds the compose files and the example
  configuration the all-in-one mounts. Every command on this page runs from the folder the archive
  unpacks to.
- **The resource pack.** Download the 7.2.0 pack from the `Open-Shen-Resources` releases and unzip
  it. The compose files mount it as a folder, so use the unpacked folder that holds `pack.toml`,
  not the `.zip`.
- **The image tag.** Each release publishes one image per server,
  `$OPEN_SHEN_REGISTRY/open-shen/<server>:<version>`, and the all-in-one as
  `$OPEN_SHEN_REGISTRY/open-shen/bin:<version>`. The compose files pick the right image for each
  service, so you only set the tag. `OPEN_SHEN_REGISTRY` holds the registry and owner and
  defaults to `ghcr.io/kingrainbow44`. To pull from a fork, set it to `ghcr.io/<owner>`, with
  `<owner>` in lower case.

Every image has three kinds of tag:

| Tag | Points at |
|---|---|
| `0.1.0` | Exactly that release. Use this one, so an update only happens when you change it. |
| `0.1` | The newest patch release of 0.1. |
| `latest` | The most recently pushed release tag that is not a pre-release. |

> [!IMPORTANT]
> Tags have no `v` prefix: the tag is `0.1.0`, not `v0.1.0`. Because `latest` moves whenever a
> release is pushed, pin a version in production.

## Pick a layout

Open Shen can run in two layouts. Choose one before you start, because they do not share data.

| | All-in-one | Split: infra plus regions |
|---|---|---|
| For | One host, a small server, trying it out | Real players, more than one region or host |
| Runs | Every server in one container | Every server in its own container |
| Databases | SQLite files in a Docker volume | Postgres, one for accounts and one per region |
| Messaging | In process | NATS |
| HTTP | Plain HTTP on port 8080 | Caddy on 80 and 443, HTTPS once you set a domain |
| Compose files | `all-deploy.yml` | `infra-deploy.yml`, then `region-deploy.yml` once per region |

If you are unsure, start with the all-in-one.

You can move to the split layout later, but accounts and player data do not carry across
automatically.

## How the commands work

Each stack reads its settings from an env file that you write in `resources/compose/`.

The first line of each env file sets `COMPOSE_FILE` to the compose file it drives, with paths
relative to the folder the command runs from. As a result, every command takes the env file as its
only argument:

```sh
docker compose --env-file resources/compose/solo.env up -d
docker compose --env-file resources/compose/solo.env ps
docker compose --env-file resources/compose/solo.env logs -f
```

> [!IMPORTANT]
> Run these commands from the root of the unpacked source archive. From any other folder, the
> paths in `COMPOSE_FILE` do not resolve.

## Ports

Open these ports to players in everything between them and the host: your cloud provider's
firewall, your router's port forwards and the host's own firewall.

| Port | What | Open it to players |
|---|---|---|
| 8080/tcp | The all-in-one's HTTP side (login, region list) | yes, all-in-one only |
| 80/tcp, 443/tcp | The split layout's Caddy proxy (443 only with a domain) | yes, split only |
| 22102/udp | The first gate, where the game itself connects | yes |
| 22103/udp and up | More gates, or a second region's gate on one host | yes, once added |
| 9464/tcp | Every server's Prometheus metrics, inside its container | no |
| 4222/tcp, 8222/tcp | NATS and its monitoring | no |
| 5432/tcp | Postgres | no |
| 22301/tcp | The tunnel between gates and game servers | no |
| 22400/tcp | Each region's admin server, published on `127.0.0.1` only | no |

The compose files publish none of the "no" ports, so there is nothing to close.

> [!WARNING]
> The gates use UDP. A firewall rule or port forward that covers TCP only lets the client through
> the login screens, after which the game connection fails. If players are stuck at that point,
> check this first.

## Walkthrough: the all-in-one

1. Unpack the source archive and change into its folder:

   ```sh
   tar -xzf Open-Shen-0.1.0.tar.gz
   cd Open-Shen-0.1.0
   ```

   The archive's name depends on the release. Use the name of the file you downloaded.

2. Store the unpacked pack in a permanent location and make it readable by everyone. This page
   uses `/srv/open-shen/pack/7.2`. The container runs as uid 10001, not as your user:

   ```sh
   sudo mkdir -p /srv/open-shen/pack
   sudo unzip 7.2.0.zip -d /srv/open-shen/pack/7.2
   sudo chmod -R a+rX /srv/open-shen/pack
   ls /srv/open-shen/pack/7.2/pack.toml
   ```

   If `ls` cannot find `pack.toml`, the zip unpacked into a subfolder. Use that subfolder instead.

3. Generate the admin token. It must be at least 32 bytes long, and this command prints exactly 32:

   ```sh
   openssl rand -base64 24
   ```

4. Create `resources/compose/solo.env` with the following content, filling in your values:

   ```dotenv
   # The stack this file drives, relative to the folder you run docker compose from.
   COMPOSE_FILE=resources/compose/all-deploy.yml

   # The published image tag. Pin an exact version.
   OPEN_SHEN_TAG=0.1.0

   # Absolute path to the unpacked pack, the folder holding pack.toml.
   OPEN_SHEN_PACK=/srv/open-shen/pack/7.2

   # The IP players reach this host on. An IP, not a host name.
   # Use 127.0.0.1 to try it from a client on this host only.
   PUBLIC_IP=203.0.113.7

   # The admin token from step 3.
   ADMIN_TOKEN=

   # Log detail. info is the default; debug shows more.
   RUST_LOG=info
   ```

   The file holds the token, so restrict its permissions:

   ```sh
   chmod 600 resources/compose/solo.env
   ```

5. Open 8080/tcp and 22102/udp to players (see [Ports](#ports)).

6. Pull the image and start the server:

   ```sh
   docker compose --env-file resources/compose/solo.env pull
   docker compose --env-file resources/compose/solo.env up -d
   ```

7. Follow the log until the server is ready:

   ```sh
   docker compose --env-file resources/compose/solo.env logs -f open-shen
   ```

   The first start loads the pack, which takes some time. Logins are refused until the log shows
   `game serving tunnels at`. Press Ctrl+C to stop following the log. The server keeps running.

   This container has no health check, so `ps` only ever shows it as `Up`.

8. Create your administrator account. The password is read from stdin as one line, never from an
   argument:

   ```sh
   printf '%s\n' 'a long password' | docker compose --env-file resources/compose/solo.env \
       exec -T open-shen open-shen-cli account create admin --permissions '*'
   ```

   This stack forces `auto_create` off, so typing a new name at the login screen does not create
   an account. Every account comes from this command, or from the registration page once it is
   open ([DEPLOYING.md](DEPLOYING.md#opening-registration)).

9. Point the patched client at the server. [CLIENT.md](CLIENT.md) describes how to install the
   patch. In each player's `config.toml`, set:

   ```toml
   address = "203.0.113.7"
   port = 8080
   https = false
   ```

   `address` can also be a host name whose DNS points at the host.

10. Verify the deployment. List the running servers:

    ```sh
    docker compose --env-file resources/compose/solo.env \
        exec open-shen open-shen-cli server list
    ```

    Then start the game and log in as `admin` with the password from step 8.

## Walkthrough: infra plus regions

This layout runs two kinds of Compose project: the global one (`infra-deploy.yml`) and one per
region (`region-deploy.yml`). This walkthrough sets up one region named `eu` on the same host.

1. Unpack the source archive and change into its folder, as in step 1 of the all-in-one.

2. Store the unpacked pack in a permanent location readable by uid 10001, as in step 2 of the
   all-in-one.

3. Generate the secrets in hex. The token and passwords are placed in URLs, and symbols such as `/`
   and `@` break URLs:

   ```sh
   openssl rand -hex 32    # NATS_TOKEN
   openssl rand -hex 32    # ACCOUNTS_DB_PASSWORD
   openssl rand -hex 32    # REGION_DB_PASSWORD
   openssl rand -base64 24 # ADMIN_TOKEN, 32 bytes or more
   ```

4. Create `resources/compose/infra.env`:

   ```dotenv
   # The stack this file drives, relative to the folder you run docker compose from.
   COMPOSE_FILE=resources/compose/infra-deploy.yml

   # The published image tag. Every region uses the same one.
   OPEN_SHEN_TAG=0.1.0

   # Hex from step 3. Every region's env file repeats NATS_TOKEN.
   NATS_TOKEN=
   ACCOUNTS_DB_PASSWORD=

   # Every region you'll run, as TOML. Lowercase letters and digits, starting with a letter.
   REGIONS='["eu"]'
   DISPATCH_REGIONS='{ eu = { title = "Europe", accept_versions = ["7.2", "7.3"] } }'

   # The gate the 7.2 client is told about before it logs in: one region's PUBLIC_IP:GATE_1_PORT.
   GATE_ADDRESS=203.0.113.7:22102

   # A domain whose DNS points here gets a certificate and HTTPS on 443. Empty serves HTTP on 80.
   PUBLIC_DOMAIN=

   # Change it only if it clashes with a network already on the host.
   OPEN_SHEN_SUBNET=172.30.0.0/16

   RUST_LOG=info
   ```

5. Create `resources/compose/eu.env`. The file name is your choice. Naming it after the region
   keeps the setup readable:

   ```dotenv
   # The stack this file drives, relative to the folder you run docker compose from.
   COMPOSE_FILE=resources/compose/region-deploy.yml

   # The same image tag as infra.env.
   OPEN_SHEN_TAG=0.1.0

   # Lowercase letters and digits, starting with a letter, listed in infra.env's REGIONS and
   # DISPATCH_REGIONS.
   REGION=eu

   # infra.env's token. The URL is infra's NATS; leave it as is on the same host.
   NATS_TOKEN=
   NATS_URL=nats://nats:4222

   # Hex from step 3.
   REGION_DB_PASSWORD=

   # Absolute path to the unpacked pack, the folder holding pack.toml.
   OPEN_SHEN_PACK=/srv/open-shen/pack/7.2

   # The IP players reach this host on, and the UDP port this region's first gate publishes.
   PUBLIC_IP=203.0.113.7
   GATE_1_PORT=22102

   # The admin token from step 3. The region refuses to start without it.
   ADMIN_TOKEN=

   # The admin server's loopback port. Each region on one host needs its own.
   ADMIN_PORT=22400

   RUST_LOG=info
   ```

   Restrict the permissions of both files:

   ```sh
   chmod 600 resources/compose/infra.env resources/compose/eu.env
   ```

6. Open 80/tcp, 443/tcp and 22102/udp to players (see [Ports](#ports)).

   If you set `PUBLIC_DOMAIN`, point the domain's DNS at the host first. Otherwise, Caddy cannot
   obtain a certificate.

7. Start the global stack first. A region started before it fails:

   ```sh
   docker compose --env-file resources/compose/infra.env pull
   docker compose --env-file resources/compose/infra.env up -d
   docker compose --env-file resources/compose/infra.env ps
   ```

   Repeat `ps` until `nats`, `accounts-db`, `sdk` and `dispatch` show `(healthy)`. `proxy` has no
   health check and shows `Up`.

8. Start the region:

   ```sh
   docker compose --env-file resources/compose/eu.env pull
   docker compose --env-file resources/compose/eu.env up -d
   docker compose --env-file resources/compose/eu.env ps
   ```

   Every service should reach `(healthy)`. `game-1` takes the longest, because it only reports
   healthy once it has loaded the pack, and `gate-1` waits for it.

9. Create your administrator account through the region's `cli` service. The password is read
   from stdin as one line, never from an argument:

   ```sh
   printf '%s\n' 'a long password' | docker compose --env-file resources/compose/eu.env \
       run --rm -T cli account create admin --permissions '*'
   ```

   This account can log in to every region.

10. Point the patched client at the server. [CLIENT.md](CLIENT.md) describes how to install the
    patch. In each player's `config.toml`, with a domain:

    ```toml
    address = "play.example.com"
    port = 443
    https = true
    ```

    Without a domain:

    ```toml
    address = "203.0.113.7"
    port = 80
    https = false
    ```

11. Verify the deployment. sdk should answer through the proxy (use `https://` and your domain if
    you set one):

    ```sh
    curl -fsS -o /dev/null -w '%{http_code}\n' http://203.0.113.7/healthz
    ```

    The command prints `200`. Then list the region's servers:

    ```sh
    docker compose --env-file resources/compose/eu.env run --rm cli server list
    ```

    Finally, start the game and log in as `admin`.

## What next

- To let players sign up, read [Opening registration](DEPLOYING.md#opening-registration).
- To use your own encryption keys instead of the community set, read
  [Private keys](DEPLOYING.md#private-keys).
- For a second region, more game servers or a region on another host, read
  [DEPLOYING.md](DEPLOYING.md).
- For permissions, maintenance windows and the audit log, read
  [ADMINISTRATION.md](ADMINISTRATION.md).
- For problems, read [TROUBLESHOOTING.md](TROUBLESHOOTING.md).
