# Database high availability

This page describes how to run the accounts and region Postgres databases so that the loss of one
database host does not take logins or saves down. It also records what Open Shen expects of a
database, and the design for splitting a region database by uid, which is **not built**.

The shipped compose stacks run one Postgres container per database. Everything here is an
operator setup that you add to them; no Open Shen code is involved. The all-in-one uses SQLite and
is not affected.

> [!NOTE]
> This page covers Postgres. Open Shen also reads MySQL and MongoDB URLs, but nothing here has
> been checked against them.

## What Open Shen expects

| Database | Opened by | Holds |
|---|---|---|
| Accounts (`[sdk.database]`) | sdk only | Accounts, tokens, settings, the admin audit log |
| Region (`[dbgate.database]`) | dbgate only | Players, uids, saves, mail, plugin data |

The gate and the game server never connect to either one. They reach the accounts through sdk and
the saves through dbgate, over NATS.

- **One primary writer per database.** Every sdk or dbgate instance sends its reads and writes to
  the same server. Do not point two instances at two different primaries.
- **Read replicas are not used.** A replica can lag, and a banned account read from a lagging
  replica would still log in. Standbys exist only to take over.
- **The uid counter lives in the region database.** A uid comes from the sequence
  `player_uid_seq` (created by migration 0017; `allocate_uid` in
  `crates/open-shen-data/src/backend/sql.rs`). Two primaries would hand out the same uids, so a
  region database must never run split-brain.
- **Players still log in during an accounts outage, unchecked.** When sdk does
  not answer, the game logs the player in unchecked (`login/driver.rs`), so a banned account is
  not refused until sdk answers again. A new sdk login, a registration or a token check fails
  until a primary answers.
- **Failover is a pause, not a repair.** A request that needs the database waits at most
  `acquire_timeout_ms` (default 10 000) for a connection, then fails. Connections to the old
  primary are dropped and the pool opens new ones. Plan for a pause of tens of seconds.

## Postgres with a failover manager

Run each database as a primary and at least one standby, kept by a failover manager. Any of these
fits:

- **Patroni** on your own hosts, with etcd or Consul as its store.
- **CloudNativePG** on Kubernetes.
- **A managed Postgres** with a standby in a second zone, such as the ones cloud providers offer.

Settings that matter:

