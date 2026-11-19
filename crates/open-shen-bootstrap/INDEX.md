# Index of `open-shen-bootstrap/`

Process plumbing every server shares: the TOML config document with its environment overlay, the
common config sections, logging, metrics, signal-driven shutdown, the HTTP listener helper and the
generic `main` every server binary calls.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/args.rs`: `parse_args` for `--config <path>`, `--health`, `--help`, `--version`.
- `src/client_ip.rs`: Feature `http`: `HttpConfig` (`listen` and the trusted proxy keys sdk and
  dispatch share), `ProxyRange`, `HttpConfig::client_ip`: `CF-Connecting-IP` when switched on,
  the counted `X-Forwarded-For` hop (a port allowed), then the peer; headers only from a trusted
  proxy.
- `src/common.rs`: `[server]` (`ServerSection`), `CommonConfig` and the server's `Identity`,
  `[logging]` (`LoggingConfig`, `LogFormat`) and `[crypto]` (`CryptoConfig`).
- `src/doc.rs`: `ConfigDoc` (file resolution, `section`, `section_or_default`, `set`, `remove`),
  `ConfigSource`, `ConfigError`.
- `src/entry.rs`: `main`, the generic server entry point, its `Exit` codes, `classify`, which
  fails a server that stops before shutdown, and `log_config`.
- `src/env.rs`: `OPEN_SHEN__SECTION__KEY` overlay onto the TOML table, `EnvError`.
  - [ ] **In-game:** start the all-in-one with `OPEN_SHEN__GAME__RUNTIME__TICK_HZ=20` and log in;
    the startup log lists `game.runtime.tick_hz` as overridden and walking still works.
- `src/health.rs`: `ping`, one `server.ping` to a server's own subject, and the `--health` probe
  (exit 0 on an answer within 2 s, else 1).
- `src/http.rs`: Feature `http`: `HttpService` and `serve_http`, the listener sdk and dispatch
  share; handlers see the peer through `ConnectInfo<SocketAddr>`.
- `src/lib.rs`: Re-exports only.
- `src/limiter.rs`: Feature `http`: `AddressLimiter`, a sliding window of attempts per client
  address in amortised O(1), at most 65,536 attempts remembered (the oldest forgotten first), and
  `per_host` (IPv6 per /64).
- `src/logging.rs`: `init_logging`: `EnvFilter` from `RUST_LOG` or `[logging] level`, behind an
  `async_nats=warn` cap either can override, left off when they are already quieter; one-line
  `text` (the default), multi-line `pretty` or `json` to stdout.
- `src/metrics.rs`: `[metrics]` (`MetricsConfig`), on `0.0.0.0:9464` by default;
  `install_metrics` sets the Prometheus recorder, labelled `process`, `region` and `server_id`.
  - [x] **In-game:** while logged in to the all-in-one, fetch `http://127.0.0.1:9464/metrics`; the
    game's online player gauge reads 1 and its input counter rises between two fetches while the
    avatar walks.
- `src/shutdown.rs`: `ShutdownSignal`: SIGINT or SIGTERM (Ctrl-C on Windows) cancels its token, a
  second one exits with 130.
  - [ ] **In-game:** while walking in the all-in-one, press Ctrl-C once; the log shows the stages
    stopping from `Edge` to `Registry` with none aborted for overrunning `shutdown_timeout_ms`,
    the process exits 0, and after a restart the avatar spawns where it stood.
- `tests/metrics_disabled.rs`: `install_metrics` with `enabled = false` sets no recorder.
