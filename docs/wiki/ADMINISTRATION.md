# Administration

This page covers day-to-day operation of a deployed server: the admin CLI, accounts, permissions,
maintenance windows, the audit log, login announcements and stopping a server that another
program hosts on Windows.

Commands on this page use the env-file form from
[DEPLOYING.md](DEPLOYING.md#env-files-and-compose_file) and run from the root of the release's
source archive. The examples use a region named `eu`.

## The admin CLI

Almost every task on this page goes through `open-shen-cli`, which talks to a region's admin
server. Every call requires a token. The compose stacks define one token named `ops`, which
holds every permission. Its value is `ADMIN_TOKEN` in the stack's env file.

In addition to the commands on this page, the CLI has `player`, `mail`, `activity`,
`server announce` and `server quest-report` commands. `open-shen-cli --help` lists every
command, and `--help` after any of them shows its options.
[GACHA.md](GACHA.md) describes the `activity calendar` commands that open and close wish banners.
[CONFIGURATION.md](CONFIGURATION.md#battle-pass-seasons-gameshop) covers the calendar entries of the
battle pass and how to turn its automatic seasons off.

### Where the CLI comes from

The release archives ship only the `open-shen` binary, not `open-shen-cli`. The CLI is available
in three ways:

- **Inside the published image.** The compose stacks run it, as shown below. This is the simplest
  option and requires no installation.
- **Copied out of the image,** for a CLI on the host:

  ```sh
  docker create --name open-shen-cli-copy ${OPEN_SHEN_REGISTRY:-ghcr.io/kingrainbow44}/open-shen/cli:${OPEN_SHEN_TAG:-0.1.0}
  docker cp open-shen-cli-copy:/usr/local/bin/open-shen-cli .
  docker rm open-shen-cli-copy
  ```

  The binary is built on Debian trixie against glibc, so it may not run on an older host
  distribution.

- **Built from source,** from a checkout of the repository:

  ```sh
  cargo build --release -p open-shen-cli
  ```

  The binary is written to `target/release/open-shen-cli`.

### Split layout: the `cli` service

Each region project has a `cli` service that is already configured for its region's admin server,
trusts its certificate and sends `ADMIN_TOKEN`. `up` does not start it; run it once per command:

```sh
docker compose --env-file resources/compose/eu.env run --rm cli server list
```

`cli` only reaches its own region's admin server, so use the env file of the intended region. A
shell alias shortens the command:

```sh
alias eu-cli='docker compose --env-file resources/compose/eu.env run --rm cli'
eu-cli server list
```

The alias must still be run from the root of the source archive.

### All-in-one: `exec`

The all-in-one's admin server listens on `127.0.0.1:22400` inside its container, and the container
already holds the token. Run the CLI inside the container:

```sh
docker compose --env-file resources/compose/solo.env exec open-shen open-shen-cli server list
```

Add `-T` after `exec` when piping input, such as a password.

### A CLI on the same host

A region's admin server is published on the host's `127.0.0.1` at `ADMIN_PORT` (22400 by
default). It uses TLS with a certificate it generated on its first start, so a CLI outside the
stack must trust that certificate.

1. Copy the certificate out of the region:

   ```sh
   docker compose --env-file resources/compose/eu.env cp admin:/admin-tls/cert.pem ./eu-admin.pem
   ```

2. Run the CLI against it, with the token in `OPEN_SHEN_ADMIN_TOKEN`:

   ```sh
   export OPEN_SHEN_ADMIN_TOKEN='<the region ADMIN_TOKEN>'
   ./open-shen-cli --endpoint https://localhost:<ADMIN_PORT> --ca eu-admin.pem server list
   ```

   Replace `<ADMIN_PORT>` with the region's `ADMIN_PORT`.

   Keep the token in the variable. `--token` also works, but an argument is visible in process
   lists. `OPEN_SHEN_ADMIN_ENDPOINT` and `OPEN_SHEN_ADMIN_CA` replace the other two flags.

> [!WARNING]
> The certificate and its key are stored in the region's `admin-tls` volume, so they persist
> across restarts and image updates. If that volume is removed, the admin server generates a new
> certificate, and every copy of the old one stops working.

### A CLI on another machine

> [!WARNING]
> Do not publish port 22400. The admin server has full control over the server. Forward the port
> over SSH instead.

1. Copy `eu-admin.pem` to your machine, as described above.
2. Open the tunnel and leave it running:

   ```sh
   ssh -L 22400:127.0.0.1:22400 <host>
   ```

   For a region with a different `ADMIN_PORT`, forward that port instead.

3. In another terminal, run the CLI against `https://localhost:22400` exactly as on the host.

### The all-in-one binary, without Docker

The all-in-one binary also starts an admin server when its configuration file has an `[admin]`
section. `resources/open-shen.example.toml` contains a commented-out one:

1. Uncomment the `[admin]` section and its `[[admin.tokens]]` entry.
2. Set `OPEN_SHEN_ADMIN_TOKEN` to a token of 32 bytes or more (`openssl rand -base64 24`), in the
   environment of both the server and the CLI.
3. Restart the server, then run `open-shen-cli server list`.

On `127.0.0.1`, the admin server needs no certificate and the CLI reaches it with its defaults.

Any other `listen` address requires `[admin.tls] dir`. Without it, the binary exits with code 2.

`[admin] language` sets the language of the admin server's error messages, command summaries
and command replies: `de-DE`, `en-US` (the default), `es-ES`, `fr-FR`, `id-ID`, `it-IT`, `ja-JP`,
`ko-KR`, `pt-PT`, `ru-RU`, `th-TH`, `tr-TR`, `vi-VN`, `zh-CN` or `zh-TW`. Any other value stops
the server at startup. The game answers a request in this language, and reads names in it when
its resource pack holds them.

### Signing in as an operator

A region on its own NATS leaf node ([DEPLOYING.md](DEPLOYING.md#regional-nats-leaf-nodes)) may
not create, ban, unban, delete or reactivate accounts, change permissions, manage API keys or
set another region's maintenance window by itself. Its admin server makes these calls for an
operator account that is signed in, and sdk checks that account's permissions on each call. A
region on infra's NATS needs no sign-in.

1. Sign in once. The password is read from stdin:

   ```sh
   printf '%s\n' 'a long password' | docker compose --env-file resources/compose/eu.env \
       run --rm -T cli --sdk https://<PUBLIC_DOMAIN> login admin
   ```

   `--sdk`, or `OPEN_SHEN_SDK_URL`, is the public URL players log in at. The CLI sends the
   password to sdk alone; the admin server never receives it. A CLI that runs on the region's host
   still reads the password on that host.

2. Run account commands as usual. The CLI sends the operator token to the admin server with each
   call. The admin server signs each account call with it, and only the signature crosses NATS.
3. Sign out when done:

   ```sh
   docker compose --env-file resources/compose/eu.env run --rm cli --sdk https://<PUBLIC_DOMAIN> logout
   ```

The CLI keeps the token in `$XDG_CONFIG_HOME/open-shen/operator`, or in
`~/.config/open-shen/operator` when `XDG_CONFIG_HOME` is not set, with mode 0600. The file that
`--operator-file` (`OPEN_SHEN_OPERATOR_FILE`) names replaces that path. The `cli` service keeps it in its
`cli-operator` volume. `OPEN_SHEN_OPERATOR_TOKEN`, as `<account id>:<token>`, replaces the file.

The token signs calls for `[sdk] operator_token_ttl_secs`, 12 hours by default
([CONFIGURATION.md](CONFIGURATION.md#operator-tokens-sdk-operator_token_ttl_secs)). After that, the
CLI warns and sends the calls unsigned, and the operator signs in again. These end a token at once:

- `logout`;
- a password change;
- the account's deletion.

A ban does not end the token, but the account cannot sign while the ban lasts.

Each signed call needs a node of the operator account, in addition to the node the admin token
needs. The grant guard ([The grant guard](#the-grant-guard)) is checked against the operator
account's own permissions. Only an account holding one of these nodes can sign in; any other
account receives the same answer as for a wrong password.

| Call | Node of the operator account |
|---|---|
| `account create` | `admin.account.create` |
| `account permissions`, `permission set` | `admin.account.permissions` or `admin.account.permissions.set` |
| `account permissions-replace`, `permission replace` | `admin.account.permissions` or `admin.account.permissions.replace` |
| `account ban`, `account unban` | `admin.account.ban` |
| `account delete`, `account reactivate` | `admin.account.delete` |
| `api-key create` | `admin.api_key.create`, and every permission (`*`) |
| `api-key list` | `admin.api_key.read` |
| `api-key revoke` | `admin.api_key.revoke` |
| `maintenance set` and `clear` of another region | `admin.region.maintenance` |

sdk writes an audit row for each call whose signature checked out, served or refused. Its caller
is `account <id>`, its region is the region that relayed the call, and its line names the account
and the admin server or game that relayed it. A signature that fails verification writes no row,
and sdk judges the call as unsigned.

In the game, the chat commands `permission set` and `permission replace` are signed with the
player's own login. A player's login signs only these in-game permission commands. It is valid for
this purpose for `[sdk] combo_token_ttl_secs` after the game client obtained it, one day by
default; after that, the command is refused until the player logs in again. The game server's
console belongs to no account, so on a leaf region it cannot make these calls. Use the CLI instead.

The lines that `run` and `shell` send are never signed, because they reach the game as the admin
token. On a leaf region, use `account permissions` and `account permissions-replace` rather than
`run permission set`.

> [!WARNING]
> A region host that is taken over can sign calls for every operator who uses it, until each
> token expires or ends: the admin server receives the operator token with each call, and the gate
> and game hold a key of each logged-in player's login. Sign in only through region hosts that are
> trusted, and end tokens with `logout` when the work is done.

### Command lines: `run` and `shell`

`run` sends one console command line to the game that registered the command, and prints its
reply:

```sh
eu-cli run --uid 100000001 -- give 202 10
```

`--uid` is the remembered target: a line that leaves out its target runs on that player, and a
target typed in the line takes precedence.
`run` keeps no target between lines, so it refuses a `target` line; pass `--uid` instead.

`shell` reads command lines one after another, for interactive use:

```sh
eu-cli shell --uid 100000001
```

- Tab completes command names, subcommands, players and names such as items and quests, as the
  server console does. When there is nothing to insert, Tab shows the shape of the next argument
  after the cursor.
- `help` lists the commands the token may run, 15 to a page, and `help <page>` shows another
  page. `help <command>` shows every usage of one command, and `help <command> <subcommand>` only
  the usages under that subcommand.
- `target <uid>` remembers a player, and `target off` forgets it. The prompt shows the remembered
  player (`@100000001 > `).
- Ctrl-C clears the line being typed. While a reply is pending, Ctrl-C stops waiting for it, and
  the server may still run the line. Ctrl-D, `exit` or `quit` closes the shell. History is kept
  until the shell closes.

`shell` prints text only and refuses `--output json`. Scripts use `run`.

On a terminal, both commands print the styled words of a reply in color, with the first line in
the color of its status, such as red for an error. A reply that the game sends without styles
prints plain. Color is off when the output is not a terminal, when
`NO_COLOR` is set, or when `TERM` is `dumb`.

`--language` sets the language of the help and of the text the CLI writes itself, as a BCP 47
tag such as `ja-JP`. Without the flag, `OPEN_SHEN_ADMIN_LANGUAGE` applies, and `en-US` is the
default. Command replies and refusals come in the admin server's `[admin] language`.

### Exact weapons and artifacts

The game accepts only equipment a player could own. `give` refuses a level or refinement rank past
the weapon's limits and an ascension that does not match the level. At a level cap both ascensions
are valid: `lv=20` gives a weapon at 20/20, and `lv=20 asc=1` gives one at 20/40.

`artifact give` takes stat row IDs from the pack's `ExcelBinOutput` folder. The artifact's row in
`ReliquaryExcelConfigData.json` holds the values that decide which IDs fit:

- The main stat is the `id` of a row in `ReliquaryMainPropExcelConfigData.json` whose `propDepotId`
  is the artifact's `mainPropDepotId`.
- Each sub stat is the `id` of a row in `ReliquaryAffixExcelConfigData.json` whose `depotId` is the
  artifact's `appendPropDepotId`. The row also sets the size of the roll.
- `appendPropNum` is the number of sub stats at +0. The artifact gains one more roll at each of +4,
  +8, +12, +16 and +20.

The line lists one sub stat ID for every roll, in the order the rolls happened. The first four are
different stats, none of them the main stat; every later one upgrades one of those four. For
example, artifact 75534 starts with four sub stats, so it takes nine IDs at +20. The following
line puts all five upgrades in CRIT DMG:

```sh
eu-cli run --uid 100000001 -- artifact give 75534 13007 501224 501064 501244 501234 501224 501224 501224 501224 501224 lv=20
```

## Accounts

A player can obtain an account in three ways:

- **`auto_create`.** With `[sdk] auto_create = true`, logging in with a name the server does not
  know creates that account, with the password entered.
- **The registration page.** Players sign up at `/account/register`, behind a Cloudflare
  Turnstile captcha ([Opening registration](DEPLOYING.md#opening-registration)).
- **The admin CLI.** An administrator runs `account create`.

`auto_create` is off in the all-in-one compose and the split stacks, but
`resources/open-shen.example.toml` turns it on. The registration page is closed by default. On a
fresh production deployment, accounts are therefore created only through the CLI.

> [!WARNING]
> Do not enable `auto_create` on a server that is reachable by untrusted users. Anyone who can
> reach the login port can create any number of accounts.

> [!WARNING]
> With `[sdk] cn_android_passwordless = true`, a CN Android client (a `/hk4e_cn` request with an
> `okhttp` user agent) logs in through the shield endpoint by account name alone, because the
> server cannot decrypt the password that client sends. Anyone who can reach the sdk port can
> then log in as any existing account by naming it. Leave it off on a server reachable by
> untrusted users. Accounts auto-created this way receive the password `12345678`.

An account created through any region's admin server can log in to every region.

### Creating an account

The password is read from stdin as one line, never from an argument:

```sh
printf '%s\n' 'a long password' | docker compose --env-file resources/compose/eu.env \
    run --rm -T cli account create alice --permissions 'command.give'
```

`--email` adds an email address, and `--permissions` sets the account's permissions (see
[Permissions](#permissions)). An account created without `--permissions` receives
`[sdk] default_permissions`, which is empty unless configured.

### Other account commands

| Command | Effect |
|---|---|
| `account get <username>` or `account get --id <id>` | Shows one account |
| `account ban <id>` | Bans the account permanently, unless `--until <time>` is given |
| `account unban <id>` | Lifts a ban |
| `account delete <id>` | Marks the account for deletion after a grace period |
| `account reactivate <id>` | Cancels a deletion before its grace period ends |

Times use RFC 3339, for example `2026-12-24T18:00:00Z`. A ban's `--reason` takes one of the 7.2
client's own codes, such as `FORBID_CHEATING_PLUGINS`. A deleted account's player data is kept
until its grace period ends: 7 days by default, or `[sdk] delete_grace_secs`.

## The first administrator

The quick start creates the first administrator; this section repeats the step for reference.
Give an account the `*` permission:

```sh
printf '%s\n' 'a long password' | docker compose --env-file resources/compose/eu.env \
    run --rm -T cli account create admin --permissions '*'
```

On the all-in-one:

```sh
printf '%s\n' 'a long password' | docker compose --env-file resources/compose/solo.env \
    exec -T open-shen open-shen-cli account create admin --permissions '*'
```

To make an existing account an administrator instead, use `account permissions`.

## Permissions

An account's permissions are a comma-separated list of nodes:

- `command.give` allows the player to run `give` on themselves. `command.give.others` also allows
  them to target another player. A line that names another player as a position, such as
  `tp @s <player>`, needs the `.others` node as well.
- `command.selector.many` allows the selectors for several players, `@a` (every player online in
  the region) and `@w` (every player in the world of the caller, or of the remembered target),
  on top of the command's own node and its `.others` node. A selector that reaches only the
  caller needs neither.
- A trailing `.*` grants every node under it: `command.*` is every game command, and `*` is
  everything.
- A leading `-` removes a node, regardless of what else grants it. `command.*,-command.give.others`
  grants every command, but `give` only on oneself.
- An exact denial also removes every node below it: `-command.quest` removes
  `command.quest.accept`, but never `command.questreport`.

Quote the list in the shell, because the shell interprets `*`.

### Subcommand nodes and the grant migration

Commands with subcommands use one node per subcommand: `quest accept` needs
`command.quest.accept`, and `command.quest.*` grants every `quest` subcommand. The wildcard also
grants every other node below the command, such as `command.quest.others` (acting on other
players) and `command.quest.force`. To grant the subcommands without those nodes, deny them:
`command.quest.*,-command.quest.others,-command.quest.force`. A command without subcommands, such
as `give`, keeps its single node.

Stored grants are rewritten once, so that each account can run the same commands, on the same
players, as before the upgrade. The exceptions are listed below. For each command that gains
subcommand nodes, an exact grant such as `command.quest` becomes:

```text
command.quest,command.quest.*,-command.quest.others,-command.quest.force
```

The exact node stays for a rollback, the wildcard grants the subcommands, and a denial is added
for each node below the command that the exact grant did not hold before. Commands that never
target another player (`command.gacha`, `command.questreport`, `command.time` and
`admin.account.permissions`) have no `.others` node, so they gain no `.others` denial.

The other rewrites:

- A denial `-command.quest.*` is replaced by denials of the nodes it removed before,
  `-command.quest.others` and `-command.quest.force`, so that it does not deny the new subcommand
  nodes.
- A wildcard `command.quest.*` in a set that does not grant `command.quest` granted no subcommand
  before. It is replaced by the nodes below the command it granted, `command.quest.others` and
  `command.quest.force`.
- An exact subcommand node, such as `command.quest.accept`, in a set that does not grant
  `command.quest` is removed.
- A set that denies the command, as `-command.quest` does, is left as written, because the denial
  also denies every subcommand.

Every other node is kept as written. Where and when the rewrite runs:

- Account permissions are rewritten the first time `sdk` or `dbgate` connects to the database
  from a build that includes database migration 0012 on SQLite, PostgreSQL and MySQL, or schema
  version 12 on MongoDB. This release is the first such build, so the rewrite runs on its first
  start. The log line `command grant rewrite changed N of M accounts' permissions` reports the
  result. The rewrite runs once, so an exact grant set afterwards is stored as written.
- An account whose rewritten set would hold more than 64 nodes keeps its set, and the log warns
  with its account id. Shorten that set by hand.
- Admin tokens (`[[admin.tokens]] permissions`) and `[sdk] default_permissions` are never
  rewritten: the server reads them as written. After the upgrade, edit these strings by hand, using
  the rewrites above as a guide. For example, `command.quest` keeps its former access as
  `command.quest,command.quest.*,-command.quest.others,-command.quest.force`. A string may also
  grant a single subcommand, such as `command.quest.accept`.
- When the configuration is loaded, the server logs one warning for each exact node of a command
  with subcommand nodes that a token or `default_permissions` holds without anything in the same
  string granting one of its subcommands, for example `The node command.quest grants none of its
  subcommands. Add command.quest.*,-command.quest.others,-command.quest.force to grant them and
  nothing more.` The suggestion denies only the nodes below the command that the string does not
  already grant. A string that denies every subcommand, as `-command.quest` does, gets no warning.
- `permission set` stores the nodes it is given as written. When the set holds an exact node of a
  command with subcommand nodes and nothing else in it grants those subcommands, the reply says so
  and suggests the same nodes as the warning above.

The commands that gain subcommand nodes, by node: `admin.account.permissions` (`permission`),
`command.abysswar`, `command.actdungeon`, `command.activity`, `command.artifact`, `command.avatar`,
`command.chess`, `command.daily`, `command.dailytask`, `command.dynamicgroup`, `command.expedition`,
`command.fishing`, `command.fungus`, `command.fungustrain`, `command.gacha`, `command.gallery`,
`command.gcg`, `command.group`, `command.grouplink`, `command.hideandseek`, `command.home`,
`command.irodori`, `command.mpplay`, `command.quest`, `command.questreport` (`quest-report`),
`command.rankedmatch`, `command.rolecombat`, `command.sceneplay`, `command.serverbuff`,
`command.spawn`, `command.talent`, `command.talk`, `command.team`, `command.time`, `command.train`,
`command.vintage`, `command.widget` and `command.wintercamp`.

> [!IMPORTANT]
> A binary from before the rewrite refuses the rewritten database and stops. On SQLite,
> PostgreSQL and MySQL, its log shows `migration 12 was previously applied but is missing in the
> resolved migrations`; on MongoDB, it shows
> `the mongodb database is at schema 13, newer than this binary's 11`. There are two ways back:
>
> - Restore the database backup taken before the upgrade.
> - Undo the migrations by hand. The same build also adds migration 0013, which stores the typed
>   command line on audit rows, so undo 0013 first, then 0012. On SQLite, PostgreSQL and MySQL,
>   stop every server that uses the database and run:
>
>   ```sql
>   ALTER TABLE admin_audit DROP COLUMN canonical_line;
>   ALTER TABLE admin_audit DROP COLUMN line;
>   DELETE FROM _sqlx_migrations WHERE version = 13;
>   DROP TABLE pending_data_migration;
>   DELETE FROM _sqlx_migrations WHERE version = 12;
>   ```
>
>   The audit rows lose the command lines that 0013 stored. On SQLite, `DROP COLUMN` needs the
>   `sqlite3` command-line tool at version 3.35.0 or newer, whatever SQLite version the server
>   itself is built with. With an older tool, run the statements with a newer `sqlite3` binary on
>   the same database file.
>
>   On MongoDB, stop every server that uses the database and run, in `mongosh`:
>
>   ```js
>   db.counter.updateOne({ _id: "schema" }, { $set: { version: NumberLong(11) } })
>   ```
>
>   The older binary ignores the audit fields that schema version 13 added.
>
> After the manual undo, the older binary keeps every holder's access, because the rewrite keeps
> each exact node beside its wildcard. An older binary reads configuration strings as written, so a
> string that relies on subcommand nodes, such as `command.quest.accept`, grants less there. Do not
> remove the exact nodes while a rollback past the rewrite remains possible.
>
> After the manual undo, the next upgrade runs the rewrite again, on the grants as they are then.
> A grant written on the newer build in between is rewritten as if it came from before the
> rewrite: a lone `command.quest.accept` is removed, and a lone `command.quest.*` becomes
> `command.quest.others,command.quest.force`. Before rolling back, record every grant that relies
> on subcommand nodes, and check those grants again after the next upgrade.

### Protocol nodes

Two nodes allow live protocol changes on every gate of the region:

- `admin.proto.remap` allows `proto remap` and `proto clear`, which move a field to another wire
  number and restore the compiled numbers.
- `admin.proto.schema` allows `proto load`, which loads a version's schema from a folder on the
  gate hosts.

The same nodes gate both the admin API, which `open-shen-cli proto` calls, and the game's `proto`
command. The exact node `admin.proto` allows neither; `admin.proto.*`, `admin.*` and `*` allow
both. The game command runs from every frontend. A token holding one of these nodes and
`admin.run` can run it with `open-shen-cli run` or `shell`, and an account holding one of them can
run it in chat to the Server contact (with `[game.console] chat = true`). The game server's
console holds every node. Grant these nodes only to accounts and tokens trusted to change how
every gate decodes the client.

### Changing permissions

Set one account's permissions (the account id comes from `account get`):

```sh
docker compose --env-file resources/compose/eu.env \
    run --rm cli account permissions 7 'command.*,-command.give.others'
```

Alternatively, replace one set with another on every account that holds exactly that set:

```sh
docker compose --env-file resources/compose/eu.env \
    run --rm cli account permissions-replace 'command.give' 'command.give,command.tp'
```

In the game, the equivalent commands are `permission set <account_id> <set>` and
`permission replace <from> <to>`. Type them on a game server's console, or, with
`[game.console] chat = true`, send them to the Server contact in chat from an account holding
`admin.account.permissions.set` or `admin.account.permissions.replace`.

A change applies to online players without a relog.

### The grant guard

Whoever changes a set is limited by their own permissions: every node they grant, and every node
the account held before, must be covered by the changer's own permissions.

For example, a moderator with `command.*` and `admin.account.permissions` can grant game commands,
but cannot create an administrator and cannot modify an administrator's account. The `ops` token
and the game server's console hold every permission, so the guard never stops them.

### A public sandbox permission set

A public test server can let every player run each command that affects only that player, while
denying everything that reaches another player, changes a world that other players share,
administers the server or can overload it. The set below does this for the commands of this
release. Set it as `[sdk] default_permissions`, so that each new account receives it:

```toml
[sdk]
default_permissions = [
    "command.abysswar.start", "command.actdungeon.*", "-command.actdungeon.others",
    "command.activity.score", "command.activity.setscorelimit", "command.areaexplore",
    "command.avatar.add", "command.avatar.level", "command.chess.*", "-command.chess.others",
    "command.daily.refresh", "command.dailytask.*", "-command.dailytask.others",
    "command.dungeon", "command.energy", "command.expedition.*", "-command.expedition.others",
    "command.fishing.cast", "command.fungus.capture", "command.fungus.cultivate",
    "command.fungustrain.*", "-command.fungustrain.others", "command.gcg.deck",
    "command.gcg.duel", "command.gcg.level", "command.gcg.week", "command.give",
    "command.godmode", "command.heal", "command.home.level", "command.home.unlock_module",
    "command.hp", "command.irodori.flowerfinish", "command.lockpoint", "command.mail",
    "command.openstate", "command.quest.*", "-command.quest.others", "command.questblock",
    "command.rankedmatch.finish", "command.recharge", "command.relog",
    "command.rolecombat.reset", "command.rolecombat.win", "command.serverbuff.add",
    "command.serverbuff.del", "command.setprop", "command.talent.unlock", "command.talk.finish",
    "command.team.set", "command.tp", "command.train.call", "command.unlockmap",
    "command.vintage.booth", "command.vintage.hunt", "command.widget.*",
    "-command.widget.others", "command.wintercamp.snowman"
]
```

As an environment variable, `OPEN_SHEN__SDK__DEFAULT_PERMISSIONS` holds the same array on one line,
in single quotes. Players run these commands in chat to the Server contact, which needs
`[game.console] chat = true` ([CONFIGURATION.md](CONFIGURATION.md#the-chat-console)).

Accounts that exist already keep their set; give it to each with
`account permissions <account id> '<nodes>'`, with the nodes joined by commas. Never replace the
set of an account that holds `*` or an `admin.*` node.

The set is an allow list, for two reasons:

- `command.*` also grants every command that a later release adds, every `.others` node and
  `command.selector.many`. Denying the `.others` node of each allowed command, each denied
  command and subcommand, and the selector takes 70 denials, which exceeds the limit of 64 nodes
  in a set. The allow list holds 58 nodes.
- A command that a later release adds stays denied until it is added to the list. The exception
  is a subcommand, word or parameter node added under one of the seven commands granted as
  `command.<name>.*` (`actdungeon`, `chess`, `dailytask`, `expedition`, `fungustrain`, `quest` and
  `widget`), which the wildcard grants. Check those commands in [COMMANDS.md](COMMANDS.md) after
  each upgrade.

The set grants no `.others` node, no `command.selector.many` and no `admin.*` node, so a player
can aim a command only at themselves.

A command that changes the scene the player stands in (its entities, groups, weather, clock,
level tag or plays) is denied. Such a command runs in whatever world the player is in, including
a co-op host's world, and none of them checks that the world has no guests. A command that
changes only the player's own data is allowed, also in co-op. Dungeon entries are allowed,
because `dungeon` and `actdungeon` require the player's own world, as the client's own requests
do. `tp` moves a co-op guest only within the scene that the guest stands in, so a guest cannot
enter a dungeon or another scene of the host's world with it.

Four allowed commands can still change what other players see in co-op. They remain in the set
because a sandbox without them has little use; remove their nodes to deny them:

- `quest`, `talk` and `dailytask` run the world actions of quest steps, talks and daily tasks:
  scene and level tags, weather areas, the clock, groups. Most of these run only in the player's
  own world, but guests may be visiting it, and the commands skip the check that holds back a
  single-player quest while guests are present. A few, such as refreshing a group's monsters, also
  run in a co-op host's scene or a shared dungeon.
- `prop` can set `PLAYER_WORLD_LEVEL`, which the guests of the player's world receive at their
  next scene entry. The client's own request for this is refused in co-op.

| Commands | Decision | Reason |
|---|---|---|
| `actdungeon`, `dungeon` | Allowed | Entry requires the player's own world. |
| `abysswar`, `activity`, `areaexplore`, `avatar`, `chess`, `daily`, `expedition`, `fungus`, `fungustrain`, `home`, `irodori`, `lockpoint`, `openstate`, `questblock`, `rankedmatch`, `recharge`, `rolecombat`, `talent`, `team`, `unlockmap` | Allowed | Change only the player's own data. |
| `dailytask`, `prop`, `quest`, `talk` | Allowed | Change the player's own data, with the co-op exceptions above. |
| `tp` | Allowed | Changes the player's own position. A co-op guest stays in their current scene. |
| `energy`, `godmode`, `heal`, `hp`, `relog`, `serverbuff`, `train` | Allowed | Act on the player's own avatars or client. |
| `fishing`, `vintage`, `widget`, `wintercamp` | Allowed | Do what the player's own client request does. |
| `gcg week`, `gcg level`, `gcg deck`, `gcg duel` | Allowed | Change the player's own card game record, or start a duel against the game. |
| `give`, `mail` | Allowed | Bounded: `give` takes at most 1,000,000 per line, and a grant past the bag limits (2,000 weapons and 2,700 artifacts in the 7.2 data, which `[game.player.bag]` can replace, and the stack limit of each material) is refused. A mail holds at most 10 attachments, and a mailbox at most 1,000 mails and 960 KiB; past that, a new mail removes the oldest mail without unclaimed attachments. |
| `gcg hp`, `gcg dice`, `gcg hand` | Denied | Change a running duel, whose opponent can be another player. |
| `dungeonteam`, `gallery`, `hideandseek`, `mpplay` | Denied | Act on every player in the world or scene, or match the player with others. |
| `clock`, `dynamicgroup`, `group`, `grouplink`, `kill`, `killall`, `leveltag`, `randtask`, `sceneplay`, `suite`, `weather`, `worktop` | Denied | Change the shared world. |
| `spawn` | Denied | Spawns at most 50 entities per line, with no limit across lines. |
| `announce`, `gacha`, `list`, `quest-report`, `time` | Denied | Server-wide: a banner for every player, the gacha tables, the player counts of each game, the quest report, the region's clock. |
| `chatban`, `kick`, `mpblock` | Denied | Moderation. |
| `permission`, `plugin`, `proto` | Denied | Administration, under `admin.*`. |
| `help`, `target` | Any caller | Need no node. |

## Maintenance windows

During a maintenance window, players who try to log in to a region see a maintenance notice
instead.

Open a window without a restart:

```sh
docker compose --env-file resources/compose/eu.env run --rm cli maintenance set eu \
    --begin 2026-12-24T18:00:00Z --end 2026-12-24T20:00:00Z \
    --message 'Back at 20:00 UTC' --allow-ip 203.0.113.50
```

- `--begin` and `--end` are RFC 3339 times. The window runs from `begin` up to `end`.
- `--allow-ip` allows one address to log in regardless, for testing. Repeat it once per address.
- `--url` adds a link to the notice.

End the window early with:

```sh
docker compose --env-file resources/compose/eu.env run --rm cli maintenance clear eu
```

A window can also be defined in the region's dispatch entry, as `stop_server` with `begin` and
`end` in Unix seconds, plus `message`, `url` and `allow_ips`. In the split layout, this is the
region's table in `DISPATCH_REGIONS`.

A window set with the CLI replaces the one in the configuration.

## The audit log

Every admin call creates a row in the audit log, as does every console or chat command that
reached an allow or deny decision. List the rows, newest first:

```sh
docker compose --env-file resources/compose/eu.env run --rm cli audit list --limit 50
```

Filter the list with:

- `--since <time>` and `--until <time>`, in RFC 3339;
- `--caller 'token ops'` for the admin token, `--caller 'player <uid>'` for one player's
  commands, or `--caller 'account <id>'` for the calls an operator account signed;
- `--uid <uid>` for rows about one player's uid;
- `--limit <n>` to limit the number of rows.

A row written for a command line ends with the line as it was typed (`typed:`) and the line as
the game ran it, with ids for names and the target filled in (`ran:`).

## API keys

The server of an account website calls the sdk's `/api/v1` routes with an API key in the
`X-Api-Key` header. Keys come from two places: the `[sdk.frontend] key_file`, and keys issued
through the admin API. Issued keys need no restart, and a revoked key is refused on its next call.

```sh
docker compose --env-file resources/compose/eu.env run --rm cli api-key create website
docker compose --env-file resources/compose/eu.env run --rm cli api-key list
docker compose --env-file resources/compose/eu.env run --rm cli api-key revoke website
```

`create` prints the key once. The server stores only its hash, so a lost key is revoked and
replaced. A name is 1 to 64 characters of `a-z`, `0-9`, `_` and `-`, and cannot repeat a name in
the key file. `list` shows the issued keys with their creation time and the admin token that
created them, never the keys themselves.

The calls need `admin.api_key.create`, `admin.api_key.read` and `admin.api_key.revoke`. An API key
can issue password reset tokens and sign in social identities for any account, so creating one
also requires a token that holds every permission (`*`).

## Announcements and stub overrides

sdk serves files from the folder named by `[sdk] static_dir`:

- `<static_dir>/<name>.json` replaces sdk's built-in response of that name. sdk logs a warning
  for a `.json` file that matches no built-in response, and ignores it.
- `<static_dir>/announcement/` holds the content and banner files for the in-game announcement
  board. The entries themselves go in `[sdk.announcements]`.

sdk refuses to start if `static_dir` names a folder that does not exist.

To use a static folder in the split layout, mount it into sdk read-only and point the variable at
it. Save the following as `resources/compose/static.local.yml` and append it to `infra.env`'s
`COMPOSE_FILE`:

```yaml
services:
    sdk:
        volumes:
            - /srv/open-shen/sdk-static:/static:ro
        environment:
            OPEN_SHEN__SDK__STATIC_DIR: /static
```

For the all-in-one, change `sdk:` to `open-shen:` and append the file to `solo.env` instead. The
folder must be readable by uid 10001. Apply the change with `up -d`.

## A program that hosts the server on Windows

A program that runs the server on Windows stops it as follows:

- **Pseudoconsole (ConPTY).** The host is not attached to the server's console and cannot send it
  a console event. It writes one `\x03` (Ctrl+C) to the pseudoconsole's input pipe. If a command
  was typed at the prompt, the first `\x03` only clears it. The host writes another `\x03` only
  if the log does not show a line ending in `shutdown requested`. Closing the pseudoconsole also
  stops the server, but Windows ends the process about 5 seconds later, so the saves may not
  finish.
- **Shared console.** The host starts the server with `CREATE_NEW_PROCESS_GROUP` and calls
  `GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, <server process id>)`. It never passes 0 as the
  process group, which signals every process on the console, the host included. Under this flag,
  Windows ignores Ctrl+C events for the server, so Ctrl+C stops it only at the line editor prompt.

> [!WARNING]
> Once the log shows `shutdown requested`, a further `\x03` is a second Ctrl+C. The server then
> exits at once with status 130, without saving the players.
