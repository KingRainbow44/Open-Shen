# Human - Data Storage

"Blob per player. Support SQLite, Postgres, MySQL, MongoDB. The other databases can be later. At
the very least SQLite and Postgres. Make sure that it supports all kinds of databases in the
future (unless NoSQL comes with too many problems)."

"Permissions on accounts + API tokens"

"Multi-region by design"

"Auto-create switch, admin create, and registration page. Auto-create & admin create are useful.
Registration for production deployments."

"Account ban (sdk)"

"Region ban (uid)"

"Account/player delete"

---

# Agent - Data Storage

## Scope

Builds `crates/open-shen-data`: the storage layer that `sdk` and `dbgate` open, and nothing else
opens. It owns:

- the backend abstraction, three backends (SQLite, Postgres, MySQL) on `sqlx` and one on the
  `mongodb` driver;
- the schema, as embedded migrations per backend;
- row models for accounts, account tokens, uid allocation, player rows, block rows, home rows, the
  offline operation queue and its dead-letter list (rules in 015), wish history, and sdk's runtime
  settings and admin audit rows (023's);
- account and region bans and the soft delete of accounts and players, as columns and operations;
- the migration ledger every plan that adds a table or column takes its number from;
- uid allocation and `data_version` optimistic concurrency (the official stale-save rejection);
- connection pooling and the crate's error type;
- the sealed blob frame (`blob.rs`), so dbgate can validate a blob it cannot decode.

Left to other plans:

- what is inside a blob, compression level, component tags, migrations of blob contents:
  `015_SAVE_FORMAT`;
- account semantics (password rules, token issuing and expiry, auto-create, permission names):
  `023_SDK_ACCOUNTS`;
- the dbgate broker operations, per-uid save queue that drops older queued saves, login response
  splitting: `029_DBGATE`;
- when the game saves, save-wait cache: `031_GAME_LOGIN_SAVE`;
- the tables other plans add as new migrations, following the rules below and numbered from the
  migration ledger: the `setting` and `admin_audit` tables and the account columns of
  `023_SDK_ACCOUNTS`, mail and social state in `multi_blob` (`036_MULTI_SERVICES`), the offline
  op request id (`029_DBGATE`). Their semantics stay with those plans.
- ban and delete policy (who may ban, grace periods, kicks): `023_SDK_ACCOUNTS`, `029_DBGATE`,
  `035_ADMIN`.

## Depends on

- `003_TYPES`: `Uid(u32)`, `AccountId(u32)`, `BlockId(u32)`, `ItemId(u32)`, `UnixMillis(u64)` and
  `PermissionSet` with a canonical string form (`PermissionSet::to_db_string`,
  `PermissionSet::parse`) that carries negated nodes as well as granted ones.
- `030_GAME_RUNTIME` and `022_SERVER_FACADE`: the bootstrap's `/metrics` endpoint.
- `022_SERVER_FACADE`: embeds `DatabaseConfig` in the `[sdk.database]` and `[dbgate.database]`
  config sections.
- External crates, checked on crates.io on 2026-11-16: `sqlx = "0.9.0"` (MSRV 1.94, below the
  pinned nightly), `zstd = "0.14"` (latest 0.14.4; blob frame, see 015; confirm
  `encode_all` and `decode_all` still exist before use), `thiserror`, `tracing`, `serde`,
  `tokio`, `metrics = "0.24.6"`; after M6 `mongodb = "3.10.2"` (checked 2026-11-20, MSRV 1.88)
  with `compat-3-3-0`, `bson-3`, `rustls-tls` and `dns-resolver` only, and sqlx's `mysql`.

```toml
sqlx = { version = "0.9.0", default-features = false, features = [
    "runtime-tokio", "sqlite-bundled", "postgres", "migrate", "derive", "macros",
    "tls-rustls-ring-webpki",
] }
```

`macros` is required: in sqlx 0.9.0 `sqlx::migrate!` is declared in `src/macros/mod.rs` behind
`#[cfg(feature = "macros")]`. It is safe without a live database because no `query!` macro is
used, so the build never needs `DATABASE_URL` (agent). `sqlite-bundled`
instead of `sqlite` avoids the extension-loading and deserialize APIs we do not use (agent).
sqlx 0.9 requires `impl SqlSafeStr` for query text, implemented for `&'static str`, so every
statement is a `const &str`; no `format!` SQL anywhere, and `AssertSqlSafe` is banned in this
crate (agent).

## Design

### Backend choice: an enum, not a trait (agent)

Two backends exist now. MySQL and MongoDB are added after M6, once the operation set has stopped
changing; the rules below keep both possible. Two now and two planned is enough for `rust.md` to
allow either form. An enum wins:

- `async fn` in a trait is not dyn-compatible, so a trait means boxing every future or making
  `sdk` and `dbgate` generic over `S: Storage` all the way up. The enum is one concrete type.
- Adding a backend adds a variant; every `match` then fails to compile until each operation is
  implemented, which is the check we want.
- No `sqlx` type crosses the public API, so a non-sqlx backend (MongoDB) is a variant too.

`sqlx::Any` was rejected: it hides type differences (BYTEA vs BLOB, no unsigned in Postgres) and
upsert syntax still differs per backend.

### Rules that keep MySQL and a document store possible (agent)

1. Every write is a single-row conditional write, or an insert guarded by a unique key with a
   retry. No operation needs a multi-row transaction, except the player purge (human): each uid's
   purge runs in one transaction on a backend that has them (SQLite and Postgres both do), and
   its statements stay one table each and safe to rerun, so a backend without transactions runs
   them in the same order and a rerun still finishes. That keeps crash safety only: without a
   transaction, a reactivate between the deletes and the `purge_after` clear again leaves an
   active uid with no data. Block saves report an outcome per block
   instead of being atomic, as the official `SaveBlockDataRsp.block_succ_save_map` does. The
   `account_name` triggers (0009) write inside the account statement, so it stays one statement.
   The Postgres offline op append also upserts its uid's `offline_op_trimmed` row inside the
   same statement, to lock it (human; the upsert form is agent, open question 1). The MySQL and
   MongoDB appends have no such statement, so each runs in a transaction that writes that row
   first (agent).
2. Timestamps are `INTEGER`/`BIGINT` columns holding Unix milliseconds (`UnixMillis` in the Rust
   API), ids are `i64` columns holding `u32` values, blobs are raw bytes. No database-specific
   types (no `TIMESTAMPTZ`, no JSON columns, no arrays).
3. No query joins or aggregates beyond `MAX` and `COUNT` on one table. The two exceptions are the
   offline op append and the trim's last issued seq read (`LAST_ISSUED_OFFLINE_OP`), which both
   also read their uid's `offline_op_trimmed` row by key.
4. Secondary indexes only on the columns listed below.

MongoDB mapping: one collection per table, a single-column primary key as `_id` and a composite
one as plain fields under a unique compound index; the conditional save is
`update_one({<key>, data_version: {$lte: v}}, {$set: ...}, upsert)`, where a duplicate-key error
on the upsert means the stored version is newer (stale); uid allocation uses the same unique-key
retry. The offline op append runs in a transaction that writes the uid's trim mark document
first, so a racing append or trim gets a write conflict and retries. `account_name` becomes a
unique multikey index on a `names` array in the account document. MongoDB has multi-document
transactions only on a replica set or sharded cluster. There every MongoDB purge and append runs
in a transaction; a standalone server is accepted and runs both without one, accepting their races
(human answer 2026-11-26, was refused).

### MySQL and MongoDB backends (agent)

Added after M6 as the `mysql` and `mongodb` features, both in `default` beside `sqlite` and
`postgres`, so the workspace gate builds and lints them. dbgate and sdk enable all four, and the
all-in-one binary's `full` forwards them. `Backend` gains `MySql` (`mysql:`) and
`MongoDb` (`mongodb:` and `mongodb+srv:`), and both default to a pool of 16, like Postgres.

MySQL (`src/mysql.rs`, `MySqlStore`, sqlx's `mysql` without `mysql-rsa`, so MySQL 8's default
`caching_sha2_password` needs the TLS sqlx prefers): MySQL 8.0.13 or later, for its `TEXT`
default; the suite ran on MySQL 8.4 and MariaDB 11. Neither has `RETURNING` on every statement,
nor `ON CONFLICT`.

- `migrations/mysql/` holds the same numbered files. Tables are InnoDB, `utf8mb4` with the
  `utf8mb4_bin` collation, so names compare byte for byte as in SQLite and Postgres (its PAD
  SPACE rule still treats trailing spaces as equal). Keyed text is `VARCHAR(255)`, other text
  `TEXT`, blobs `LONGBLOB`, integers `BIGINT`, `key` and `blob` are quoted with backticks.
  `offline_op.request_id` is `NULL` for none, since MySQL has no partial unique index. The
  `account_name` triggers are three, as on SQLite.
- Every `RETURNING` becomes `rows_affected` (sqlx sets `CLIENT_FOUND_ROWS`, so it counts matched
  rows), `last_insert_id`, or a select by key after the write.
- Saves are the official update-then-insert: `UPDATE ... WHERE <key> AND data_version < ?`;
  no row matched inserts; a duplicate key reads the stored version and returns `Stale` when it
  is equal or newer, else retries, at most 8 times.
- The offline op append runs in a transaction that first upserts the uid's trim mark row
  (`ON DUPLICATE KEY UPDATE seq = seq`, an exclusive row lock even before the uid's first trim),
  then reads the mark, the live `MAX(seq)` and `COUNT(*)` with `FOR UPDATE`, then inserts. Every
  append and the trim's mark step for one uid queue on that row, the Postgres guarantee.
- The player purge raises the mark from a read of the live `MAX(seq)` and an upsert, two
  statements, since MySQL refuses a trigger that writes a table its statement reads.
- A deadlock (`40001`) on the uid allocation, the offline op append and the wish append counts
  as a lost race, like a unique violation, and retries; racing account creates and renames
  deadlock on the `account_name` keys and rerun too, so the loser sees the name taken.
- `connect` migrates under its own `GET_LOCK` with a 600 s wait, taken only when the lock-free
  ledger read finds something pending: MariaDB reads sqlx's
  `GET_LOCK(name, -1)` as invalid and locks nothing. The lock name is
  `open_shen_migrate.<SHA1 of the database name>`, since MySQL refuses one over 64 characters,
  and a lock not granted (timeout or error) is `DataError::MySqlMigrationLock`, never a migrate
  without it.
- A statement is one packet: MariaDB's default `max_allowed_packet` of 16 MiB (MySQL 8's is 64 MiB)
  refuses a save whose blob is near it with a driver error. SQLite and Postgres take it. Only a
  multi blob, with the transport payload cap raised, can get near it: dbgate's `verify` caps
  player, home and block blobs at `BlobKind::max_sealed`.

MongoDB (`src/mongo.rs`, `MongoStore`, the `mongodb` crate 3.10 with `bson-3`, `rustls-tls` and
`dns-resolver`): the URL must name its database (`mongodb://host/region-dev`); `connect` refuses a
URL without one. `Topology::from_hello` reads the server's `hello`: `setName` is a replica set,
`msg: "isdbgrid"` is `mongos`, anything else is standalone. A standalone server is accepted (human
answer 2026-11-26) with one `warn!` at connect naming the races it leaves: racing appends for one
uid can pass the queue limit or reissue a trimmed seq, and a purge racing a reactivate still
deletes the player.

- One collection per table, as the mapping above. A single-key table keeps its key in `_id`; a
  composite key (`block`, `multi_blob`, `offline_op`, `offline_op_dead`,
  `offline_op_trimmed_request`, `gacha_record`) keeps plain fields under a unique compound index.
  Values are `Int64`, blobs `Binary` (generic), absent values `Null`; `connect` creates every
  index (no ledger: collections need no migration).
- `connect` raises the `version` of the `counter` document `schema` to `SCHEMA_VERSION`, the
  highest ledger number this backend maps, with `$max`, and refuses a database already stamped
  higher (`DataError::MongoSchemaTooNew`), so an older binary never runs against a newer schema.
  The ledger test pins `SCHEMA_VERSION` to the ledger's highest number, so every new migration
  forces a look at this mapping.
- A document holds 16 MiB, so a blob over 16 MiB less 64 KiB (room for the key and summary
  fields) is `DataError::MongoBlobTooLarge` before the write, on every save. SQLite and Postgres
  take it. Player, home and block blobs stay far below it (dbgate's `verify` caps them at
  `BlobKind::max_sealed`); only a multi blob, with the transport payload cap raised past 16 MiB,
  can reach it.
- `account.id` and `admin_audit.id` come from `find_one_and_update` with `$inc` on a `counter`
  document per table, so a failed insert leaves a gap, as Postgres identities do.
- Saves are the mapping's upsert; a duplicate key reads the stored version and returns `Stale`
  when it is newer, else retries, at most 8 times.
- The offline op append runs in a transaction that first increments an `appends` field on the
  uid's trim mark document (upserting it), then reads the mark, the live top seq and the count,
  then inserts. Two appends, or an append and a trim's mark step, for one uid write that document,
  so the later one gets a write conflict and retries from a fresh snapshot. On a standalone server
  the same steps run without the transaction; only two appends taking the same seq still collide,
  on the unique `(uid, seq)` index, and retry.
- The player purge runs each uid in one transaction, as on SQL, and on a standalone server the
  same steps without one, so a missed `purge_after` clear keeps its deletes (rule 1). Every
  other operation is a single document write, or reads followed by writes that stay safe to
  rerun, as rule 1 asks.
- The trim's last issued seq is two reads, live top seq first, then the mark: a trim raises the
  mark before it deletes, so a racing trim cannot hide a seq between them.
- Settings are listed by reading every key in order and keeping those that start with the prefix;
  the table holds a few dozen rows.
- A zero `limit` returns nothing without a query, since MongoDB reads a zero limit as none.

### Module layout

```
crates/open-shen-data/
  Cargo.toml              features: default = ["sqlite", "postgres", "mysql", "mongodb"]
  migrations/sqlite/0001_initial.sql      and every later number in the ledger below
  migrations/postgres/0001_initial.sql
  migrations/mysql/0001_initial.sql
  src/lib.rs              pub use of the items below
  src/config.rs           DatabaseConfig, Backend, url parsing
  src/store.rs            Store enum, dispatch to backends
  src/sqlite.rs           SqliteStore (cfg feature "sqlite")
  src/postgres.rs         PgStore (cfg feature "postgres")
  src/mysql.rs            MySqlStore (cfg feature "mysql")
  src/mongo.rs            MongoStore (cfg feature "mongodb")
  src/rows.rs             row and write models
  src/blob.rs             SealedBlob frame (layout in 015)
  src/error.rs            DataError
  tests/store.rs          one suite instantiated per backend
```

`blob.rs`, `rows.rs` and the non-sqlx `DataError` variants compile with
`default-features = false`; `Store`, `config.rs` and `DataError::BackendDisabled` are gated on
any backend feature, `DataError::{Sql, Migrate}` on any of the three sqlx ones,
`MySqlMigrationLock` on `mysql` and the MongoDB variants on `mongodb`. The game and multi depend on
`open-shen-data` with `default-features = false` for `SealedBlob`, `BlobKind`, `DataVersion` and
the offline op rows, so they never compile a database driver (001: only dbgate and sdk open a
database).

### Migration ledger

The single allocation list of migration numbers. A plan takes the next free number by adding its
row here in the same change; a number is never reused, and an applied file is never edited.
MongoDB has no files: the same change maps the migration onto `src/mongo.rs` and raises its
`SCHEMA_VERSION` to the new number.

| Number | File | Owning plan | Adds |
|---|---|---|---|
| 0001 | `0001_initial.sql` | 014 | every table below except `gacha_record` |
| 0002 | `0002_accounts.sql` | 023 | `account.password_changed_at`, `account.country` (024's GeoIP column) |
| 0003 | `0003_multi_blob.sql` | 036 | `multi_blob` |
| 0004 | `0004_offline_op_request.sql` | 029 | `offline_op.request_id` and its index |
| 0005 | `0005_gacha_record.sql` | 063 (DDL here) | `gacha_record` with index `gacha_record_at` |
| 0006 | `0006_offline_op_dead.sql` | 015 (DDL here) | `offline_op_dead` |
| 0007 | `0007_sdk_settings_audit.sql` | 023 | `setting`, `admin_audit` with index `admin_audit_at` |
| 0008 | `0008_offline_op_trimmed.sql` | 014 | `offline_op_trimmed` |
| 0009 | `0009_account_name.sql` | 023 (DDL here) | `account_name` with index `account_name_account`, the triggers that fill it |
| 0010 | `0010_offline_op_trimmed_request.sql` | 029 (DDL here) | `offline_op_trimmed_request` |
| 0011 | `0011_player_finished_res_collections.sql` | 029 | `player.finished_res_collections` |
| 0012 | `0012_command_grants.sql` | 088 | `pending_data_migration` with its `command_grants` row, which the connect's account permission rewrite deletes |
| 0013 | `0013_audit_command_line.sql` | 088 | `admin_audit.line`, `admin_audit.canonical_line` |
| 0014 | `0014_sdk_frontend.sql` | 094 | `account.email_verified_at`, `account_token.detail`, `api_key`, `account_identity` with index `account_identity_account` |
| 0015 | `0015_account_username_chosen.sql` | 094 | `account.username_chosen`, 0 for a social sign-in's generated name; MongoDB reads a missing field as chosen and marks the generated names on a connect below 15 |
| 0016 | `0016_plugin_kv.sql` | 092 | `plugin_kv`, server plugins' rows keyed by `(plugin, key)` with a `version` each; MongoDB's collection gets the unique `(plugin, key)` index |
| 0017 | `0017_player_uid_seq.sql` | 095 | `player_uid_seq` from the highest stored uid: a sequence on Postgres, a one-row `last_uid` table on SQLite and MySQL; MongoDB's `player_uid` counter document is raised to the highest uid on first use, and its stamp 17 refuses older dbgates, so upgrade every dbgate before any restarts |

### Schema

One schema for every deployment (agent): sdk's database carries empty player tables and dbgate's
carries empty account tables. That keeps one migration set per backend. Accounts are global;
everything else is per region, so each region's dbgate points at its own database.

The all-in-one binary keeps that split: by default sdk opens `sqlite://data/accounts.db` and each
region's dbgate `sqlite://data/region-<name>.db` (022 writes the defaults). Every server opens
its own SQLite file, in the all-in-one binary too (human): several first connects to one fresh
file fail with "database is locked", since the switch to WAL takes a lock `busy_timeout` cannot
wait on. Servers may share one Postgres database, since no table is written by both.

SQLite DDL (`migrations/sqlite/0001_initial.sql`). Postgres is the same with `BYTEA` for `BLOB`,
`BIGINT` for `INTEGER` and `BIGINT GENERATED BY DEFAULT AS IDENTITY` for `AUTOINCREMENT`:

```sql
CREATE TABLE account (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    username      TEXT    NOT NULL UNIQUE,      -- stored lowercased
    email         TEXT    UNIQUE,               -- stored lowercased, nullable
    password_hash TEXT    NOT NULL,             -- Argon2 PHC string, written by sdk
    permissions   TEXT    NOT NULL DEFAULT '',  -- PermissionSet::to_db_string, negations included
    banned_until  INTEGER,                      -- NULL: not banned; i64::MAX: permanent
    ban_reason    TEXT,
    deleted_at    INTEGER,                      -- NULL: not deleted
    purge_after   INTEGER,                      -- set with deleted_at
    created_at    INTEGER NOT NULL,
    updated_at    INTEGER NOT NULL
);
CREATE TABLE account_token (
    token_key  TEXT    PRIMARY KEY,             -- 023 decides: token or its hash
    account_id INTEGER NOT NULL,
    kind       INTEGER NOT NULL,                -- TokenKind
    created_at INTEGER NOT NULL,
    expires_at INTEGER NOT NULL
);
CREATE INDEX account_token_account ON account_token (account_id, kind);

CREATE TABLE player_uid (
    uid          INTEGER PRIMARY KEY,
    account_id   INTEGER NOT NULL UNIQUE,
    banned_until INTEGER,                       -- region ban, same encoding as account
    ban_reason   TEXT,
    deleted_at   INTEGER,
    purge_after  INTEGER,
    created_at   INTEGER NOT NULL
);
CREATE TABLE player (
    uid          INTEGER PRIMARY KEY,
    data_version INTEGER NOT NULL,
    nickname     TEXT    NOT NULL,
    level        INTEGER NOT NULL,
    blob         BLOB    NOT NULL,
    updated_at   INTEGER NOT NULL
);
CREATE INDEX player_nickname ON player (nickname);
CREATE TABLE block (
    uid          INTEGER NOT NULL,
    block_id     INTEGER NOT NULL,
    data_version INTEGER NOT NULL,
    blob         BLOB    NOT NULL,
    updated_at   INTEGER NOT NULL,
    PRIMARY KEY (uid, block_id)
);
CREATE TABLE home (
    uid          INTEGER PRIMARY KEY,
    data_version INTEGER NOT NULL,
    blob         BLOB    NOT NULL,
    updated_at   INTEGER NOT NULL
);
CREATE TABLE offline_op (
    uid        INTEGER NOT NULL,
    seq        INTEGER NOT NULL,
    kind       INTEGER NOT NULL,
    payload    BLOB    NOT NULL,
    created_at INTEGER NOT NULL,
    PRIMARY KEY (uid, seq)
);
```

`0005_gacha_record.sql`:

```sql
CREATE TABLE gacha_record (
    uid         INTEGER NOT NULL,
    gacha_type  INTEGER NOT NULL,
    seq         INTEGER NOT NULL,
    schedule_id INTEGER NOT NULL,
    item_id     INTEGER NOT NULL,
    at          INTEGER NOT NULL,
    PRIMARY KEY (uid, gacha_type, seq)
);
CREATE INDEX gacha_record_at ON gacha_record (uid, gacha_type, at);
```

`gacha_record_at` serves the `at >= since` bound of 029's list query, so a page of the last six
months never scans a player's older history.

`0006_offline_op_dead.sql` (015 owns the rules):

```sql
CREATE TABLE offline_op_dead (
    uid            INTEGER NOT NULL,
    seq            INTEGER NOT NULL,            -- the op's seq in offline_op when it was parked
    kind           INTEGER NOT NULL,
    payload        BLOB    NOT NULL,
    reason         TEXT    NOT NULL,            -- rejection text, at most 1024 bytes
    replay_request INTEGER NOT NULL,            -- random nonzero request id for its replay
    created_at     INTEGER NOT NULL,            -- when the op was first queued
    parked_at      INTEGER NOT NULL,
    PRIMARY KEY (uid, seq)
);
```

`0008_offline_op_trimmed.sql` (the offline op sequence below):

```sql
CREATE TABLE offline_op_trimmed (
    uid INTEGER PRIMARY KEY,
    seq INTEGER NOT NULL                        -- seq floor: no op for this uid at or below it
);
```

`0009_account_name.sql` (023's rule that an email-shaped name names only one account):

```sql
CREATE TABLE account_name (
    name       TEXT    PRIMARY KEY,             -- a username, or an email that differs from it
    account_id INTEGER NOT NULL
);
CREATE INDEX account_name_account ON account_name (account_id);
```

Triggers on `account` keep `account_name` filled (agent): after an insert, the account's username
and its email (when set and not equal to the username) are inserted; after an update of
`username` or `email` the account's names are deleted and inserted again; after a delete they are
deleted. A name another account holds fails the account write with a unique violation inside the
same statement, so two concurrent creates cannot both pass, which 023's check before the insert
cannot promise. SQLite gets three triggers; Postgres one PL/pgSQL function, `account_name_claim`,
on all three events. The migration fills the table from the existing accounts first, so a
database already holding two accounts that share a name fails the migration, and `connect`
returns that error. MySQL can keep the same triggers, since they write another table.

`0010_offline_op_trimmed_request.sql` (029's request id deduplication, kept past a trim):

```sql
CREATE TABLE offline_op_trimmed_request (
    uid        INTEGER NOT NULL,
    request_id INTEGER NOT NULL,                -- the trimmed op's nonzero request id, u64 bits
    seq        INTEGER NOT NULL,                -- the seq it was queued at
    PRIMARY KEY (uid, request_id)
);
```

Promoted columns on `player` are `nickname` and `level` (admin search and listing), and
`finished_res_collections` (029's uid lookup, for the token reply). The
official row also promotes `exp`, `vip_point`, `json_data`, `extra_bin_data` and
`before_login_bin_data`; we drop them because the envelope (015) carries everything and dbgate
never needs to read inside it (agent).

Migrations are embedded with `sqlx::migrate!("migrations/sqlite")` and
`sqlx::migrate!("migrations/postgres")` and run by `Store::connect` every start. `connect` first
reads the ledger without a lock and stops there when it holds exactly the embedded migrations,
clean and with matching checksums, so a start with nothing pending takes no lock (a session
advisory lock behind pgbouncer in transaction mode can stay on a pooled connection and hang later
starts). Otherwise it takes sqlx's advisory lock on Postgres, reads the ledger again under it and
applies what is still missing, so several dbgates starting at once migrate once. A database
holding a migration this binary does not know makes sqlx fail with a missing-version error, which
`connect` returns, so an older binary does not run against a schema that already holds a newer
migration. On Postgres an older binary can still start while a newer one is mid-apply: it reads a
clean ledger it knows and takes no lock. It could before too, but only until the newer one took
the lock; now it lasts until the newer one commits its first migration. Files are append-only:
an applied migration is never edited (sqlx checksums them).

### Types

```rust
// config.rs
#[derive(Clone, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DatabaseConfig {
    pub url: String,                 // "sqlite://data/region-dev.db" | "postgres://..." | ...
    pub max_connections: Option<u32>, // None: 4 for SQLite, 16 for Postgres (human), MySQL, MongoDB
    pub acquire_timeout: Duration,   // TOML `acquire_timeout_ms`, default 10 s
    pub sqlite_busy_timeout: Duration, // TOML `sqlite_busy_timeout_ms`, default 5 s, not Postgres
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backend { Sqlite, Postgres, MySql, MongoDb }

impl Backend {
    /// Scheme decides the backend: `sqlite:`, `postgres:`, `postgresql:`, `mysql:`, `mongodb:` or
    /// `mongodb+srv:`.
    pub fn from_url(url: &str) -> Result<Self, DataError>;
}

// store.rs
pub enum Store {
    #[cfg(feature = "sqlite")]
    Sqlite(SqliteStore),
    #[cfg(feature = "postgres")]
    Postgres(PgStore),
}

// rows.rs
pub struct DataVersion(pub u32);          // Ord; saved as INTEGER/BIGINT

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum TokenKind { Session = 1, Combo = 2, Authkey = 4 }   // 3 was registration, dropped

/// Stored as `i64::MAX` in `banned_until`.
pub const BAN_PERMANENT: UnixMillis = UnixMillis(i64::MAX as u64);

pub struct NewAccount { pub username: String, pub email: Option<String>,
                        pub password_hash: String, pub permissions: PermissionSet }
pub struct AccountRow { pub id: AccountId, pub username: String, pub email: Option<String>,
                        pub password_hash: String, pub permissions: PermissionSet,
                        pub banned_until: Option<UnixMillis>, pub ban_reason: Option<String>,
                        pub deleted_at: Option<UnixMillis>, pub purge_after: Option<UnixMillis>,
                        pub created_at: UnixMillis, pub updated_at: UnixMillis,
                        pub password_changed_at: UnixMillis, // 023's 0002
                        pub country: String }                // ISO 3166 alpha-2, "" unknown
pub struct TokenRow { pub token_key: String, pub account_id: AccountId, pub kind: TokenKind,
                      pub created_at: UnixMillis, pub expires_at: UnixMillis }
pub struct UidRow { pub uid: Uid, pub account_id: AccountId,
                    pub banned_until: Option<UnixMillis>, pub ban_reason: Option<String>,
                    pub deleted_at: Option<UnixMillis>, pub purge_after: Option<UnixMillis> }

pub struct PlayerSummary { pub nickname: String, pub level: u32 }
pub struct PlayerRecord { pub uid: Uid, pub data_version: DataVersion,
                          pub summary: PlayerSummary, pub blob: SealedBlob,
                          pub updated_at: UnixMillis }
pub struct PlayerWrite { pub uid: Uid, pub data_version: DataVersion,
                         pub summary: PlayerSummary, pub blob: SealedBlob }
pub struct BlockRecord { pub block_id: BlockId, pub data_version: DataVersion,
                         pub blob: SealedBlob }
pub struct BlockWrite  { pub block_id: BlockId, pub data_version: DataVersion,
                         pub blob: SealedBlob }
pub struct HomeRecord  { pub uid: Uid, pub data_version: DataVersion, pub blob: SealedBlob }
pub struct HomeWrite   { pub uid: Uid, pub data_version: DataVersion, pub blob: SealedBlob }

pub struct OfflineOpSeq(pub u64);
pub struct OfflineOpRow { pub seq: OfflineOpSeq, pub kind: u32, pub payload: Vec<u8>,
                          pub created_at: UnixMillis }
pub struct DeadOfflineOpRow { pub uid: Uid, pub op: OfflineOpRow, pub reason: String,
                              pub replay_request: NonZeroU64, pub parked_at: UnixMillis }

/// 023's `setting` row; `value` is JSON, at most 16 KiB, checked by sdk.
pub struct SettingRow { pub key: String, pub value: String, pub updated_at: UnixMillis,
                        pub updated_by: String }
pub struct AuditRow { pub id: u64, pub at: UnixMillis, pub caller: String, pub op: String,
                      pub region: String, pub target_uid: Option<Uid>, pub outcome: String }
/// `None` is no bound; `limit` is clamped by the caller (023: 100 by default, at most 1000).
pub struct AuditFilter { pub since: Option<UnixMillis>, pub until: Option<UnixMillis>,
                         pub caller: Option<String>, pub target_uid: Option<Uid>,
                         pub limit: u32 }

pub struct GachaRecordWrite { pub gacha_type: u32, pub schedule_id: u32, pub item_id: ItemId,
                              pub at: UnixMillis }
pub struct GachaRecordRow { pub gacha_type: u32, pub seq: u64, pub schedule_id: u32,
                            pub item_id: ItemId, pub at: UnixMillis }

#[derive(Debug, PartialEq, Eq)]
pub enum SaveOutcome {
    Written,
    /// The stored row is newer; the caller holds stale state and must not retry with it.
    Stale { stored: DataVersion },
}
```

`kind` on `OfflineOpRow` is the raw `OfflineOpKind` value from 015; the storage layer does not
interpret it.

### Operations

All are `async fn(&self, ...)` on `Store`, each a `match self` forwarding to the backend's
inherent method of the same name and signature.

```rust
impl Store {
    pub async fn connect(config: &DatabaseConfig) -> Result<Self, DataError>; // pools + migrates
    pub fn backend(&self) -> Backend;
    pub async fn close(&self);

    // accounts (sdk)
    pub async fn create_account(&self, new: &NewAccount, now: UnixMillis)
        -> Result<AccountRow, DataError>;
    pub async fn account_by_id(&self, id: AccountId) -> Result<Option<AccountRow>, DataError>;
    pub async fn account_by_username(&self, name: &str) -> Result<Option<AccountRow>, DataError>;
    pub async fn account_by_email(&self, email: &str) -> Result<Option<AccountRow>, DataError>;
    /// Every account write stores `updated_at = GREATEST(updated_at + 1, now)` (023's stamp).
    pub async fn update_account(&self, row: &AccountRow, now: UnixMillis) -> Result<(), DataError>;
    /// `None` lifts the ban; `Some(BAN_PERMANENT)` never expires.
    pub async fn set_account_ban(&self, account: AccountId, until: Option<UnixMillis>,
        reason: &str, now: UnixMillis) -> Result<(), DataError>;
    /// `now` is `deleted_at`; `stamp` goes to `updated_at`.
    pub async fn mark_account_deleted(&self, account: AccountId, now: UnixMillis,
        purge_after: UnixMillis, stamp: UnixMillis) -> Result<(), DataError>;
    pub async fn reactivate_account(&self, account: AccountId, now: UnixMillis)
        -> Result<bool, DataError>;
    /// Removes accounts whose `purge_after` has passed, oldest first, and their tokens.
    pub async fn purge_due(&self, now: UnixMillis) -> Result<Vec<AccountId>, DataError>;
    pub async fn insert_token(&self, row: &TokenRow) -> Result<(), DataError>;
    pub async fn token(&self, kind: TokenKind, key: &str) -> Result<Option<TokenRow>, DataError>;
    pub async fn delete_tokens(&self, account: AccountId, kind: TokenKind)
        -> Result<u64, DataError>;
    pub async fn delete_expired_tokens(&self, now: UnixMillis) -> Result<u64, DataError>;
    /// Every account whose permissions string equals `from` gets `to`; returns the changed rows.
    pub async fn replace_account_permissions(&self, from: &str, to: &str, now: UnixMillis)
        -> Result<Vec<AccountRow>, DataError>;

    // runtime settings and admin audit (sdk, 023)
    /// Keys starting with `prefix`, in key order, deleted ones left out; `""` lists every setting.
    pub async fn list_settings(&self, prefix: &str) -> Result<Vec<SettingRow>, DataError>;
    /// Returns the stored `updated_at`, `GREATEST(updated_at + 1, row.updated_at)`.
    pub async fn put_setting(&self, row: &SettingRow) -> Result<UnixMillis, DataError>;
    /// Empties the value and stamps the row like a put; `None` when none was listed.
    pub async fn delete_setting(&self, key: &str, by: &str, now: UnixMillis)
        -> Result<Option<UnixMillis>, DataError>;
    /// Ignores `row.id` and returns the assigned one.
    pub async fn append_audit(&self, row: &AuditRow) -> Result<u64, DataError>;
    /// Newest first, by `at` then `id`.
    pub async fn list_audit(&self, filter: &AuditFilter) -> Result<Vec<AuditRow>, DataError>;
    pub async fn delete_audit_before(&self, at: UnixMillis) -> Result<u64, DataError>;

    // uid, region bans and player soft delete (dbgate)
    pub async fn uid_for_account(&self, account: AccountId) -> Result<Option<UidRow>, DataError>;
    pub async fn allocate_uid(&self, account: AccountId, first: Uid, now: UnixMillis)
        -> Result<Uid, DataError>;
    pub async fn set_uid_ban(&self, uid: Uid, until: Option<UnixMillis>, reason: &str)
        -> Result<(), DataError>;
    pub async fn mark_player_deleted(&self, uid: Uid, now: UnixMillis, purge_after: UnixMillis)
        -> Result<(), DataError>;
    pub async fn reactivate_player(&self, uid: Uid) -> Result<bool, DataError>;
    /// Oldest `purge_after` first, one transaction per uid; `player_uid` and the trim mark stay.
    pub async fn purge_due_players(&self, now: UnixMillis) -> Result<Vec<Uid>, DataError>;

    // player, block, home blobs (dbgate)
    pub async fn load_player(&self, uid: Uid) -> Result<Option<PlayerRecord>, DataError>;
    pub async fn save_player(&self, write: &PlayerWrite, now: UnixMillis)
        -> Result<SaveOutcome, DataError>;
    pub async fn load_blocks(&self, uid: Uid) -> Result<Vec<BlockRecord>, DataError>;
    pub async fn save_blocks(&self, uid: Uid, writes: &[BlockWrite], now: UnixMillis)
        -> Result<Vec<(BlockId, SaveOutcome)>, DataError>;
    /// Ids the uid does not hold count 0, so a retry is harmless; only 035's import calls it.
    pub async fn delete_blocks(&self, uid: Uid, ids: &[BlockId]) -> Result<u64, DataError>;
    pub async fn load_home(&self, uid: Uid) -> Result<Option<HomeRecord>, DataError>;
    pub async fn save_home(&self, write: &HomeWrite, now: UnixMillis)
        -> Result<SaveOutcome, DataError>;
    pub async fn find_players_by_nickname(&self, nickname: &str, limit: u32)
        -> Result<Vec<(Uid, PlayerSummary)>, DataError>;

    // offline operations (dbgate, on behalf of multi)
    pub async fn append_offline_op(&self, uid: Uid, kind: u32, payload: &[u8], now: UnixMillis)
        -> Result<OfflineOpSeq, DataError>;
    pub async fn offline_ops_after(&self, uid: Uid, after: OfflineOpSeq, limit: u32)
        -> Result<Vec<OfflineOpRow>, DataError>;
    /// Parks the `dead` seqs, raises the trim mark to `upto`, then deletes the live ops up to it;
    /// an `upto` above the uid's last issued seq is `TrimPastIssued` and changes nothing.
    pub async fn trim_offline_ops(&self, uid: Uid, upto: OfflineOpSeq,
        dead: &[(OfflineOpSeq, &str)], now: UnixMillis) -> Result<(u64, u64), DataError>;
    /// Insert guarded by `(uid, seq)`: a second park of the same op changes nothing.
    pub async fn park_offline_op(&self, op: &DeadOfflineOpRow) -> Result<(), DataError>;
    /// Ordered by `(uid, seq)`, strictly after `after` (`(0, 0)` for the first page); `uid` set
    /// keeps to that player.
    pub async fn dead_offline_ops(&self, uid: Option<Uid>, after: (Uid, OfflineOpSeq),
        limit: u32) -> Result<Vec<DeadOfflineOpRow>, DataError>;
    pub async fn delete_dead_offline_op(&self, uid: Uid, seq: OfflineOpSeq)
        -> Result<bool, DataError>;

    // wish history (dbgate, for 063; served on R.dbgate.gacha.append and .list by 029)
    pub async fn append_gacha_records(&self, uid: Uid, records: &[GachaRecordWrite])
        -> Result<(), DataError>;
    /// Newest first, `at >= since` only, skipping the `offset` newest (029 pages by `page * size`).
    /// Every type in `gacha_types` together; none lists nothing.
    pub async fn gacha_records(&self, uid: Uid, gacha_types: &[u32], since: UnixMillis,
        offset: u32, limit: u32) -> Result<Vec<GachaRecordRow>, DataError>;
}
```

Two plans add `Store` methods in their own migrations and design them there: 036 the `multi_blob`
operations (`load_multi_blob`, `load_multi_blobs(kind, owner, keys)` with empty `keys` meaning
every key, `save_multi_blob`, `delete_multi_blob`), and 029 `load_blocks_after`,
`player_uid_exists` and the `request_id` form of `append_offline_op`. They follow the rules of this
plan (one statement each, `now` passed in, the `data_version` guard).

The settings and audit methods are 023's semantics on 023's `0007` tables, both in sdk's
database (the runtime settings 025 reads, the audit rows 035 writes):
`replace_account_permissions` is one `UPDATE account SET permissions = $to, updated_at =
GREATEST(updated_at + 1, $now) WHERE permissions = $from RETURNING *` (SQLite and Postgres share a
`CASE` for it, as neither has the other's two-argument form; MongoDB runs a pipeline update whose
`$max` takes `$updated_at + 1` and `$now`, every value under `$literal`) (rule 1: one statement,
no transaction; the MySQL backend
selects the matching ids, then updates each guarded by `permissions = $from`). `put_setting` is
an upsert on `key` that stores `GREATEST(updated_at + 1, $now)` like the account writes (MongoDB
the same pipeline, whose `$add` on an insert's missing `updated_at` gives null, so `$max` takes
`$now`), so a setting's stamp never moves back whatever clock wrote it (023). `delete_setting`
keeps the row with an empty `value` and a stamp taken the same way, so a put after a delete still
stamps past it; `list_settings` leaves those rows out. MySQL has no `RETURNING`, so it reads the
stamp back inside the write's transaction, while the row is still locked. `list_audit` and
`delete_audit_before` use `admin_audit_at`. Like every table,
`setting` and `admin_audit` exist in dbgate's databases too and stay empty there.

Bans and soft delete (human: "Account ban (sdk)", "Region ban (uid)", "Account/player delete"):

- A ban is active while `banned_until > now`; an expired ban needs no write to lift. `account`
  carries the sdk ban, `player_uid` the region ban, so a region ban never touches the account.
- Soft delete sets `deleted_at` and `purge_after`; `reactivate_*` clears both and returns `false`
  when the row is already gone or was not deleted. The grace period is the caller's (023, 029).
- A second `mark_*_deleted` on a row already deleted changes nothing, so the first grace stands
  (human).
- `purge_due` runs one single-table statement per table, each safe to rerun, so rule 1 above still
  holds. `purge_due_players` runs the same kind of statements, but each uid's in one transaction,
  the exception rule 1 names (human): it deletes the player data, then clears `purge_after`
  guarded by `purge_after <= now`, and commits only when that clear matched. A reactivate that
  got there first makes the clear miss, so the transaction rolls back and the active uid keeps its
  data; a crash rolls back too, leaving `purge_after` set and the data whole for the next run.
  A uid whose purge fails is logged and skipped, so the uids after it still purge (agent).
  Both take the due rows oldest `purge_after` first, ties by id or uid, and return them in that
  order (human). A purged player keeps its `player_uid` row with
  `deleted_at` set and `purge_after` cleared, a permanent tombstone (human): its login stays
  refused, the uid is never reissued, and neither `reactivate_player` nor `mark_player_deleted`
  changes it. The purge clears the queue as a trim to the end does: it raises the
  `offline_op_trimmed` mark to the highest live seq, then deletes the live ops up to the mark, so
  an op appended to the uid later never reuses a seq. It also deletes the uid's
  `offline_op_trimmed_request` rows.
- `account_by_*` return the columns in `AccountRow` and `uid_for_account` in `UidRow`; refusing a
  login is the caller's (023 for accounts, 029 answers `R.dbgate.player.uid` with `BLACK_UID`).

`gacha_record.seq` is per `(uid, gacha_type)`, taken like the offline op sequence below; each
record is its own guarded insert. Wish records are kept forever: there is no trim operation and
no retention, and only a player purge removes them. The page shows the last six months by
default: 024's page sends `since = now - window` on `R.dbgate.gacha.list` and 029 passes it to
`gacha_records`. The window is 063's history window, configured by 024's
`[sdk] gacha_history_days` (default 180, six months).

`now` is passed in, never read inside the crate, so tests control time (agent).

### Optimistic concurrency

`data_version` is a per-aggregate save counter the game increments for every save. A write is
accepted when the stored version is lower. Official 3.4 also accepts an equal one
(`update ... where uid=? and data_version<=?`, then an insert when no row matched). With several
dbgates that lets a late save of an ended session overwrite the new session's save at the same
version, so an equal version counts as `Written` only when the stored blob is the one sent: a
retried save stays idempotent, any other save at that version is `Stale`. `Store` compares the
blobs after the refusal. SQLite and Postgres both write in one statement:

```sql
INSERT INTO player (uid, data_version, nickname, level, blob, updated_at)
VALUES ($1, $2, $3, $4, $5, $6)
ON CONFLICT (uid) DO UPDATE SET
    data_version = excluded.data_version, nickname = excluded.nickname,
    level = excluded.level, blob = excluded.blob, updated_at = excluded.updated_at
WHERE player.data_version < excluded.data_version
```

`rows_affected() == 1` is `Written`. `0` means the `WHERE` failed: read the stored version with
`SELECT data_version FROM player WHERE uid = $1` and return `Stale { stored }`. `block` and
`home` use the same statement shape. The MySQL backend will do update-then-insert like the
official code.

### Uid allocation

Uids are per region, assigned on the first `GetPlayerToken` for an account (official
`insertPlayerUidByAccount`). `allocate_uid`:

1. `SELECT uid FROM player_uid WHERE account_id = $1`; found: return it (idempotent).
2. Take the next value of `player_uid_seq` (095): a Postgres sequence, a one-row `last_uid`
   counter table on SQLite and MySQL (`LAST_INSERT_ID(last_uid + 1)`), the `player_uid` counter
   document on MongoDB. Migration 0017 starts the SQL ones at the highest stored uid; MongoDB's
   counter is raised on first use (step 3 or 5), not by the migration.
3. Below `first`: raise the sequence to `first - 1`, back to step 1.
4. `INSERT INTO player_uid (uid, account_id, created_at) VALUES ($next, $account, $now)`.
5. Unique violation on `account_id` (another dbgate won the race) or on `uid` (an older dbgate
   still allocating `MAX(uid) + 1`): raise the sequence to the highest stored uid, back to step 1,
   at most 8 times, then `DataError::UidAllocationFailed`.

The insert never writes a uid past `u32::MAX`, and never back-fills a gap below the highest uid
from `first` up. Once the sequence passes `u32::MAX` it writes nothing, even with free uids below
it, and `allocate_uid` returns `DataError::UidRangeExhausted(first)` (human), so
`UidAllocationFailed` only ever means lost races.

Uids are never reused: deleting a player does not delete its `player_uid` row (agent). `first`
comes from dbgate config, `dbgate.first_uid = 100000000` per region by default (agent, accepted);
everything below it is reserved (the built-in command contact of 034 needs one).

### Offline op sequence

`append_offline_op` takes one more than the larger of the uid's `COALESCE(MAX(seq), 0)` and its
`offline_op_trimmed.seq` (0 when absent), counts the pending rows and inserts, all in one
statement; a primary key violation retries up to 8 times. On Postgres that statement locks the
uid's trim mark row first (human): a CTE upserts it (`INSERT (uid, 0) ON CONFLICT (uid) DO UPDATE
SET seq = offline_op_trimmed.seq RETURNING seq`) and the append reads the mark from its
`RETURNING`, the row's latest committed value rather than the statement's snapshot. A trim's mark
step then waits for the append to commit, or the append sees the mark the trim committed, so an
append whose snapshot predates another instance's append and its trim can no longer take their
seq. The upsert stands in for `FOR UPDATE` (agent): `FOR UPDATE` locks only a row its snapshot
sees, so before a uid's first trim it locks nothing and the race stays (seen in the race test).
The cost is one row write per Postgres append and a `(uid, 0)` mark row for every uid that ever
got an op, which reads the same as no row. SQLite keeps the plain statement (human): one writer
holds the database lock for the whole statement. A seq is never handed out twice for a
uid (human): a trim that empties the queue leaves the trim mark behind, so the next op lands above
015's `OfflineOpCursor` instead of restarting at 1, and a later park never collides with an old
`(uid, seq)` in `offline_op_dead`. More than `MAX_PENDING_OFFLINE_OPS = 1000` rows for one uid is
`DataError::OfflineQueueFull` (the official queue has a `max_length` per op). How sequences are
consumed, and when an op is parked in `offline_op_dead`, is 015. Parked rows do not count toward
the limit, and their primary key is the op's original `(uid, seq)`.

`trim_offline_ops` returns `(removed, parked)` and runs its statements in this order, each safe to
rerun, so rule 1 holds: one insert per `dead` seq copying its live row into `offline_op_dead` (the
given reason, `parked_at = now`, `replay_request` the row's 029 `request_id` or a random nonzero
one), guarded by `(uid, seq)` like `park_offline_op`; then one upsert raising the uid's
`offline_op_trimmed.seq` to `upto` itself (human), guarded so it never lowers; then one insert
copying `(uid, request_id, seq)` of every live row up to `upto` with a nonzero 029 request id into
`offline_op_trimmed_request`, guarded by its key, and one delete per `dead` seq removing that copy
again, since a parked row's request id is its replay request (agent); then one `DELETE` of
the live rows up to `upto` and never past the mark, so an append that reads the raised mark lands
above `upto` and keeps its row and its seq. A crash
between them leaves the parked copies, the mark, the kept request ids and the live rows, and the
retried trim skips the seqs already parked. `append_offline_op` looks a request id up in the live
rows, then in `offline_op_trimmed_request`, so a resend after the op was applied and trimmed
still answers its original seq; the kept rows go only with the player purge (agent). Before
any of them, one read takes the uid's last issued seq, the larger of its live `MAX(seq)` and its
trim mark, the same pair the append reads (rule 3); an `upto` above it is
`DataError::TrimPastIssued` and the trim writes nothing (human). Issued seqs only grow, so the
check needs no lock and stays true for the statements after it, and a retried trim to the same
`upto` passes once its queue is empty, since the mark keeps that seq. The mark therefore never
passes a seq the uid was given, and the sequence never ends early. The purge trims to
the end, so its mark is the highest live seq instead (agent). A dead seq with no live row is skipped. 029
validates the list (every seq at most `upto`, reasons at most 1024 bytes).

### Connections and pooling

- One `sqlx::Pool` per `Store`. Postgres: `PgPoolOptions` with `max_connections`,
  `acquire_timeout`. SQLite: `SqliteConnectOptions` with `create_if_missing(true)`,
  `journal_mode(Wal)`, `synchronous(Normal)`, `foreign_keys(true)`, `busy_timeout`.
- `sqlite::memory:` gives every connection its own empty database, so `connect` forces
  `max_connections = 1` for an in-memory URL (agent). Tests rely on it.
- WAL lets readers run beside one writer; writes queue on `busy_timeout`. That is enough for a
  single-host deployment; a region that outgrows it moves to Postgres.

### Errors

```rust
#[derive(Debug, thiserror::Error)]
pub enum DataError {
    #[error("database: {0}")]
    Sql(#[from] sqlx::Error),
    #[error("migration: {0}")]
    Migrate(#[from] sqlx::migrate::MigrateError),
    #[error("database url `{0}` has no supported scheme")]
    UnsupportedUrl(String),
    #[error("backend {0:?} is not compiled into this binary")]
    BackendDisabled(Backend),
    #[error("username `{0}` is taken")]
    UsernameTaken(String),
    #[error("email `{0}` is taken")]
    EmailTaken(String),
    #[error("uid allocation for account {0} lost the race 8 times")]
    UidAllocationFailed(AccountId),
    #[error("the highest uid from {0} up is u32::MAX, so no next uid fits")]
    UidRangeExhausted(Uid),
    #[error("offline op queue for uid {0} is full")]
    OfflineQueueFull(Uid),
    #[error("trim of uid {uid} up to seq {} passes its last issued seq {}", upto.0, issued.0)]
    TrimPastIssued { uid: Uid, upto: OfflineOpSeq, issued: OfflineOpSeq },
    #[error("{table} row {key}: column {column} holds {detail}")]
    Corrupt { table: &'static str, key: String, column: &'static str, detail: String },
    #[error("blob: {0}")]
    Blob(#[from] BlobError),
    #[error("mongodb: {0}")]
    Mongo(#[from] mongodb::error::Error),       // feature "mongodb", as the two below
    #[error("the mongodb url names no database")]
    MongoNoDatabase,
    #[error("the mongodb database is at schema {stored}, newer than this binary's {known}")]
    MongoSchemaTooNew { stored: i64, known: i64 },
    #[error("a {size} byte blob is over the {limit} bytes a mongodb document leaves it")]
    MongoBlobTooLarge { size: usize, limit: usize },
    #[error("the mysql migration lock was not granted (GET_LOCK returned {0:?})")]
    MySqlMigrationLock(Option<i64>),    // feature "mysql"
}
```

Unique violations are recognised with `sqlx::error::DatabaseError::is_unique_violation()`.
`BlobError` is 015's, plus `Reserved([u8; 2])`: `open` and `verify` reject a frame whose reserved
bytes 6..8 are not zero (human), and `seal` writes them as zero.
`Sql` and `Migrate` exist only with a backend feature. `Corrupt` covers values that do not fit
their Rust type (a negative uid or timestamp, a `kind` outside
`TokenKind`, a `permissions` string `PermissionSet::parse` rejects). No row is ever silently
skipped.

Logging: `debug!` per save outcome, `warn!` on `Stale` (with both versions in the message),
`info!` on connect and migration (`applied {n} migrations`), `error!` only from callers.

### Metrics

Recorded in `store.rs` through the `metrics` facade; the bootstrap of sdk and dbgate exports them
on `/metrics` (030, 022).

| Name | Kind | Labels | Counts |
|---|---|---|---|
| `db_saves_total` | counter | table, outcome | `player`, `block`, `home` by `written` or `stale` |
| `db_operation_seconds` | histogram | operation | each `Store` method by name |
| `db_errors_total` | counter | operation | calls that returned a `DataError` |

## Persistence

This plan is the persistence schema; see Design. Blob contents belong to 015.

## Events and intents

None. The crate is called only by `sdk` and `dbgate`.

## Packets

None.

## Data

None. No resource pack table is read.

## Tests

Unit tests in `config.rs` and `blob.rs`; one integration suite in `tests/store.rs`, written once
as functions taking `&Store` and instantiated for SQLite in memory always, and for Postgres when
`OPEN_SHEN_TEST_POSTGRES_URL` is set (printed as skipped otherwise; a run without it reports the
Postgres half as not run). MySQL and MongoDB follow the same rule with
`OPEN_SHEN_TEST_MYSQL_URL` and `OPEN_SHEN_TEST_MONGODB_URL` (a replica set or mongos URL with no
database path; each test makes its own database). The suite's lists say where each test runs:
`memory` on every backend, `file` on every backend (SQLite on a temporary file), `raw` on every
backend (a raw read or write: SQL, or the MongoDB driver), `sql` on the three SQL backends (raw
SQL, triggers, the migration ledger), `server_sql` on Postgres and MySQL, `mongodb_only` on
MongoDB. The MongoDB purge's abort when its `purge_after` clear matches nothing has no test:
only a trigger can reactivate a uid inside the purge, and MongoDB has none. For the same reason
the MongoDB append's race against an append and its trim has no test: nothing can stall an append
after it picks its seq. The suite refuses a `mongod` whose open-file limit is under 64000, where
WiredTiger runs out of files mid-run and aborts the server. The check covers a replica set's
primary and a standalone `mongod` only: it skips `mongos`, and a user without `clusterMonitor`.

- `sqlite_and_postgres_url_schemes_select_their_backend`
- `a_url_without_a_supported_scheme_is_rejected_with_the_url_named`
- `an_in_memory_sqlite_url_forces_a_single_connection`
- `a_misspelt_database_key_is_rejected_instead_of_keeping_the_default`
- `database_timeouts_are_read_as_integer_milliseconds`
- `migrations_apply_to_an_empty_database_and_a_second_connect_applies_none`
- `a_database_with_an_unknown_newer_migration_refuses_to_connect` (on MongoDB, a `schema`
  version above `SCHEMA_VERSION`)
- `creating_an_account_with_a_taken_username_returns_username_taken`
- `usernames_and_emails_are_matched_case_insensitively`
- `permissions_round_trip_through_the_account_row`
- `expired_tokens_are_deleted_and_live_ones_kept`
- `allocate_uid_returns_the_same_uid_for_the_same_account`
- `the_first_allocated_uid_is_the_configured_first_uid`
- `parallel_uid_allocations_for_different_accounts_never_collide` (SQLite on a temporary file,
  so several connections race)
- `a_first_save_inserts_the_player_row`
- `a_save_with_a_lower_data_version_is_stale_and_reports_the_stored_version`
- `another_player_save_at_the_stored_version_is_stale_but_a_resend_is_written`, and the same for a
  block and a home save
- `block_saves_report_an_outcome_per_block_and_keep_newer_blocks`
- `a_stale_home_save_leaves_the_stored_home_untouched`
- `nickname_search_returns_matching_players_up_to_the_limit`
- `offline_ops_are_returned_in_sequence_order_after_the_cursor`
- `trim_removes_offline_ops_up_to_and_including_the_sequence_only`
- `trim_parks_the_dead_seqs_before_deleting_the_live_range`
- `a_retried_trim_parks_each_dead_seq_once`
- `appending_past_the_pending_limit_returns_offline_queue_full`
- `a_timed_account_ban_is_active_until_it_expires`
- `a_permanent_ban_is_stored_as_i64_max`
- `a_region_ban_is_returned_by_uid_for_account_and_leaves_the_account_untouched`
- `reactivating_within_the_grace_clears_the_delete_columns`
- `purge_due_removes_only_accounts_past_purge_after`
- `purge_due_takes_accounts_in_purge_after_order`
- `purge_due_players_takes_uids_in_purge_after_order`
- `purging_a_player_keeps_its_uid_row_so_the_uid_is_never_reused`
- `gacha_records_page_newest_first_per_gacha_type`
- `gacha_records_before_since_are_kept_but_not_listed`
- `gacha_records_of_several_types_list_together_newest_first`
- `deleting_blocks_removes_only_the_listed_ids_and_counts_them`
- `replacing_permissions_changes_only_accounts_with_the_exact_string`
- `a_put_setting_overwrites_and_is_listed_by_prefix`
- `a_setting_write_stamped_behind_the_row_never_moves_updated_at_back`
- `audit_rows_list_newest_first_within_the_filter`
- `deleting_audit_before_keeps_newer_rows`
- `parking_an_offline_op_twice_keeps_one_dead_row`
- `dead_offline_ops_page_by_uid_and_seq_and_filter_by_uid`
- `parked_ops_do_not_count_toward_the_pending_limit`
- `purging_a_player_removes_its_dead_offline_ops`
- `a_stale_save_is_counted_in_db_saves_total` (local `metrics` recorder)
- `a_nonzero_reserved_byte_is_rejected` (`blob.rs`)
- `allocating_past_the_last_u32_uid_returns_uid_range_exhausted`
- `an_offline_op_seq_is_never_reused_after_a_trim_empties_the_queue`
- `a_trim_past_the_last_issued_seq_is_refused_and_changes_nothing`
- `a_retried_trim_at_the_last_issued_seq_is_accepted_after_the_queue_empties`
- `a_lower_trim_never_lowers_the_trim_mark`
- `a_purge_never_deletes_an_op_appended_after_its_mark` (a trigger stands in for the racing
  append, against the purge, where the cap at the mark is the only guard; SQLite on a temporary
  file, and Postgres, where the trigger also fires on update since appends create the mark row)
- `an_append_racing_an_append_and_its_trim_never_reuses_their_seq` (Postgres and MySQL: a
  trigger stalls one append after it picked its seq while a second append and a trim run, for a
  uid's first op, a uid with only the zero mark and a uid with a real trim mark; a second trigger
  holds an append in its mark upsert while the stalled append commits and a trim removes it, and
  its seq must land above the trim; every poll gives up after 10 s. MySQL stalls on `GET_LOCK`
  and switches the second trigger on with a lock, not a table, since a table read in a trigger
  takes a shared row lock; the racer's row lock wait is read from
  `performance_schema.data_lock_waits` on MySQL 8 and `INNODB_LOCK_WAITS` on MariaDB, polled
  150 ms apart since MariaDB refreshes it only after 100 ms without a read. Without the mark row
  lock, MySQL 8.4 reissues seq 1 and MariaDB 11 aborts the stalled append, so both fail it)
- `purging_a_player_raises_its_trim_mark_past_every_op`
- `a_purge_that_fails_for_one_player_keeps_it_whole_and_purges_the_rest` (a trigger fails the
  last delete of the older uid on SQL; on MongoDB a `collMod` validator on `player_uid` refuses
  that uid's `purge_after` clear)
- `a_purge_that_cannot_clear_purge_after_keeps_the_players_data` (a trigger stands in for a
  reactivate between the deletes and the clear; SQLite on a temporary file, and Postgres)
- `a_repeat_delete_keeps_the_first_grace`
- `an_email_shaped_name_names_only_one_account`
- `renaming_an_account_onto_another_accounts_email_is_refused`
- `purging_an_account_frees_its_names`
- `concurrent_creates_never_give_one_name_two_accounts` (SQLite on a temporary file, and
  Postgres)
- `migration_0009_claims_the_names_of_existing_accounts`
- `every_migration_file_has_a_row_in_the_migration_ledger` (MySQL ships the same files too, and
  MongoDB's `SCHEMA_VERSION` must equal the highest ledger number)
- `mysql_and_mongodb_url_schemes_select_their_backend`
- `a_second_connect_keeps_the_stored_rows`
- `a_zero_limit_returns_no_rows` (MongoDB reads a zero limit as none)
- `a_mongodb_url_without_a_database_is_refused`
- `a_standalone_mongodb_server_appends_trims_and_purges_without_transactions` (when
  `OPEN_SHEN_TEST_MONGODB_STANDALONE_URL` is set; it runs
  `purging_a_player_raises_its_trim_mark_past_every_op` there)
- `a_hello_naming_a_replica_set_is_a_replica_set`, `a_hello_from_mongos_is_sharded`,
  `a_hello_with_neither_is_a_standalone_server` (unit tests in `src/mongo.rs`)
- `a_mysql_database_with_a_64_character_name_migrates` (the migration lock name stays at 64)
- `a_blob_over_the_mongodb_document_limit_is_refused_by_name` (a player and a multi blob of
  16 MiB are `MongoBlobTooLarge`; a blob of exactly the limit saves)
- `concurrent_connects_to_a_fresh_database_all_migrate_it` also runs on MySQL, where it caught
  MariaDB ignoring sqlx's own migration lock.

`cargo check -p open-shen-data --no-default-features` (the game's build) must pass too; the
workspace gate alone does not build that feature set.

In-game checks live in `docs/CATALOGUE.md` (14.10 and 14.11) under the feature each proves:

- A restart on SQLite and on Postgres: PLT-124.
- A restart on MySQL, a MongoDB replica set and a standalone MongoDB server: PLT-125.
- Two accounts keeping their own uids: PLT-111.

## References

- hk4e-sources: `hk4e_common/src/mysql_op_player_data.cpp` (`insertOrUpdatePlayerData` with
  `data_version<=`, `insertPlayerUidByAccount`, `selectAllBlockData`, `insertOrUpdateBlockData`).
- hk4e-sources: `hk4e_common/src/mysql_op_home_data.cpp` (`insertOrUpdateHomeData`).
- hk4e-sources: `dbgate/src/service/data_version_mgr.cpp` (queued save skipping, used by 029).
- hk4e-sources: `dbgate/src/service/login_handler.cpp` (blob validation before write).
- Starlight: `Source/Starlight.SDK/Database/Sqlite/Entities/AccountEntity.cs`,
  `Source/Starlight.SDK/Database/Sqlite/SqliteAccountRepository.cs` (account columns).
- Starlight: `Source/Starlight.DbGate/DbGateConfig.cs` (provider enum), `StarlightDbContext.cs`.
- hk4e-api: `src/main/java/org/httpsrv/database/entity/Account.java`, `Ticket.java`.
- Grasscutter: `src/main/java/emu/grasscutter/database/DatabaseHelper.java` (per-entity
  collections: the shape this plan avoids).

## Tasks

- [x] Add `sqlx`, `zstd`, `thiserror`, `serde`, `tracing`, `tokio` to `[workspace.dependencies]`
  in sorted position; set up `crates/open-shen-data/Cargo.toml` features.
- [x] `config.rs`: `DatabaseConfig`, `Backend::from_url`; tests for schemes and the in-memory
  rule, failing first with `todo!()`.
- [x] `error.rs` and `rows.rs` types.
- [x] Write both `0001_initial.sql` files and the ledger's `0005_gacha_record.sql` and
  `0006_offline_op_dead.sql`; `Store::connect` with migrations; migration tests.
- [x] `tests/store.rs` suite skeleton instantiated per backend, every test `todo!()`-backed, run
  red.
- [x] SQLite: accounts and tokens; turn those tests green.
- [x] SQLite: uid allocation including the race test.
- [x] SQLite: player, block, home saves with `SaveOutcome`.
- [x] SQLite: offline op queue and the dead-letter list.
- [x] SQLite: bans, soft delete and purge; wish history; block delete.
- [x] SQLite: 023's settings, audit and permission replace methods on its `0002` and `0007`
  tables.
- [x] The feature split: `cargo check -p open-shen-data --no-default-features` passes.
- [x] Postgres: same operations; run the suite against a local Postgres.
- [x] `blob.rs` frame from 015 with its tests.
- [x] Create `crates/open-shen-data/INDEX.md` and `crates/open-shen-data/src/INDEX.md` per the
  agent-index skill, the in-game items on the `store.rs` entry.
- [x] Metrics above, with their counting test.
- [x] Full gate: fmt, clippy, test.
- [x] Apply the human answers to the M1 review's questions: `0008_offline_op_trimmed.sql` and the
  trim mark, a repeat delete keeps the first grace, `BlobError::Reserved`,
  `DataError::UidRangeExhausted`, one SQLite file per server.
- [x] 023's email-shaped name rule as the `account_name` unique key (`0009_account_name.sql`); run
  the suite against SQLite and a local Postgres.
- [x] Purge ordering: due rows oldest `purge_after` first.
- [x] Trim mark source: a trim raises the mark to `upto` itself.
- [x] Purge step order: each uid's purge deletes the data, then clears `purge_after`, in one
  transaction that rolls back when the clear misses.
- [x] Trim bound: an `upto` above the uid's last issued seq is `DataError::TrimPastIssued`.
- [x] Postgres append race: the append locks the trim mark row in a CTE; race test first.
- [x] After M6: MySQL and MongoDB backends as new `Store` variants and features, the suite in
  `tests/store.rs` instantiated for each.
- [x] dbgate, sdk and the all-in-one binary forward the `mysql` and `mongodb` features, so a
  deployment can pick them.
- [x] Setting stamps (023's settings follow-up): `put_setting` and `delete_setting` never move a
  row's `updated_at` back and return it, a delete keeps an empty-value row; store test first.

## Open questions

1. The human answer named `FOR UPDATE` inside a CTE, else a second statement. Both lock nothing
   before a uid's first trim, so the agent built an `ON CONFLICT DO UPDATE` upsert of the mark row
   in the CTE instead. It costs one row write per Postgres append and a `(uid, 0)` mark row for
   every uid that ever got an op. Keep the upsert, or switch to a literal `FOR UPDATE` and accept
   the race before a uid's first trim? Built: the upsert, and the MySQL append takes the same row
   lock. Answered (human, 11-26-2026): keep the upsert.
2. The MongoDB mapping lets a standalone server run the purge without a transaction, but says
   nothing of the offline op append, whose seq and queue limit races only a transaction closes.
   The built backend refuses a standalone server at connect. Keep that, or accept a standalone
   server with those races (or with a per-uid seq counter that drops the exact 1000 limit)?
   Recommended: keep the refusal; a one-member replica set is a single `mongod` flag and one
   command. Built: the refusal.
   the race before a uid's first trim? Recommended: keep the upsert. Built: the upsert, and the
   MySQL append takes the same row lock.
2. Answered (human answer 2026-11-26): accept a standalone MongoDB server. Offline op appends
   (and the player purge, which has no transaction there either) run without a transaction and
   accept the races; `connect` logs one `warn!` naming them. Was: the refusal at connect.

## Progress

- [11-16-2026] (07:04:51) Review fixes. `migrate` takes the migration lock before reading the
  ledger, so concurrent Postgres connects migrate once. `append_offline_op` counts and inserts in
  one statement, so racers cannot pass 1000. `allocate_uid` never writes a uid past `u32::MAX`.
  `update_account` no longer writes the ban and delete columns. `mark_player_deleted` leaves a
  purged uid alone. `purge_due` deletes the account before its tokens. `LengthMismatch.actual`
  counts the real length up to `MAX_UNCOMPRESSED + 1`. The Postgres suite runs each test in its
  own schema with no `format!` SQL, and prints a skip line when its URL is unset. Every behaviour
  fix but the `purge_due` reorder (a race no test can pin) has a test, seen failing first; no new
  in-game checks.
- [11-16-2026] (21:30:00) Cross-branch critique fixes. `DatabaseConfig` reads its timeouts as
  `acquire_timeout_ms` and `sqlite_busy_timeout_ms` integers, the `_ms` form 012 and 026 use, since
  a bare `Duration` only parsed as `{ secs, nanos }`; it denies unknown keys like 023's
  `SdkConfig`. The ledger test is renamed to what it checks: reserved rows (0003, 0004) have no
  file yet. Out-of-order 0003 and 0004 after 0007 stay as the ledger allocated them; sqlx and
  `migrate` match applied versions as a set. No new in-game checks.
- [11-16-2026] (12:48:11) Human answers applied. Offline op seqs survive a trim that
  empties the queue through `offline_op_trimmed` (0008); a repeat delete keeps the first grace; a
  purged uid keeps its tombstone, as built; `open` and `verify` reject nonzero reserved bytes; an
  exhausted uid range is `UidRangeExhausted`; `max_connections` stays `Option<u32>` and timeouts
  stay `_ms` keys; one SQLite file per server. 023's email-shaped name rule is the `account_name`
  unique key, kept by triggers (0009). Every new test was seen failing first except
  `purging_an_account_frees_its_names`, which guards the delete trigger. The suite ran against
  SQLite and Postgres 17. The purge ordering stays open; no new in-game checks.
- [11-16-2026] (13:00:08) Review fixes. A trim deletes no live row past its own mark, so an op
  appended between the mark and the delete keeps its seq; a purge keeps the uid's trim mark with
  its tombstone. `UidRangeExhausted` and the allocation text now say what the query checks: the
  highest uid from `first` up is `u32::MAX`. Open question 1 names both readings of the purge
  answer; open question 2 asks whether the mark should come from `upto`. Both new tests were seen
  failing first on SQLite and Postgres 17; no new in-game checks.
- [11-16-2026] (13:18:00) Cross-branch critique fixes. A purge raises the uid's trim mark to its
  highest live seq before deleting the queue, so live ops above the old mark never have their
  seqs reissued; the test was seen failing first. 029's purge text now describes the tombstone.
  No new in-game checks.
- [11-16-2026] (13:32:16) Human answers to open questions 1 and 2 applied. `purge_due` and
  `purge_due_players` take the due rows oldest `purge_after` first; the step order of the player
  purge stays as built. A trim raises the trim mark to `upto` itself; the purge keeps its mark
  from the highest live seq. The race test now expects the op appended after the mark above
  `upto`. All three new tests and the reworked race test were seen failing first; the suite ran
  against SQLite and Postgres 17. No new in-game checks.
- [11-16-2026] (13:49:49) Review fixes. `a_purge_never_deletes_an_op_appended_after_its_mark`
  runs the racing-append trigger against the purge, the one path where the cap at the mark in the
  trim delete still matters; it was seen failing with the cap removed. The `offline_op_trimmed`
  schema text names the mark as a seq floor, and the purge's live-row mark is tagged as the
  agent's. The purge step order goes back to the open questions, beside the unbounded `upto`
  mark. No new in-game checks.
- [11-16-2026] (14:39:30) Final cross-branch critique fixes. The trim race test
  `a_trim_never_deletes_an_op_appended_after_its_mark` is removed: with the mark at `upto` its
  stand-in append lands above `upto`, so it passed with the cap removed (seen). 029's trim text
  now names the mark step and the unbounded `upto`. Bounding `upto` stays open question 2; the
  Postgres append whose snapshot predates the mark is open question 3. The suite ran against
  SQLite and Postgres 17. No new in-game checks.
- [11-17-2026] (20:15:49) Human answers to the purge order and the trim bound applied.
  `purge_due_players` runs each uid's deletes and its `purge_after` clear in one transaction and
  rolls back when the clear misses; rule 1 names the purge as its one exception. A trim whose
  `upto` passes the uid's last issued seq is `DataError::TrimPastIssued` and writes nothing, so
  `a_trim_past_the_queue_raises_the_trim_mark_to_upto` is gone. The four new tests were seen
  failing first on SQLite and Postgres 17. The Postgres append race stays open question 1 (was
  3). No new in-game checks.
- [11-17-2026] (21:02:58) Review fixes. A uid whose purge fails is logged and skipped, so the
  uids after it still purge; the reworked test was seen failing first on SQLite and Postgres 17.
  The purge fixture now holds a `block`, `home` and `offline_op_dead` row too, and both purge
  transaction tests check every table; on Postgres they were seen failing with those deletes
  moved out of the transaction. Rule 3 names the trim's last issued read as its second exception,
  rule 1 and the MongoDB mapping say a backend without transactions keeps crash safety only, and
  open question 1 is restated for the append race the trim bound leaves open. No new in-game
  checks.
- [11-18-2026] (17:06:29) Human answer on the append and trim race applied. On Postgres the
  offline op append locks the uid's trim mark row inside its one statement, with an upsert in a
  CTE in place of `FOR UPDATE`, since `FOR UPDATE` locks nothing before a uid's first trim (tried:
  the race test failed on that case and passed once a mark row existed). SQLite keeps its plain
  statement. Rule 1 names the append's second table. The Postgres fixture of
  `a_purge_never_deletes_an_op_appended_after_its_mark` fires on update too, since an append now
  leaves a mark row (it failed on Postgres without that). The new Postgres-only race test was seen
  failing first (both appends took seq 2) and passes with the lock; the suite ran against SQLite
  and Postgres 17, and the full workspace gate passed. No new in-game checks.
- [11-18-2026] (17:21:03) Review fixes. The Postgres race test now also races a uid's first op,
  where the upsert inserts the mark row, and forces an append to take its snapshot before another
  append commits and a trim removes it, then checks its seq lands above the trim. That case was
  seen failing on a variant that locks the row but reads the mark from the snapshot, and the
  first-op case on a literal `FOR UPDATE` CTE; both pass on the upsert. Every poll in the test
  gives up after 10 s instead of hanging. The upsert form is open question 1 again until the human
  approves it. No new in-game checks.
- [11-18-2026] (19:02:51) From 027#permanent-ban-time (023, 027): storage is unchanged. A permanent
  ban stays `BAN_PERMANENT` in `banned_until`; the gate turns it into an end 50 years after the
  refusal when it answers `BLACK_UID`, for account and region bans alike. No store call stops
  revoking: the revoke choices are sdk's `Accounts`.
- [11-20-2026] (23:23:50) MySQL and MongoDB backends built as the `mysql` and `mongodb` features,
  both in `default`. The suite gained `file`, `sql` and `server_sql` lists and runs on all four
  backends; every MySQL and MongoDB test was seen failing on `todo!()` stubs first, then the
  whole suite ran green against MySQL 8.4, MariaDB 11 and a one-member MongoDB 8.0 replica set,
  with SQLite and Postgres 17 unchanged. Three things the stubs did not show were found on the
  way and fixed: racing MySQL account creates deadlock on the `account_name` keys and now retry,
  MariaDB ignores sqlx's `GET_LOCK(name, -1)` so the MySQL backend takes its own migration lock
  (the concurrent connect test caught it), and MongoDB reads a zero limit as none
  (`a_zero_limit_returns_no_rows`, seen failing first). A standalone MongoDB server is refused,
  open question 2. Exposing the features in dbgate, sdk and the all-in-one binary is a new open
  task. Two new in-game checks, both unticked.
- [11-21-2026] (01:50:38) Review fixes. MongoDB stamps a schema version on connect and refuses a
  database stamped newer, pinned to the ledger by its test; refuses a blob over its document
  limit by name; reads the live top seq before the trim mark. MySQL checks that its migration
  lock was granted and hashes the database name into it. The append race test runs on MySQL and
  MariaDB too, and the raw-access tests and the one-player purge failure test on MongoDB, through
  the new `raw` list. dbgate, sdk and the all-in-one binary forward `mysql` and `mongodb`, so the
  open task is done. Every new test was seen failing first except the ported ones, which pass on
  the existing code; the MySQL race test fails once the append's mark row lock is removed. No new
  in-game checks.
- [11-21-2026] (02:13:37) Second review: the untested MongoDB append race, the MySQL test user's
  privileges in `DEV_SETUP.md` and the blob ceilings' reach are recorded.
- [11-22-2026] (22:44:30) `gacha_records` takes `gacha_types: &[u32]` and lists them together
  (an `IN` list in SQL, `$in` in MongoDB; none lists nothing), for 063's Character Event Wish
  tab. No migration: `gacha_record_at` still serves the query. Written without a compile; the
  gate has not run.
- [11-26-2026] (18:52:25) Human answer 2026-11-26 to open question 2 applied: a standalone
  MongoDB server is accepted. `Topology::from_hello` reads `hello`; on a standalone server the offline op append
  and the player purge run their steps without a transaction, and `connect` logs one `warn!`
  naming the races. `DataError::MongoStandalone` is gone. The three topology tests were seen
  failing on a `todo!()` first; the standalone test (append, trim, purge, append) passed against
  a standalone MongoDB 8.0, and the MongoDB suite against a one-member 8.0 replica set. One new
  in-game check, unticked.
- [11-28-2026] (09:32:35) Coverage sweep of the 6 open items against main
  (`docs/plan-sweep-022-018-065-013-061-030-014-008`). No GAP, so no code changed.
  - STALE, the 6 `**In-game:**` items of the Tests list: copies of the checks `docs/CATALOGUE.md`
    holds under PLT-124, PLT-125 and PLT-111, where their state lives (all open there; none was
    run in this task). The list now names the catalogue features.
- [12-02-2026] (22:40:00) On `feat/dbgate-finished-res-collection-column` (QST-295): migration
  0011 adds `player.finished_res_collections` on every SQL backend, MongoDB maps it as an array
  field with `SCHEMA_VERSION` 11 (layout in 029). Test
  `the_player_row_keeps_the_finished_res_collections_of_its_last_save`.
