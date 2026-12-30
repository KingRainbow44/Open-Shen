# Configuration

Every Open Shen server reads one TOML document: a configuration file with environment variables
applied on top. `resources/open-shen.example.toml` lists every section with a short comment on
each setting. This page covers where the file is read from, environment overrides, and the
settings that need more explanation than a comment.

## Where the file comes from

The server checks three sources and uses the first that applies:

1. `--config <path>` on the command line.
2. The `OPEN_SHEN_CONFIG` environment variable.
3. `open-shen.toml` in the folder the server is started from.

A file named by `--config` or `OPEN_SHEN_CONFIG` must exist. If it does not, the server stops
with a read error.

Only the default `./open-shen.toml` may be missing. The document then starts empty and every
value comes from the environment.

The startup log states which case applied: `config from <path>`, or
`no config file, environment only`.

## Overriding settings with environment variables

A variable named `OPEN_SHEN__<SECTION>__<KEY>` sets one key of the document, on top of the file:

| Variable | Sets |
|---|---|
| `OPEN_SHEN__SERVER__ID=2` | `id = 2` in `[server]` |
| `OPEN_SHEN__GAME__RUNTIME__TICK_HZ=20` | `tick_hz = 20` in `[game.runtime]` |
| `OPEN_SHEN__METRICS__LISTEN=0.0.0.0:9465` | `listen = "0.0.0.0:9465"` in `[metrics]` |

### How the name is read

- The prefix is exactly `OPEN_SHEN__`: upper case, followed by two underscores.
  `open_shen__server__id` is ignored. `OPEN_SHEN_CONFIG` has one underscore; it is the file path
  and is never an override.
- The rest of the name is split on double underscores, and each part is converted to lower case.
  Single underscores remain inside a key, so `TICK_HZ` is `tick_hz`.
- Tables that do not exist yet are created. A variable whose path passes through a key that holds
  a plain value instead of a table is an error.

### When two variables touch the same key

- Variables are applied in name order, so a longer path takes precedence over a table set by a
  shorter one. With `OPEN_SHEN__METRICS='{ enabled = true, listen = "0.0.0.0:9464" }'` and
  `OPEN_SHEN__METRICS__LISTEN=0.0.0.0:9465` both set, the server listens on port 9465.
- Two variables that differ only in case name the same key, and the server refuses to start. It
  also refuses a `.` inside a part, as in `OPEN_SHEN__DB.PORT__X`.

### Secrets stay out of the log

Values may be secrets, so the server never logs them. The startup log lists only the keys the
environment set, for example `set from the environment: server.id, metrics.listen`. A section that
fails to load because of an environment value is reported by its name only.

For this reason, store passwords and tokens in environment variables rather than in the file.

### Quoting values

Each value is parsed as a TOML value, exactly as it would be written after `key = ` in the file:

- `20` is an integer, `1.5` a float, `true` and `false` booleans, and `2026-11-18` a date.
- `["a", "b"]` is an array and `{ a = 1 }` an inline table.
- `"text"` with its quotes is a string.

Text that is not a valid TOML value is used as a string unchanged. Therefore
`OPEN_SHEN__SERVER__REGION=dev` and `OPEN_SHEN__METRICS__LISTEN=0.0.0.0:9465` need no quotes.

> [!WARNING]
> A string that looks like a number, a boolean or a date must carry its own quotes, because the
> server never converts a value to the type the key expects. `OPEN_SHEN__SERVER__REGION=123` is
> the integer `123`, and `[server]` then fails to load.

To name a region `123`, write the quotes inside the value:

```sh
OPEN_SHEN__SERVER__REGION='"123"'
```

The outer single quotes are for the shell, which removes them and leaves `"123"`. In a Compose
`environment:` block, the same value is `OPEN_SHEN__SERVER__REGION: '"123"'`.

## Idle group scripts (`[game.groups]`)

The game server keeps the data it reads from each group script it has run: the group's monsters,
gadgets, triggers and suites. Once no world has used a group for a set period, the server
discards that data.

```toml
[game.groups]
script_idle_ms = 300000          # the default: unused for 5 minutes
script_evict_every_ms = 120000   # the default: looked for every 2 minutes
```

- A discarded group is read again from its script the next time a world loads it.
- `script_evict_every_ms = 0` is refused at startup.

## Daily reset time zone (`[game.daily]`)

The 4 am daily reset runs on the host's clock. It covers shop and tower refreshes, a friend's
"Today", and days offline.

