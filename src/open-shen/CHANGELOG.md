# Changelog

Changes to the kept-stable surface of `open-shen`: config keys and their environment names,
`--config` and `--health`, metric names under `/metrics`, the server library shape, the game
builder, the plugin contract and broker subject names. Everything else the facade re-exports may
change in any commit. A plugin contract entry names the `PLUGIN_API` it applies to.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [Unreleased]

### Added

- The plugin contract (plugin API 1): `Plugin` with its `api` literal checked against
  `PLUGIN_API`; the `Registrar` methods `add`, `has`, `init_world`, `tick`, `react`,
  `on_notify`, `on_request`, `on_request_fallback`, `on_event`, `on_intent`, `on_player`,
  `login_notify` and `persist`; `HandlerCtx`, `Phase`, `PlayerPhase` and `LoginRank`.
- Persistence in the plugin contract (plugin API 1): `PersistEntry` with `SaveCx`, `DirtyCx` and
  `LoadCx`; `LoadCx::link` with its `LinkSlot`, the restore restart when a tag links an object no
  tag claimed, `SaveCx::unresolved` and `changed_on_entities`.
- The config file: `--config`, else `OPEN_SHEN_CONFIG`, else `./open-shen.toml`, with
  `OPEN_SHEN__SECTION__KEY` overrides whose values parse as TOML values.
- `[server]` (`region`, `id`, `shutdown_timeout_ms`), `[logging]` (`level`, `format` as `text`,
  `pretty` or `json`) and `[metrics]` (`enabled`, `listen`).
- `GET /metrics` in the Prometheus text format on every server, labelled `process`, `region` and
  `server_id`.
- `--health`: exit 0 when the server answers its own `server.ping` within 2 s, else 1.
- The server library shape: `load_config(&ConfigDoc)` and `run(config, broker, shutdown)`.
