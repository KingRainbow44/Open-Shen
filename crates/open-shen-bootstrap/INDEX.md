# Index of `open-shen-bootstrap/`

Process plumbing every server shares: the TOML config document with its environment overlay, the
common config sections, logging, signal-driven shutdown and the HTTP listener helper.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/args.rs`: `parse_args` for `--config <path>`, `--health`, `--help`, `--version`.
- `src/common.rs`: `[server]` (`ServerSection`), `CommonConfig` and the server's `Identity`,
  `[logging]` (`LoggingConfig`, `LogFormat`) and `[crypto]` (`CryptoConfig`).
- `src/doc.rs`: `ConfigDoc` (file resolution, `section`, `section_or_default`), `ConfigSource`,
  `ConfigError`.
- `src/entry.rs`: `main`, the generic server entry point (config, logging, the node's own hub,
  metrics, broker, signals, then `run`), `Exit` codes and `classify`, which fails a server that
  stops before shutdown. `--health` exits 1 until the probe exists.
- `src/env.rs`: `OPEN_SHEN__SECTION__KEY` overlay onto the TOML table, `EnvError`.
  - [ ] **In-game:** start the all-in-one with `OPEN_SHEN__GAME__RUNTIME__TICK_HZ=20` and log in;
    the startup log lists `game.runtime.tick_hz` as overridden and walking still works.
- `src/http.rs`: Feature `http`: `HttpService` and `serve_http`, the listener sdk and dispatch share.
- `src/lib.rs`: Re-exports only.
- `src/logging.rs`: `init_logging`: `EnvFilter` from `RUST_LOG` or `[logging] level`; one-line
  `text` (the default), multi-line `pretty` or `json` to stdout.
- `src/metrics.rs`: `[metrics]` (`MetricsConfig`), on `0.0.0.0:9464` by default;
  `install_metrics` sets the Prometheus recorder, labelled `process`, `region` and `server_id`.
  - [ ] **In-game:** while logged in to the all-in-one, fetch `http://127.0.0.1:9464/metrics`; the
    game's online player gauge reads 1 and its input counter rises between two fetches while the
    avatar walks.
- `src/shutdown.rs`: `ShutdownSignal`: SIGINT or SIGTERM (Ctrl-C on Windows) cancels its token, a
  second one exits with 130.
  - [ ] **In-game:** while walking in the all-in-one, press Ctrl-C once; the log shows the stages
    stopping from `Edge` to `Registry`, the process exits 0 within 30 s, and after a restart the
    avatar spawns where it stood.
- `tests/metrics_disabled.rs`: `install_metrics` with `enabled = false` sets no recorder.