```toml
[game.daily]
timezone = "America/New_York"   # optional: any IANA name, used instead of the host's zone
```

Without `timezone`, the game server reads the host's zone once at startup: `TZ` if it is set,
otherwise `/etc/localtime`. If neither names a zone, it uses UTC.

Consider the following cases:

- **Containers.** A container uses UTC unless it is given a zone. Pass `TZ` (for example
  `TZ: America/New_York` in the Compose `environment:` block), mount the host's `/etc/localtime`,
  or set `timezone`.
- **Multiple hosts.** Every game server of a region should use the same zone, so that all its
  players roll over together. When a region's game servers run on more than one host, set
  `timezone` instead of relying on each host's zone.
- **Upgrading an older install.** Older installs reset at 04:00 UTC regardless of the host.
  Upgrading on a host whose zone is not UTC moves the reset to the host's 04:00, and players can
  receive a second reset that day. Set `timezone = "UTC"` to keep the old time.
- **Matching official America regions.** These regions run UTC-5 all year. `Etc/GMT+5` is that
  zone.
- **Typos.** An unknown name is refused at startup.

## Free top-ups (`[game.shop]`)

There is no payment provider. The game server completes any purchase that would cost real money
free of charge and delivers it as it would a paid order.

```toml
[game.shop]
free_recharge = true   # the default
```

Each product behaves as follows:

- **Genesis Crystal packs** grant their crystals, with the first-purchase bonus the first time a
  pack is bought and the normal bonus after that.
- **The Blessing of the Welkin Moon** grants its crystals at once and its primogems every day.
  Once a player has more than 180 days remaining, a further purchase is refused.
- **The battle pass products** unlock the Gnostic Hymn, the Gnostic Chorus with its extra levels
  and reward, or the upgrade from one to the other, for the current season.

With `free_recharge = false`, every purchase is refused and nothing is granted. Products can still
be granted with the `recharge` command or the admin API: `recharge <player> mcoin <product>`,
`recharge <player> card <product>` or `recharge <player> battle-pass`. Type it on the game
server's console, or, with `[game.console] chat = true`, send it to the Server contact in chat
from an account holding `command.recharge`, and `command.recharge.others` to target another
player.

## Battle pass seasons (`[game.shop]`)

The battle pass runs without any setup. The resource pack dates its seasons, and the server
continues the series: each season starts six weeks after the one before, and the newest season
repeats when the pack holds no later one.

> [!NOTE]
> The automatic season needs the resource pack released with 0.1.9 or a newer one. Older packs carry
> no season dates, so on them the battle pass runs only with a calendar entry.

```toml
[game.shop]
automatic_battle_pass = true   # the default
```

A calendar entry replaces the season of the pack while the entry is open:

```sh
eu-cli activity calendar set battle-pass 1 7300 2027-01-01T04:00:00Z 2027-02-12T04:00:00Z
```

