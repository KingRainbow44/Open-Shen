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
- `src/all_in_one/mod.rs`: The all-in-one: `plan_servers` (multi and admin in the `Services`
  stage), the forced in-process broker and `mem` tunnel, the default `sqlite://data/accounts.db` and `sqlite://data/region-<name>.db`, start
  order gated on each server's `server.ping` (60 s for the game's stage, 5 s for the rest), the
  game from `GameBuilder::stock` with its stdin console, a `shutdown_timeout_ms` within the
  game's save drain refused, the game's `quest-report` and `watcher-report` subcommands, and
  `[sdk] pack_path` defaulted from `[resources] path`.
- `src/all_in_one/stages.rs`: `Stage`, `StageRunner`, `ShutdownBudget` and `RunOutcome`: stages
  stop from `Edge` to `Registry` within one `[server] shutdown_timeout_ms`, the game's save drain
  and a margin kept from the stages before `World`.
- `src/bin/open-shen.rs`: The `open-shen` binary, `all_in_one::main`.
  - [ ] **In-game:** with no Docker, run `cargo run -p open-shen --bin open-shen -- --config
    resources/open-shen.example.toml`, point the patched 7.2 client at `http://127.0.0.1:8080`
    and log in on a new account; the avatar spawns and can walk.
  - [ ] **In-game:** while walking in the all-in-one, press Ctrl-C once; the log shows the stages
    stopping from `Edge` to `Registry` with none aborted for overrunning `shutdown_timeout_ms`,
    the process exits 0, and after a restart the avatar spawns where it stood.
  - [ ] **In-game:** in the all-in-one, open a chest and press Ctrl-C at once; the log shows
    `World` stopping no later than 20 s after `Edge` and no player named lost; after a restart
    the chest is opened and its rewards are in the bag.
  - [ ] **In-game:** in the all-in-one with the example's `[multi]`, log in, open the mailbox and
    the friend list; both answer at once instead of timing out, and the log shows multi serving
    its services and no social or mail request timing out.
  - [ ] **In-game:** with `[admin]` uncommented in the example file (loopback) and
    `OPEN_SHEN_ADMIN_TOKEN` set to a 32-byte token, start the all-in-one and run
    `open-shen-cli server list` with the same variable; it lists the region's servers with admin
    among them, and the log shows admin listening on `127.0.0.1:22400` (plaintext).
  - [x] **In-game:** while logged in to the all-in-one, fetch `http://127.0.0.1:9464/metrics`; the
    game's online player gauge reads 1 and its input counter rises between two fetches while the
    avatar walks.
- `src/lib.rs`: Re-exports: `bootstrap`, `crypto`, `data`, `ecs`, `proto`, `protobuf`,
  `resources`, `transport`, `types`, `game`, `feature`, `world` and `servers`; tests pinning the
  features and the changelog.
- `tests/deploy_files.rs`: Values the Dockerfile ignore list, compose files, `Caddyfile` and
  image workflow must share with the code: ports, health checks, grace period, dispatch paths.
