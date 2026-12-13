# Index of `src/`

Sources of `open-shen-data`: `Store`, its three sqlx backends and its MongoDB backend, row models,
`DataError` and the `SealedBlob` frame.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `backend/mod.rs`: Backend module list, each behind its feature.
- `backend/mongo.rs`: `MongoStore`: a collection per table, the schema version stamp, the command
  grant rewrite below stamp 12 under a lease in `counter` and the index set made on connect, the
  offline op append and the player purge in transactions (none on a standalone server,
  `Topology`), the blob size check.
- `backend/mysql.rs`: `MySqlStore` and its own statements: update-then-insert saves, the trim mark
  row lock in the offline op append, deadlock retries, the MySQL migrator and its named lock, the
  command grant rewrite.
- `backend/postgres.rs`: `PgStore` connect options and the embedded Postgres migrator.
- `backend/sql.rs`: `SqlStore<DB>`, every operation's SQL shared by SQLite and Postgres (the
  Postgres offline op append alone locks the trim mark row), the one-time command grant rewrite
  that claims migration 0012's `pending_data_migration` row, and the column decoding into
  `Corrupt` and the migration runner MySQL shares too.
- `backend/sqlite.rs`: `SqliteStore` connect options (WAL, busy timeout) and the embedded SQLite
  migrator.
- `blob.rs`: `SealedBlob` frame (`OSSV` header, zstd with checksum), `BlobKind` size limits,
  `BlobError`; compiled without the backend features for game and multi.
- `config.rs`: `DatabaseConfig`, `Backend::from_url`, pool size and the in-memory SQLite rule.
- `error.rs`: `DataError`; `Sql` and `Migrate` with an sqlx backend, `MySqlMigrationLock` with
  `mysql`, `Mongo`, `MongoNoDatabase`, `MongoSchemaTooNew` and
  `MongoBlobTooLarge` with `mongodb`, `BackendDisabled` with any backend.
- `lib.rs`: Re-exports only.
- `rows.rs`: Row and write models, `DataVersion`, `OfflineOpSeq`, `OfflineOpRequestId`,
  `MultiBlobKey` and `MultiBlobRecord`, `TokenKind`, `ApiKeyRow`, `IdentityRow`, `SaveOutcome`,
  `BAN_PERMANENT`, the server plugin rows (`PluginKvRow`, `PluginKvExpect`, `PluginKvWrite`,
  `PluginKvWritten`), their key, value and row limits and `check_plugin_kv`.
- `store.rs`: `Store` enum dispatching to a backend (`live_tokens`, an account's unexpired tokens
  of one kind), `db_operation_seconds`, `db_errors_total` and
  `db_saves_total` metrics, save outcome logging, and the limits, integer conversions and
  per-account command grant rewrite every backend shares; `plugin_kv_write` built from each
  backend's one-statement row steps (count, insert, update and remove at a version), with
  clock-seeded versions and lists held to a byte budget (`ListBudget`); `save_multi_blob` built
  the same way from `create_multi_blob` and `update_multi_blob` (only one past the stored version,
  an identical resend counted as written).
