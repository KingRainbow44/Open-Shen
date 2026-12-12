# Index of `open-shen/`

The published facade crate: the logic crates and servers re-exported behind Cargo features, and
the all-in-one `open-shen` binary.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `CHANGELOG.md`: Changes to the kept-stable surface, plugin contract lines naming their
  `PLUGIN_API` (`(plugin API 1)`).
- `src/all_in_one/edge.rs`: sdk with dispatch's router merged onto its listener, sdk's `unknown`
  answering every route's wrong methods, `EdgeError`.
- `src/all_in_one/mod.rs`: The all-in-one: `plan_servers` (multi and admin in the `Services` stage),
  the forced in-process broker and `mem` tunnel, the default `sqlite://data/accounts.db` and
  `sqlite://data/region-<name>.db`, start order gated on each server's `server.ping` (60 s for the
  game's stage, 5 s for the rest), the game from `GameBuilder::stock` with its `[plugins]` and
  stdin console (the
  gate reads stdin only when that console is off, and runs one udp shard unless set), a
  `shutdown_timeout_ms` within the game's save drain refused, the game's `quest-report` and
  `watcher-report` subcommands, `--watch-pid`, `[sdk] pack_path` defaulted from `[resources] path`,
  and with feature `plugins` one `admit` pass over new plugins for all its servers before any of
  them loads its config.
- `src/all_in_one/stages.rs`: `Stage`, `StageRunner`, `ShutdownBudget` and `RunOutcome`: stages
  stop from `Edge` to `Registry` within one `[server] shutdown_timeout_ms`, the game's save drain
  and a margin kept from the stages before `World`.
- `src/bin/open-shen.rs`: The `open-shen` binary, `all_in_one::main`.
- `src/lib.rs`: Re-exports: `bootstrap`, `crypto`, `data`, `ecs`, `proto`, `protobuf`,
  `resources`, `transport`, `types`, `game`, `feature`, `world` and `servers`; tests pinning the
  features and the changelog.
- `tests/deploy_files.rs`: Values the Dockerfile ignore list, compose files (with their inlined
  configs, Caddyfile and NATS config), image and release workflows must share with the code:
  ports, health checks, grace period, dispatch paths, and the release archive names
  `QUICK_START.md` gives.
