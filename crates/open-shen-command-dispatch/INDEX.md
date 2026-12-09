# Index of `open-shen-command-dispatch/`

Runs the lines the command tree parsed: aims them at a player, sends them through the router or
runs them on this process, and writes the audit rows the router never sees.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/audit.rs`: `Row`, the audit entry of a refusal or a local run, with the typed and
  canonical line.
- `src/dispatch.rs`: `Dispatcher` (one `Line` in, one `Executed` out, `execute_audited` for
  `admin.run`, `suggest` at a cursor (`suggest_with` over `players` gathered beforehand), the
  unknown-name refresh of other games' commands, a routed op carrying the line's language),
  `TargetChange`, the refusal row of a line the caller may not run, the legacy line's canonical
  form and arguments.
- `src/expand.rs`: `aim`, a line's target down to one uid (a legacy line's `@<uid>` word, the
  remembered target, the caller), and `refused`, the `.others` grant that adds.
- `src/hook.rs`: `Hooks`, what the game supplies (`prepare`, `run_local`, `track`, `remote`,
  `lookup`, `players`), `Call`, `Prepared`, `AccountCall`.
- `src/lib.rs`: The crate's public items.
- `src/outcome.rs`: A finished call's lines or error as a `Reply`.
- `src/remote.rs`: Node's `ListCommandsRsp` as `legacy` trees, rows with no player target skipped
  and an alias already taken dropped.