The arguments are the season ID, the row ID in `BattlePassScheduleExcelConfigData.json`, the start
and the end, in RFC 3339. The `eu-cli` alias is described in
[ADMINISTRATION.md](ADMINISTRATION.md#split-layout-the-cli-service).

> [!IMPORTANT]
> A new season ID starts the pass over: level, claimed rewards and the purchased track are reset
> for every player. The same happens when an entry opens in the middle of a season of the pack.

When the entry ends, the season of the pack takes over and the pass starts over for every player.
When the entry is removed before its end, players who used the pass during that season keep their
progress.

With `automatic_battle_pass = false`, the battle pass runs only while a calendar entry is open, and
a server without one shows no battle pass.

## Quest conditions the server cannot read (`[game.quest]`)

Some quest steps wait on a condition the server cannot evaluate yet: a newer condition type, or
one tied to a system that is not implemented. By default, Open Shen lets such a condition pass.

```toml
[game.quest]
strict_unsupported_cond = false   # the default
```

- **The default.** A step whose accept conditions include one the server cannot read is accepted
  once its other conditions hold. The server logs the condition's type once per process, at debug
  level.
- **`strict_unsupported_cond = true`.** Such a condition never holds, so the step is never accepted
  on its own. The step can still be started with `quest accept <player> <id> force`, typed on
  the game server's console or sent to the Server contact in chat from an account holding
  `command.quest.accept` and `command.quest.force`.

In both modes:

- Only accept conditions are affected. A step's finish and fail objectives of a type the server
  cannot read never progress.
- A main quest that uses a type the server cannot read is still held back by the startability
  gate, and listed by `open-shen-cli server quest-report`.

## Skipping the born screen (`[game.debug]`)

For testing with fresh accounts, the game server can skip the character choice screen.

```toml
[game.debug]
auto_born = false   # the default
```

With `auto_born = true`, a player who logs in without an avatar is born immediately as Aether with
the nickname `Traveler` and enters the world directly. The player can change the name in game
afterwards.

- If the resource pack refuses the born, the server logs a warning and shows the normal character
  choice screen.

> [!WARNING]
> Keep this setting off on a server that players use, because it prevents players from choosing
> their traveler.

## The server console (`[game.console]`)

The game server reads operator commands typed in its terminal. A command typed there runs with
every permission. With `chat = true`, players can also send commands to the server in chat (see
[The chat console](#the-chat-console)).

```toml
[game.console]
stdin = true                   # the default
color = "auto"                 # the default
language = "en-US"             # the default
reply_timeout_ms = 10000       # the default
chat = false                   # the default
contact_name = "Server"        # the default
contact_avatar_id = 10000005   # the default
contact_name_card_id = 210001  # the default
```

- **`stdin`.** With `false`, the server does not read its terminal. In the all-in-one, the
  terminal then goes to the gate, which reads only its own `proto remap|clear|load` lines and, with
  plugins, `plugin` lines from it. The server also asks nothing about new plugins.
- **`color`.** `"auto"` or `"never"`. With `"never"`, the terminal console prints replies and
  hints without color.
- **`language`.** The language in which the console reads and prints names, such as those of
  items and quests, and in which translated command replies are written: `de-DE`, `en-US`,
  `es-ES`, `fr-FR`, `id-ID`, `it-IT`, `ja-JP`, `ko-KR`, `pt-PT`, `ru-RU`, `th-TH`, `tr-TR`,
  `vi-VN`, `zh-CN` or `zh-TW`. The text map codes `CHS`, `CHT`, `DE`, `EN`, `ES`, `FR`, `ID`,
  `IT`, `JP`, `KR`, `PT`, `RU`, `TH`, `TR` and `VI` are also accepted. Case does not matter. Any
  other value stops the server at startup. A command sent in chat uses the language of the
  player's client instead; names follow it only when the resource pack holds names in that
  language. Text that has no translation in the chosen language is written in English.
- **`reply_timeout_ms`.** How long a command may run before it is answered with the error
  `The command did not answer in time. Try again later.` The command may still finish afterwards.
  The value must be at least 1.
- **`chat`.** With `true`, every friend list holds the Server contact, which runs commands sent to
  it in chat.
- **`contact_name`, `contact_avatar_id`, `contact_name_card_id`.** The Server contact's nickname,
  head icon (an avatar id; the default is the traveler's) and name card (the default is the
  starting name card that every player holds).

The console uses a line editor when all of the following hold:

- Standard input and standard output are both a terminal. On Windows, a console window and a
  pseudoconsole (ConPTY) both count.
- `TERM` is not `dumb`.
- On Linux and macOS, the server runs in the foreground of its shell.

Otherwise, the console reads plain lines without the features below.

- **Completion.** Tab completes command names, subcommands, names such as items, and the
  nicknames of players online in the region. When several completions remain, a second Tab
  lists them.
- **Hints.** Grey text after the cursor shows the rest of the first completion, which the Right
  arrow key inserts, or the form of the next argument.
- **History.** The Up and Down arrow keys recall earlier commands. The history is kept in memory
  only and is lost when the server stops.
- **Target.** After `target <player>`, the prompt shows the remembered target, for example
  `@100000001 > `.
- **Keys.** Ctrl+C clears a typed command; on an empty prompt, it stops the server. Ctrl+D closes
  the console and leaves the server running. On Linux and macOS, Ctrl+Z suspends the server as in
  any shell; after `bg`, the server keeps running in the background without its console.
- **Color.** Replies and hints are colored unless `color = "never"` is set, the `NO_COLOR`
  environment variable is set to a value that is not empty, or a Windows console cannot turn on
  virtual terminal processing.

> [!WARNING]
> A server binary older than the `color` key refuses a configuration file that contains it.
> Remove the key before rolling back to such a binary.

### The chat console

With `chat = true`, every player's friend list holds a contact whose nickname is the value of
`contact_name` and whose signature reads `Type help`. A text message sent to the contact runs as
one command line, and the reply arrives as messages from the contact.

- **Permissions.** A line runs with the permissions of the sender's account (see
  [Permissions](ADMINISTRATION.md#permissions)). The permissions are read for each line, so a
  change applies from the next line.
- **Target.** A command that acts on a player needs its target in the line, such as `@s` for the
  sender, unless a target is remembered. A command of an older game server that sends no command
  tree aims at the sender when the line names no target. `target <player>` remembers a target for
  the sender's later lines, and `target off` forgets it. Each player has their own remembered
  target, and a new login forgets it. A reply that used the remembered target ends with
  `Commands aim at @<uid>.`, or with `@s`, `@a` or `@w` in place of `@<uid>` when that is the
  remembered target.
- **Help.** `help` lists 8 entries to a page: the commands the sender may run, then, for a sender
  who holds `*`, the permission nodes that no single command owns. A page that starts with those
  nodes is headed `Permissions` instead of `Commands`. Each entry is a message of its own, between a header
  message and a footer message. The footer names the next page only when there is one.
- **Input.** A message holds at most 80 characters, not counting leading and trailing spaces. The
  server refuses a longer message, an empty one, one that holds a control character or a
  character of four bytes in UTF-8 (such as an emoji), and a sticker, and runs nothing. A player
  under a chat ban cannot send lines to the contact either.
- **Order.** Each player's lines run one at a time, in the order sent. While one line runs, up to
  4 more wait in order; a further line is answered
  `Too many lines are waiting for an answer. Wait for an answer, then send this line again.`

### The console under Docker

The shipped Compose files give the server neither a terminal nor an open standard input, so the
console reads nothing. To type commands, add `stdin_open: true` and `tty: true` to the service and
connect with `docker attach`. The terminal also enables ANSI colors in every log line, and it
merges standard error into standard output.

## The account website (`[sdk.frontend]`)

The sdk can serve an account API at `/api/v1` for a separate account website: registration,
sign-in, password reset, email verification and social sign-in. The section is optional; without
it, `/api/v1` is not served and the built-in registration page works as before.

```toml
[sdk.frontend]
frontend_url = "https://account.example.com"    # optional
cors_origins = ["https://account.example.com"]  # origins a browser may call /api/v1 from
key_file = "/run/secrets/frontend.keys"          # optional
require_email_verification = false               # the default
web_session_ttl_secs = 604800                    # the default: 7 days
password_reset_ttl_secs = 3600                   # the default: 1 hour
email_verification_ttl_secs = 86400              # the default: 24 hours
email_change_ttl_secs = 3600                     # the default: 1 hour
```

- **`frontend_url`.** The client's "Register now" button and the built-in registration page
  (`/account/register`) redirect to `<frontend_url>/register`, whether or not
  `sdk.registration` is open. The button is shown while it is set. The login panel's Google, X
  and Facebook buttons open the player's browser on `<frontend_url>/game-login` (see
  [Game sign-in through the website](#game-sign-in-through-the-website)). It must be an http(s)
  URL without a query or fragment; a trailing `/` is dropped.
- **`cors_origins`.** Each entry is a bare origin such as `https://account.example.com`, with no
  path. A trailing `/` is dropped.
- **`key_file`.** One `<name> <key>` pair per line, for the website's own server to call the
  privileged endpoints. Keys are 32 to 256 bytes without spaces. Keys can also be created and
  revoked through the admin API and CLI without a restart.
- **`require_email_verification`.** When true, a game login by password is refused with "Verify
  your email address before you log in." for an account without a verified email address,
  including an account with no email address at all. Such a player signs in on the website and
  verifies or adds an address there. It requires `frontend_url`, because only the website sends
  the verification emails, and it cannot be combined with `sdk.auto_create`, whose accounts have
  no email address.
- A TTL of 0 is refused at startup.

> [!WARNING]
> Turning `require_email_verification` on locks out every existing player whose account has no
> email address or an unverified one, until that player verifies an address through the website.
> Accounts an administrator creates start unverified as well.

### Game sign-in through the website

With a patched client, the login panel's Google, X and Facebook buttons open the player's own
browser on `<sdk>/single-page/third-party-oauth.html`. The sdk redirects it to
`<frontend_url>/game-login` with the client's query unchanged. That query carries a `callback`
of the form `http://127.0.0.1:<port>/callback/`, the address the client listens on; any other
`callback` is refused with status 400. Without `frontend_url`, the page tells the player that
this sign-in is not offered.

The website signs the player in by any means it chooses, then asks the sdk for a game login
ticket and passes it to the client:

1. `POST /api/v1/game-login/tickets` from the website's server, with `X-Api-Key: <key>` and
   `Authorization: Bearer <web session>` and no body. The answer is `201` with
   `{"ticket": "<32 letters and digits>", "expires_at_ms": <unix ms>}`.
2. In the player's browser, `GET <callback>?token=<ticket>`, for example with `fetch`. The client
   answers `OK`.
3. The client sends the ticket to `appLoginByThirdParty`, and the sdk signs it in as a password
   login would.

> [!IMPORTANT]
> The website must check `callback` itself before it sends a ticket there: it must be exactly
> `http://127.0.0.1:<port>/callback/` with a port from 1 to 65535. The sdk checks it only on its
> own redirect, and anyone can link a player straight to `<frontend_url>/game-login` with another
> `callback`, which would hand that player's ticket to someone else.

A ticket is valid for 120 seconds and works once. A used, expired or unknown ticket shows "This
sign-in has expired or was already used. Please try again." in the client, and counts as a failed
login from the player's address. While `require_email_verification` is on, the ticket route
answers `email_unverified` for an account without a verified address.

After a website sign-in, the client signs in again on its cached session token, as it does after a
password sign-in, so returning to the title screen or restarting the game does not need the
website again. The sdk's `loadConfig` answer tells the client to do so for 30 days after the
sign-in, the default `session_token_ttl_secs`. With a different `session_token_ttl_secs`, the
cached sign-in ends at whichever of the two comes first, and the client then asks the player to
sign in again.

### Client addresses behind a proxy (`[sdk.http]`)

The sdk limits sign-in and registration attempts per client address. Behind a proxy, it reads
that address from the `X-Forwarded-For` header, but only from the peers it trusts:

```toml
[sdk.http]
trusted_proxies = ["172.30.0.0/16", "203.0.113.5"]  # addresses or CIDR ranges
trusted_proxy_count = 1                             # the default
trust_cf_connecting_ip = false                      # the default
```

- **`trusted_proxies`.** The peers whose forwarding headers are believed. A request from any
  other peer is counted against the peer's own address.
- **`trusted_proxy_count`.** How many entries at the end of `X-Forwarded-For` the trusted proxies
  appended. The client address is taken from that position.
- **`trust_cf_connecting_ip`.** Reads `CF-Connecting-IP` from a trusted peer instead. Enable it
  only when Cloudflare is the sdk's direct peer, because any other client can set that header.

An account website whose server calls the API for its players sends one `X-Forwarded-For` entry,
the player's address. List the website server's outgoing address in `trusted_proxies`, keep
`trusted_proxy_count = 1`, and point the website at the sdk listener directly, not through
Cloudflare or another proxy. Otherwise every player the website signs in shares the website
server's limit, or the limit of a Cloudflare edge address. In the split deployment, Caddy
resolves the address instead ([DEPLOYING.md](DEPLOYING.md#cloudflare-and-an-account-website)).

## The shared key-value store (`[broker.nats]`)

Servers that run as several instances keep their shared state, and the leases that decide which
instance serves what, in a JetStream key-value store on the NATS broker. Three keys of
`[broker.nats]` configure it:

```toml
[broker.nats]
urls = ["nats://nats:4222"]
jetstream_domain = "hub"
kv_replicas = 1            # the default
lease_ttl_ms = 6000        # the default
```

- `jetstream_domain` names the JetStream domain that holds the buckets. Every key-value call goes
  to `$JS.<domain>.API`, never to the bare `$JS.API`. The name takes letters, digits, `_` and `-`.
  - With one NATS server, every server sets `hub`.
  - With regional leaf nodes, the servers of a region set the region's domain, and sdk and dispatch
    set `hub`.
- The key is optional at load. A server that opens a bucket without it stops with
  `broker.nats.jetstream_domain is not set`. A server that does not use the store starts without it.
  Node is the exception: without the key it logs a warning, keeps its state in memory and cannot
  share the region with a second node ([DEPLOYING.md](DEPLOYING.md#several-nodes)).
- The NATS server must run JetStream under the same domain, for example
  `jetstream { domain: hub, store_dir: /data }`. A server whose domain no JetStream serves stops
  with `no JetStream answers in domain "<domain>"`.
- The NATS server must be version 2.12 or newer, since partition state is written with JetStream
  atomic batches. On an older server, a server that opens a partition state bucket stops with
  `partition state needs NATS 2.12 or newer for atomic batches, the server runs <version>`.
- One atomic batch holds up to 500 writes and a lease check per partition it writes: 564
  messages with node's 64 partitions. If the NATS server limits the size of an atomic batch, keep
  the limit at 500 plus `[node] partitions` or above, or node's larger writes fail.
- A partition state bucket keeps a deleted key's marker for one second, through JetStream's
  per-message ttl, so a logged-out player leaves nothing behind for the next owner to read. A
  server that opens a state bucket created before this turns the per-message ttl on, which
  JetStream does not allow to be turned off again.
- `kv_replicas` is the number of copies JetStream keeps of each bucket, from 1 to 5. Leave it at 1
  on a single NATS server, and set it to 3 on a three-server cluster. It must not exceed the number
  of servers. A bucket keeps the count it was created with: a server that opens it with another
  count logs a warning and changes nothing.
- `lease_ttl_ms` is how long a lease outlives an instance that stopped renewing it, at least 1000.
  When an instance dies, its partitions are served again after about 2.4 times this value: the
  lease expires, the survivor sees it on its next renew, and then waits one more ttl before it
  serves. The default of 6000 gives about 14 seconds. A lower value fails over faster, but an
  instance then gives up its partitions after a shorter stall, since it stops serving five sixths of a
  ttl after its last renew. With the default, one renewal lost to a stall of about two seconds costs
  nothing.
- Partition state buckets order their owners by the time JetStream created the bucket. Keep the
  NATS servers' clocks synchronised, and restart the servers after restoring a bucket from a
  backup. Neither affects which writes JetStream accepts, but a stepped-back clock or a restored
  bucket can make a server ignore a newer owner's replies until it restarts.
- A bucket also keeps the expiry it was created with. A server that opens it with another one stops
  with an error naming both, since a lease bucket without expiry would never free a lease.

As with any key, the environment can set it, for example
`OPEN_SHEN__BROKER__NATS__JETSTREAM_DOMAIN=eu`.

The all-in-one's in-process broker keeps the store in memory and needs neither key. The hub broker
has no key-value store.

sdk counts sign-in attempts in the `global_limits` bucket, which expires each key 15 minutes after
its last write, and the website's budgets in the `global_budgets` bucket, which expires each key
after 24 hours. `login_failures_per_account`, `login_failures_per_address` and the website's
register, sign-in, redeem and rename budgets then hold across every sdk that uses the same domain.
The website's flood guard of 120 requests per address per minute is always counted by each sdk on
its own. sdk also records each operator signature's nonce in the `global_operator_nonces` bucket
for 5 minutes, so a signature is accepted once by all sdk copies together.

```toml
[sdk]
limits_max_bytes = 67108864   # each bucket's cap in JetStream; the default is 64 MiB
```

- **An sdk without the buckets.** An sdk that cannot open a bucket, an sdk on the hub broker among
  them, logs `failed logins are counted by this sdk alone` or `web budgets are counted by this sdk
  alone` and counts on its own. Without the nonce bucket it logs `operator signatures are refused,
  no nonce bucket` and refuses every signed call, since it could not detect a replay.
- **A slow or stopped JetStream.** A call that does not answer within 500 ms counts as an outage.
  The sdk then counts on its own for 5 seconds and logs `limits fell back to this sdk's own count`.
  A sign-in waits on the bucket only while its password is checked, so at most 500 ms is added to
  the sign-ins that are in flight when JetStream stops answering, and nothing during the 5
  seconds after.
- **A full bucket.** `limits_max_bytes` applies when the bucket is created. Once a bucket holds
  it, JetStream refuses new writes, and each sdk counts on its own in the same way until keys
  expire. An sdk that finds a bucket created with another cap logs both values.

## Gate UDP shards (`[gate] udp_shards`)

The gate can spread its clients over several UDP sockets on its one port, each with its own
driver and tunnel router, so that it uses more than one core.

```toml
[gate]
udp_shards = 4   # unset: the core count up to 8 on Linux, 1 elsewhere
```

- **The default.** Unset is the number of cores, up to 8, on Linux, and 1 on every other system.
  The all-in-one runs 1 shard unless the key is set.
- **Limits.** The value is between 1 and 64, and at most `max_sessions`. More than 1 needs
  Linux, because the shards share the port through `SO_REUSEPORT`.
- **Session caps.** `max_sessions` and `[gate.kcp] max_pending_sessions` are split over the
  shards. A connect that reaches a full shard is passed to one with room, so the gate refuses
  connects only once every shard is full.
- **Connect budget.** Each shard keeps its own `connects_per_second_per_ip` budget, so one
  address can open up to `udp_shards` times that many connects per second.

At startup, the gate refuses a port that any other socket holds. A process that runs as the same
user can still join the port's socket group after the gate has started, and would then receive
part of the gate's traffic, so do not run untrusted programs under the gate's user.

## NATS login (`[broker.nats]`)

With `[broker] kind = "nats"`, a server logs in to NATS with one of three methods:

```toml
[broker.nats]
urls = ["nats://nats:4222"]
user = "open_shen"
password = "..."                                # or OPEN_SHEN__BROKER__NATS__PASSWORD
# token = "..."                                 # a token login instead
# credentials_file = "/run/secrets/nats.creds"  # a NATS credentials file instead
```

- `user` and `password` go together; one without the other is an error.
- Set at most one of `token`, `credentials_file` and `user`. The server refuses to start with
  two. With none, it connects without logging in.
- The production composes log in as `open_shen`, with `NATS_TOKEN` as the password
  ([DEPLOYING.md](DEPLOYING.md#regional-nats-leaf-nodes) covers the regional NATS).

## Node partitions (`[node]`)

Several nodes can share a region. Node splits the players into partitions by uid, and each node
holds a share of the partitions through leases in the key-value store above.

```toml
[node]
partitions = 64   # the region stack's value; the default is 1
buckets = 1       # JetStream buckets the partitions are spread over; the default is 1
```

- Every node of a region must use the same `partitions` and `buckets`. A node whose values differ
  from the ones the region's state was written with refuses to start and names the stored ones.
  To change either, stop every node of the region and empty its node buckets first; the game
  servers then report their players again, and logins wait out one recovery window.
- `buckets` spreads the partitions over several JetStream streams (`<region>_node`, then
  `<region>_node_1` and on), each saving its own share at once, never more than `partitions`.
  Raise it when the region's JetStream runs as a cluster, so the streams' leaders can sit on
  different servers. On a single NATS server, as in the shipped compose files, leave it at 1.
- `partitions = 0` and `buckets = 0` are refused at startup.
- With one partition a second node waits as a standby. With more, the nodes split them, and a
  dead node's partitions move to the others within about 15 seconds at the default
  `lease_ttl_ms`.
- Without a shared store (the all-in-one, the hub broker, no `jetstream_domain`) one node serves
  every partition, whatever the count.

## Liveness probes (`[node]`)

When a gate or game server cannot reach a peer, the node pings that peer before it takes the peer
down and removes its players. A slow link, such as a game server on another host, can miss one
ping without being dead, so the node retries.

```toml
[node]
probe_timeout_ms = 2000          # the default: one ping waits 2 seconds
probe_attempts = 3               # the default: three failed pings in a row take the server down
another_node_timeout_ms = 5000   # the default: startup waits 5 seconds for another node
```

- Any answer to a ping ends the probe and leaves the server up.
- Each attempt takes at least `probe_timeout_ms`, even when the ping fails at once. A server that
  is gone goes down after about 4 seconds, and one that hangs after about 6.
- `probe_attempts = 0` is refused at startup.
- `probe_attempts` times `probe_timeout_ms` must stay under `server_ttl_ms` (15000 by default).
  A product that reaches it is refused at startup, because the heartbeat expiry would decide
  first.
- `probe_attempts = 1` with `probe_timeout_ms = 1000` restores the single 1 second ping of
  earlier versions.
- `another_node_timeout_ms` is how long a starting node waits for an answer from another node of
  its region. A region with no node answers at once, so the wait only costs time when another
  node is slow.

## The region query limit (`[dispatch]`)

The client asks dispatch for its region once per login. Dispatch limits those queries per client
address, and past the limit it answers HTTP 429 until the oldest query leaves the window:

```toml
[dispatch]
cur_region_limit_per_minute = 120
cur_region_max_in_flight = 64
```

- `cur_region_limit_per_minute` counts per address, an IPv6 address by its /64, over a sliding
  minute. 0 is no limit. The default of 120 is 4 times the earlier 30: a household, a cafe or
  a carrier-grade NAT puts many players behind one address, and a launch wave or a server restart
  has all of them log in within the same minute. Each answer costs two RSA private key operations,
  so 120 still holds a single address to 4 per second, and `cur_region_max_in_flight` caps the
  sealing of every client together. Raise the limit only if a known network, such as a school or
  an event, needs it.
- Behind a reverse proxy, set `[dispatch.http] trusted_proxies`, or every player counts as the
  proxy's address.
- Each dispatch copy counts on its own, so several copies multiply the limit. See
  [A second sdk or dispatch](DEPLOYING.md#a-second-sdk-or-dispatch).
- A test that logs many accounts in from one host needs 0. See [Load testing](LOAD_TESTING.md).

## The gate the client is told about (`[sdk] gate_address`)

Before its login, the 7.2 client asks sdk which gate to dial. sdk answers with one address.

```toml
[sdk]
gate_address = "203.0.113.7:22102"                      # the answer for any region
gate_addresses = { na = "203.0.113.8:22103" }           # a gate per region, as "host:port"
```

- `gate_addresses` is a table of region name to `"host:port"`. The host is an IP, a bracketed IPv6
  address or a host name.
- The request's `region` query picks the entry. The name is matched without case and without
  surrounding spaces.
- A region the table does not list, or a request without one, gets `gate_address`. sdk logs the
  unmatched value at `debug`.
- With neither a matching entry nor `gate_address`, sdk answers 404 and the client tries the
  official addresses.

## Operator tokens (`[sdk] operator_token_ttl_secs`)

`open-shen-cli login` signs in to sdk and keeps an operator token. Through a region on its own
NATS leaf node, the admin server signs account calls with it
([ADMINISTRATION.md](ADMINISTRATION.md#signing-in-as-an-operator)).

```toml
[sdk]
operator_token_ttl_secs = 43200   # the default: 12 hours
```

- The token signs nothing after this time. The operator runs `open-shen-cli login` again.
- A shorter lifetime shortens the time a region host that is taken over can sign calls for the
  operators who used it.
- 0 stops sdk at startup.

## Community links (`[sdk.socials]`)

sdk lists the server's community links in `/server.json`, where launchers such as YS Compass read
them.

```toml
[sdk.socials]
discord = "https://discord.gg/example"
homepage = "https://play.example.org"
```

- The keys are `youtube`, `twitter`, `discord`, `reddit`, `messenger`, `whatsapp` and `homepage`.
  Every key is optional.
- Each value must be an `http` or `https` URL, or sdk refuses the configuration. An empty value
  counts as unset.
- A link that is not set is left out. With no links set, `/server.json` carries no `socials` at
  all.

## Account pages in the player's browser (`[sdk] external_account_pages`)

The client opens its "Register now" and "Forgot password" pages in the game's own browser. That
browser is an old embedded Chromium, and some page features refuse it: Cloudflare Turnstile, for
one, fails there under Wine. With this option on, a patched client opens these pages in the
player's default browser instead.

```toml
[sdk]
external_account_pages = true   # the default: false
```

- `/server.json` then carries `"externalAccountPages": true`. The client reads it only when it
  is started with `--server`.
- The client opens every page the game opens under `<sdk>/login-platform/` this way. The game's
  browser shows "Continue in your browser." in its place, and the player closes it. Links
  followed inside the game's browser stay there.
- Sign-in with Google, X and Facebook always opens the player's browser, with or without this
  option.
- An older patch ignores the field and keeps the pages in the game. A newer patch against an sdk
  without the option does the same.

Turn it on when the registration page, or the website behind `frontend_url`, uses Turnstile or
anything else the game's browser cannot run.

## Metrics (`[metrics]`)

Every server process serves `GET /metrics` in the Prometheus text format.

```toml
[metrics]
enabled = true            # the default
listen = "0.0.0.0:9464"   # the default
```

- With no `[metrics]` section, both defaults apply, so metrics are enabled at `0.0.0.0:9464`.
- `enabled = false` opens no metrics port at all.
- If the port cannot be bound, the server stops at startup.
- Every metric carries the labels `process` (the server kind, or `all-in-one`) and `server_id`.
  Regional servers with `[server] region` set also add `region`.
- The all-in-one serves a single `/metrics` for every server it runs.

Two servers on one host cannot share the port. When more than one process starts from the same
file, give each process its own address through the environment.

```sh
OPEN_SHEN__METRICS__LISTEN=0.0.0.0:9465 open-shen-gate --config open-shen.toml
OPEN_SHEN__METRICS__LISTEN=0.0.0.0:9466 open-shen-game --config open-shen.toml
```

Under Compose, each container has its own network, so the default port does not collide.