- **Synchronous standby.** Use synchronous replication (`synchronous_commit = on` with a
  `synchronous_standby_names` entry, or Patroni's `synchronous_mode`), so that a committed save or
  token is on the standby before the player is told. Asynchronous replication can lose the last
  moments of writes on failover.
- **One address.** The servers see one host name that always points at the current primary. A
  failover moves the address, not the configuration.
- **Fencing.** The old primary must stop accepting writes before a standby is promoted.
  CloudNativePG does this itself. Patroni demotes a primary that cannot renew its leader key, and
  can add a watchdog that resets the host; enable the watchdog if the primary's host may stay up
  while cut off from the store. Check what your managed service promises.
- **`max_connections`.** Size it for the pools in [Connection pooling](#connection-pooling).

### Connection strings

The database driver is `sqlx` 0.9. Its Postgres URL takes **one host**. It does not read a list of
hosts and has no `target_session_attrs` option, so a URL such as
`postgres://user@a,b/db?target_session_attrs=read-write` does not work (checked in
`sqlx-postgres` 0.9, `options/parse.rs`).

Give the servers one address that follows the primary instead:

- a managed service's writer endpoint;
- a virtual IP or DNS name that your failover manager moves;
- HAProxy or pgbouncer in front of the cluster, which sends traffic to the node whose Patroni
  REST endpoint reports `primary`.

The URL stays an ordinary one:

```text
postgres://open_shen:<password>@db.internal:5432/region
```

## Connection pooling

Every sdk and every dbgate instance opens its own pool. The default is 16 connections
(`max_connections` in `crates/open-shen-data/src/config.rs`), and the pool grows to that size
under load. The total is:

```text
connections = instances * max_connections
```

Add pgbouncer when that total nears the database's `max_connections` (100 by default in Postgres),
for example with several sdk copies or several dbgates for one region. Below that, a pooler adds
a hop and a failure point for nothing.

Settings, in `pgbouncer.ini`:

| Setting | Value |
|---|---|
| `pool_mode` | `transaction` |
| `max_client_conn` | At least `instances * 16`, plus headroom for restarts |
| `default_pool_size` | What the primary can serve, such as 20 to 40 per database |
| `max_prepared_statements` | Above 0, on pgbouncer 1.21 or newer |

Three points about the servers matter in transaction mode:

- **Prepared statements.** sqlx prepares every query and caches 100 statements per connection.
  pgbouncer 1.21 and newer can carry those in transaction mode when `max_prepared_statements` is
  above 0. On an older pgbouncer, add `?statement-cache-capacity=0` to the URL, which makes sqlx
  stop caching them.
- **A start that applies a migration takes a session lock.** sdk and dbgate read the migration
  ledger at each start, and take a Postgres advisory lock only when a migration is pending
  (`migrate` in `sql.rs`). A normal restart therefore works through a pgbouncer in transaction
  mode. A start that applies a migration needs a connection that keeps its session: in
  transaction mode the lock can end on a pooled connection that is never released, and a later
  start then waits on it. For that start, give the servers a URL that goes to the primary
  directly, or to a pgbouncer listener in session mode.
- **A pooler is a single point of failure too.** Run one pgbouncer per host that runs sdk or
  dbgate, or two behind an address that fails over.

> [!WARNING]
> Open Shen has not been run behind pgbouncer by its own tests. Try the settings on a spare
> region before production, and watch the `sdk` and `dbgate` logs for statement or lock errors on
> the first start.

## Pointing a stack at your cluster

The shipped files set the URL in the environment, so an override replaces it. In infra, sdk reads
`OPEN_SHEN__SDK__DATABASE__URL`. In a region, dbgate reads `OPEN_SHEN__DBGATE__DATABASE__URL`. The
pool size is `..._DATABASE__MAX_CONNECTIONS`. Save this as
`resources/compose/infra-db.local.yml`, and an equivalent with `dbgate` for a region:

```yaml
services:
    sdk:
        environment:
            OPEN_SHEN__SDK__DATABASE__URL: postgres://open_shen:${ACCOUNTS_DB_PASSWORD}@db.internal:5432/accounts
            OPEN_SHEN__SDK__DATABASE__MAX_CONNECTIONS: "16"
```

Append the file to `COMPOSE_FILE` and run `up -d`, as in
[Overrides](DEPLOYING.md#overrides-localyml-files). Every sdk copy needs the same lines, as the
[second sdk](DEPLOYING.md#a-second-sdk-or-dispatch) section explains.

The bundled `accounts-db` and `db` containers keep running unused, because their service entries
still exist and sdk and dbgate wait for them to be healthy. Leave them, or remove the unused
volumes once the new cluster has the data. Load the data first with a dump, as in
[Restoring](DEPLOYING.md#restoring).

## Backups

`pg_dump`, described in [Backups](DEPLOYING.md#backups), is a logical copy that is good for moving
data and for small databases. A standby is not a backup, because a bad write or a dropped table
reaches it at once.

For a cluster, add:

- **Continuous archiving** of the write-ahead log with a base backup, such as pgBackRest or
  Barman (`archive_command` or the equivalent in Patroni), which lets you restore to a chosen
  moment.
- **Restore drills.** Restore the latest backup into a spare database on a schedule and start a
  region against it. A backup nobody has restored is a guess.
- **Both databases.** An accounts database restored to a time that differs from a region's leaves
  players whose account no longer exists, or the reverse. Restore both to the same moment when you
  can.

### The uid sequence on failover and restore

- **Failover.** The sequence is an ordinary relation, so the standby replicates it. With
  synchronous replication its next value after a promotion is at or above the last one issued: it
  can skip numbers but not repeat one, and gaps in uids are harmless. With asynchronous
  replication, lost WAL can lose a sequence advance, and a uid already given out can be issued
  again.
- **Restore.** A dump or a base backup brings back the rows and the sequence together, so
  allocation carries on without a collision. The players created after the backup are gone, and
  their uids go to new players. A restore that loads the data without the sequence is the case
  `allocate_uid` repairs: it raises the sequence to the highest stored uid and retries.
- **Other backends.** SQLite and MySQL keep the counter in a one-row `player_uid_seq` table,
  MongoDB in a `player_uid` counter document; the same rules apply.

## Splitting a region by uid

> [!IMPORTANT]
> **Not built.** No `shards` setting exists. `[dbgate]` rejects unknown keys, so adding one stops
> dbgate at start. This section records the design so the work can start from it when one primary
> is measurably the limit. Nobody has reached that limit yet: high availability comes first.

The schema stores one record per player, so players can live on separate databases. The design:

- `[dbgate] shards` would hold a list of database URLs, fixed when the region is created, as the
  node's partition count is.
- A player's rows (the player, its blocks and its home) would live on shard `uid % shards`.
- Rows with no uid would stay on shard 0: blueprints, global mail, the calendar, settings, the uid
  counter and plugin data.
- Uid allocation would stay on shard 0, so every dbgate draws from one `player_uid_seq`, as it
  does today.
- Changing the shard count would need a resharding tool that moves rows. That tool is part of the
  design and does not exist.

Each shard is a primary with its own standbys, set up as above.

### Citus

Citus distributes Postgres tables across nodes without any change in Open Shen. It is an operator
choice and an alternative to the design above. It works only with Postgres, not SQLite or MySQL,
and Open Shen has not been run on it.
