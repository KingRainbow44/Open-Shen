# Index of `open-shen-bootstrap/`

Process plumbing every server shares: the TOML config document with its environment overlay, the
common config sections, logging, metrics, signal-driven shutdown, the HTTP listener helper and the
generic `main` every server binary calls.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/args.rs`: `parse_args` for `--config <path>`, `--watch-pid <pid>`, `--health`, `--help`,
  `--version`.
- `src/config/doc.rs`: `ConfigDoc` (file resolution, `file`, `section`, `section_or_default`,
  `set`, `remove`), `ConfigSource`, `ConfigError`.
- `src/config/env.rs`: `OPEN_SHEN__SECTION__KEY` overlay onto the TOML table, `EnvError`.
- `src/config/mod.rs`: `[server]` (`ServerSection`), `CommonConfig` and the server's `Identity`,
  `[logging]` (`LoggingConfig`, `LogFormat`), `[crypto]` (`CryptoConfig`) and `[plugins]`.
- `src/config/plugins.rs`: `[plugins]` (`PluginsConfig`): `dir`, `enabled`, `cache_dir` and the
  operator's table per plugin (`PluginConfig`, `SandboxConfig`, `MountConfig`).
- `src/entry.rs`: `main` and `main_with`, the generic server entry point (`main_with` runs a
  `Prepare` hook on the config before `load`, never on `--health`), its `Exit` codes, `classify`,
  which fails a server that stops before shutdown, and `log_config`.
- `src/health.rs`: `ping`, one `server.ping` to a server's own subject, and the `--health` probe
  (exit 0 on an answer within 2 s, else 1).
- `src/http/client_ip.rs`: Feature `http`: `HttpConfig` (`listen` and the trusted proxy keys sdk
  and dispatch share), `ProxyRange`, `HttpConfig::client_ip`: `CF-Connecting-IP` when switched
  on, the counted `X-Forwarded-For` hop (a port allowed), then the peer; headers only from a
  trusted proxy.
- `src/http/limiter.rs`: Feature `http`: `AddressLimiter`, a sliding window of attempts per
  client address in amortised O(1), at most 65,536 attempts remembered (the oldest forgotten
  first), and `per_host` (IPv6 per /64).
- `src/http/mod.rs`: Feature `http`: `HttpService` and `serve_http`, the listener sdk and dispatch
  share; handlers see the peer through `ConnectInfo<SocketAddr>`.
- `src/lib.rs`: Re-exports only.
- `src/logging.rs`: `init_logging`: `EnvFilter` from `RUST_LOG` or `[logging] level`, behind an
  `async_nats=warn` cap either can override, left off when they are already quieter; one-line
  `text` (the default), multi-line `pretty` or `json` to stdout through a lossy non-blocking
  writer; `LogGuard` flushes it on drop and reports dropped lines on stderr. `print_logs_with`
  sends the lines to a `LinePrinter` instead (the console editor's) until its `PrinterGuard` drops.
- `src/metrics.rs`: `[metrics]` (`MetricsConfig`), on `0.0.0.0:9464` by default;
  `install_metrics` sets the Prometheus recorder, labelled `process`, `region` and `server_id`,
  and its future refreshes the process CPU counter and resident memory gauge (Linux) every 5 s.
- `src/shutdown.rs`: `ShutdownSignal`: SIGINT, SIGTERM or SIGHUP (Ctrl-C, Ctrl-Break or a closed
  console on Windows) or a `request_shutdown` call cancels its token, a second one other than
  SIGHUP exits with 130;
  `shutdown_when_exits`, the `--watch-pid` request once that process exits (a synchronize wait on
  Windows, a `kill(pid, 0)` poll on Unix).
- `tests/hangup.rs`: SIGHUP shuts down, and a repeated one never forces the exit.
- `tests/metrics_disabled.rs`: `install_metrics` with `enabled = false` sets no recorder.
