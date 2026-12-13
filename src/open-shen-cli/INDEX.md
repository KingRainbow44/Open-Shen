# Index of `open-shen-cli/`

The operator CLI over a region's admin gRPC API, one request per run or a `shell` of command
lines, for Compose deployments and shells on the host.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/args.rs`: The clap tree (`account`, `player`, `server`, `mail global`, `activity
  calendar` with its `disable-banner` and `enable-banner` shorthands, `offline-op dead`, `proto`, `maintenance`, `audit`, `api-key`, `plugins`, `run`, `shell`, `login`, `logout`), the
  `OPEN_SHEN_ADMIN_*`, `OPEN_SHEN_SDK_URL` and `OPEN_SHEN_OPERATOR_*` fallbacks, `ID:COUNT` items, RFC 3339 times, `KIND:P,...` calendar conditions,
  `<Message>.<field>=<number>` remaps, the plain `http://` loopback-only rule and the `run` words
  quoted for the game's line grammar; `command`, the tree with `--language` and its help read from
  `operator.ftl`, and `language`, the tag read ahead of clap.
- `src/main.rs`: The operator's `Locale` every printed line is read in, connect (TLS with the
  system roots plus `--ca`), the bearer token and the stored operator token as `x-operator-token`,
  `login` and `logout` against sdk's `/operator/*`, one call per command, the password read from stdin,
  export files written and read as `PlayerExport`, a banner payload file, a refused `run` line
  printed as `shell` prints it, exit codes.
- `src/operator.rs`: `OperatorToken`, the operator token file (`default_path`, `store` with mode
  0600, `load`, `remove`) and the header sent from it or `OPEN_SHEN_OPERATOR_TOKEN`.
- `src/output.rs`: `Reply`, text lines and JSON output (an export without its blobs, a full
  dead-op page ending with the next cursor, an audit row with its typed and canonical line, a new
  API key on its own line, each server's plugins with their sandbox), the
  exit code of each gRPC status, a command's styled lines in ANSI color on a terminal, tinted by
  its status, and its plain lines without control characters.
- `src/shell.rs`: `shell`: a line editor over `RunCommand`, Tab completion and argument shapes
  through `SuggestCommand`, paged `help` through `ListCommands`, the `target` the prompt shows,
  Ctrl-C while a call waits.
