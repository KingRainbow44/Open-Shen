# Index of `src/`

Sources of `open-shen-data`: `Store`, its three sqlx backends and its MongoDB backend, row models,
`DataError` and the `SealedBlob` frame.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `backend/mod.rs`: Backend module list, each behind its feature.
- `backend/mongo.rs`: `MongoStore`: a collection per table, the schema version stamp and the index
  set made on connect, the offline op append and the player purge in transactions (none on a
  standalone server, `Topology`), the blob size check.
- `backend/mysql.rs`: `MySqlStore` and its own statements: update-then-insert saves, the trim mark
  row lock in the offline op append, deadlock retries, the MySQL migrator and its named lock.
- `backend/postgres.rs`: `PgStore` connect options and the embedded Postgres migrator.
- `backend/sql.rs`: `SqlStore<DB>`, every operation's SQL shared by SQLite and Postgres (the
  Postgres offline op append alone locks the trim mark row), and the column decoding into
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
  `MultiBlobKey` and `MultiBlobRecord`, `TokenKind`, `SaveOutcome`, `BAN_PERMANENT`.
- `store.rs`: `Store` enum dispatching to a backend, `db_operation_seconds`, `db_errors_total` and
  `db_saves_total` metrics, save outcome logging, and the limits and integer conversions every
  backend shares.
