# Index of `open-shen-command-dispatch/`

Runs the lines the command tree parsed: aims them at a player, sends them through the router or
runs them on this process, and writes the audit rows the router never sees.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/aim/form.rs`: `aimed`, a parsed line's `Aim`, whether it fell back on the remembered target,
  the args its handler gets and its `Form`, the canonical line with any target written in, and its
  canonical and typed words (quotes kept) for a routed command; a legacy line's words as args, as
  typed and as a line (`Form::Legacy`, `LegacyWord`, `legacy_args`, `legacy_line`), for tree-less
  peers and kept for one release.
- `src/aim/mod.rs`: `aim`, a line's target down to one uid or `@a`/`@w`, its refusal a message id (a
  legacy line's `@<uid>`, `@s`, `@a` or `@w` word through `take_selector`, for tree-less peers and
  kept for one release, the remembered target, the caller), `anchor`, the player whose world `@w`
  means, and `refused`, the `.others` and `command.selector.many` grants that adds (`.others` for a
  position's player too).
- `src/aim/online.rs`: `OnlineTable`, node's online table as last fetched, the `Players` the
  `player` argument resolves nicknames and bare uids against, and `Watched`, when a line needs a
  fresh one: a miss that matters, at most once a second, or a hit on a table 30 seconds old.
- `src/audit.rs`: `Row`, the audit entry of a refusal or a local run, with the typed and
  canonical line.
- `src/dispatch.rs`: `Dispatcher` (one `Line` in, one `Executed` out, `execute_audited` for
  `admin.run`, `suggest` at a cursor (`suggest_with` over `players` gathered beforehand), the
  unknown-name refresh of other games' commands, a routed op carrying the line's grants and
  language, the online table fetched again for a line naming a player it may lack, one fetch
  shared by overlapping lines, `online` by nickname prefix (`online_cached` without fetching), `@a` and `@w` asked of node and the
  hosting game, a holder of a node under a raw-words tree's own let through for its game to
  check, a warning per command on each power-of-two refresh, `replace_local` for a rebuilt
  local registry), `TargetChange`, `Remembers` (a
  `target` line is refused where the frontend keeps no target), the refusal row of a line the
  caller may not run, `~` positions made absolute against the caller's `origin` once the grants
  pass and before any op is built (read only for a player's line with a `~` word; refused for a
  moved player outside the caller's world).
- `src/fan_out.rs`: `fan_out`, at most `MAX_FAN_OUT` calls in flight, each on the deadline `track`
  gives it, cut off at `FAN_OUT_DEADLINE`, none sent with under `MIN_CALL_TIME` of it left, and
  `fold`, a count line (none confirmed in time when every call ran out of time), then the replies
  once when alike, else a line per failure (an unsent call's naming its player, a late one's saying
  it may still finish, a remote's own timeout as it came, an error reply's), per warning in the
  warning color and per reply, cut to "...and N more.", with the worst status when none failed.
- `src/hook.rs`: `Hooks`, what the game supplies (`prepare`, `run_local`, `track` with its
  per-call deadline, `remote` by the tree hash another game sent, `lookup`, `locale`, the `Context` locale
  of a line's language, `origin`, where a
  player stands, `same_world`, `admit`, which may refuse an `Attempt` before it runs,
  `operator`, the key a caller's account calls are signed with), `Call` (with the canonical and typed words a routed world command
  carries), `Prepared` (`Proto`, a gate change for the router's `proto_op`), `AccountCall`.
- `src/lib.rs`: The crate's public items.
- `src/outcome.rs`: A finished call's reply or error as a `Reply`.
- `src/remote.rs`: `install`, node's `ListCommandsRsp` as the registry's remote commands, each row
  read by `CommandInfo::row_tree` and routed by the hash it came with (none for a tree-less peer's
  raw-word row, kept for one release); rows with no player target or listed twice skipped at debug;
  `Installed`, the warnings a refresh owes and the nodes of the trees it read as raw words.
