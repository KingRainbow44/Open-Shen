# Troubleshooting

This page lists fixes for failed logins and servers that will not start, on the all-in-one and on
the compose stacks. Each heading is a symptom; work through its checks in order.

## First, turn up the log

Most of the cases below are easier to diagnose with more detail in the server log. `RUST_LOG`
accepts the standard filter syntax, so the log level can be raised for one server at a time:

| Where the client stops | Filter |
|---|---|
| The login itself: account and token problems | `RUST_LOG=open_shen_sdk=debug` |
| The region list | `RUST_LOG=open_shen_dispatch=debug` |
| After the door screen | `RUST_LOG=open_shen_gate=debug,open_shen_game=debug` |

For the release's all-in-one binary, set the variable in the shell before starting the server. In
a production stack, set `RUST_LOG` in the stack's env file, then run `up -d` with that env file so
every server applies it ([DEPLOYING.md](DEPLOYING.md#logs)). The development stack reads it from
the shell that runs `docker compose up`.

On the client side, the patch writes `open-shen-patch.log` next to the game executable. The log
states which server the patch is pointed at, and whether `config.toml` loaded
([CLIENT.md](CLIENT.md)).

## Every login is refused right after the server starts

The server is most likely still loading the resource pack. It refuses logins until loading
finishes, which takes some time on a cold start.

- **The all-in-one:** wait for the following line in the log. The all-in-one compose has no health
  check, so follow its log with `docker compose --env-file resources/compose/solo.env logs -f open-shen`.

  ```
  game serving tunnels at ...
  ```

- **A split stack:** run `docker compose --env-file resources/compose/<region>.env ps` and wait
  for `game-1` to show healthy.

If the server never becomes ready, read the game server's log. A missing or incorrect pack stops
it at startup.

## The client stops right after the password login, with the Start button grey

sdk refused the login because the client's `x-rpc-device_id` header never arrived. sdk's log
warns that a login was refused without it.

This happens when a proxy in front of sdk drops headers with an underscore in the name. Configure
the proxy to pass them:

- **Caddy 2.11:** add `expected_underscore_headers x-rpc-device_id` to the `servers` block of the
  global options. The Caddy configuration in the infra compose file already includes it. The
  all-in-one runs no Caddy.
- **nginx:** set `underscores_in_headers on`.

## The client never reaches your gate, and sdk answers 404 to the gate lookup

When `[sdk] gate_address` is unset, sdk answers the 7.2 client's gate lookup with 404, and the
client falls back to its built-in official addresses.

Set `gate_address` to `ip:port`, using the IP and UDP port on which players reach your gate. For
example: `192.168.1.20:22102`. It should match the gate's `advertise_host` and port.

The compose files set this value automatically: the dev and all-in-one compose files from
`PUBLIC_IP`, and the deployment from `GATE_ADDRESS` ([DEPLOYING.md](DEPLOYING.md)).

## The client stays on the region list

Dispatch has no live gate to offer for the region, or does not know the region at all.

1. Check that the region's servers are running. In a split stack, run
   `docker compose --env-file resources/compose/<region>.env ps`.
2. In a deployment, check that the region is listed in `DISPATCH_REGIONS`. Dispatch ignores a
   region it has no entry for.

## The client stops at the door screen

Dispatch handed out a gate address the client cannot reach. There are two common causes.

### The advertised address is wrong

- In the all-in-one, `[gate] advertise_host` must be the IP on which players reach your machine.
  The example file sets `127.0.0.1`, which only works on that one machine.
- In a compose stack, `PUBLIC_IP` must be that IP.

In both cases the value must be an IP address, not a host name. See "Letting friends on your
network join" in [QUICK_START.md](QUICK_START.md).

### UDP is blocked

The gate uses UDP port 22102 by default.

> [!WARNING]
> A firewall rule or port forward that covers TCP only lets the client through every login
> screen, after which it fails at this point.

Open UDP 22102 and the port of every additional gate on the host's firewall. Forward them on your
router if players connect from outside your network.

## The client gets past the door, then disconnects

The gate reached no game server.

1. Check the game server's health and its log.
2. Make sure the pack is at the location the configuration specifies. A missing or incorrect pack
   stops the game server at startup.

## Everyone gets kicked at once, or a server shuts down saying it was superseded

Check that every host's clock is synchronised with NTP or chrony. A clock that runs behind causes
this. [Keeping clocks in sync](DEPLOYING.md#keeping-clocks-in-sync) lists the cases.

## sdk, dispatch or gate stops at startup after you add private keys

The containers run as uid 10001, and that user must be able to read your key folder. If it cannot,
the server stops at startup with a line such as `reading <path>: Permission denied`.

1. Give uid 10001 read access to the folder and every file in it:

   ```sh
   sudo chown -R 10001 /path/to/your/keys
   sudo chmod -R u+rX /path/to/your/keys
   ```

2. Check that the path set as `OPEN_SHEN_KEYS` is absolute and exists.

> [!WARNING]
> A compose file that mounts keys must be passed on every command. An `up` without it silently
> restores the community keys ([DEV_SETUP.md](DEV_SETUP.md), [DEPLOYING.md](DEPLOYING.md)).

## Compose refuses to start the stack

If Compose stops with `required variable X is missing a value`, the env file has no value for
`X`. Set the value, then run the command again with `--env-file` pointing at that file.

If Compose rejects `content` under `configs`, its version is older than 2.23.1 and does not
support inline configs. Update Docker Compose; `docker compose version` shows the installed
version.

## `game-1` never shows healthy

The game server runs as uid 10001 and must be able to read the pack. If the pack folder is
readable only by your user, `game-1` stops at startup and never reports healthy. Make the pack
readable by everyone:

```sh
sudo chmod -R a+rX /srv/open-shen/pack
```

Then run `up -d` again. `docker compose --env-file resources/compose/<region>.env logs game-1`
shows why it stopped.

## A port is already in use

Docker refuses to start a container whose host port is held by another program, with an error
such as `port is already allocated` or `address already in use`. Find the program with
`sudo ss -lntup | grep <port>` and stop it. In a region, `GATE_1_PORT` and `ADMIN_PORT` move the
host side of those ports instead.
