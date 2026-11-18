# Index of `resources/`

Files the servers and their deployments read at run time: config, keys, compose files.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `keys/`: The committed community key set (`server.der`, `password.der`, `client/<id>.der`),
  the default `[crypto] keys_dir`.
- `open-shen.example.toml`: Every section the all-in-one starts, on the in-process broker with
  SQLite under `data/`.
