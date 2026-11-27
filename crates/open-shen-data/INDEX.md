# Index of `open-shen-data/`

Storage layer that sdk and dbgate open: SQLite, Postgres and MySQL backends on sqlx, a MongoDB
backend, embedded schema migrations, row models, and the sealed blob frame every server shares.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `migrations/`: `sqlite/`, `postgres/` and `mysql/` hold the same numbered files, numbered from
  plan 014's migration ledger; sqlx checksums applied files, so they are never edited.
- `src/`: The crate source, indexed in `src/INDEX.md`.
- `tests/store.rs`: One `Store` suite instantiated for SQLite (in memory or a temp file), and for
  Postgres, MySQL and MongoDB when `OPEN_SHEN_TEST_POSTGRES_URL`, `OPEN_SHEN_TEST_MYSQL_URL` and
  `OPEN_SHEN_TEST_MONGODB_URL` are set; the `db_saves_total` and ledger tests, and the
  standalone MongoDB append, trim and purge when `OPEN_SHEN_TEST_MONGODB_STANDALONE_URL` is set.
