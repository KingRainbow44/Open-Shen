# Index of `console/`

Admin commands on the game server: command specs, the registry, argument parsing with pack
names, the shared line path, the executor, the admin subjects and the stdin frontend.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `args.rs`: `tokenize` (quotes and `\"`), `ArgReader` (numbers, ranges, finite floats, flags,
  ids or pack names through `Names`), `ArgError`.
- `commands.rs`: The stock specs (`help`, `target`, `give`, `tp`, `spawn`, `prop`) and their
  parsers into `AdminOp`.
- `exec.rs`: `exec`, one `AdminOp` on a player entity (grant, transfer, monster and gadget
  spawn, prop, custom), `ExecError` and its `AdminError` mapping.
  - [ ] **In-game:** log in, type `give 202 1000 @<uid>` on the game's stdin; the reply says
    `gave 1000 x 202` and the Mora count in the open bag rises by 1000 without a relog.
  - [ ] **In-game:** type `tp 2000 250 -1000 3 @<uid>` on stdin; the loading screen runs and
    the avatar stands at that spot in Teyvat.
  - [ ] **In-game:** type `spawn monster 21010101 3 @<uid>` on stdin; three hilichurls appear
    at the avatar.
- `frontend.rs`: `run_line` (line grammar, `@uid`, remembered target, local then remote lookup,
  permission check with `.others`, parse), `required`, `render`, `LineInput`, `LineResult`.
- `handle.rs`: `ConsoleHandle` (also `RuntimeEnv.console`, so a world reaches it), `LineCall`,
  `Executed`, `TargetChange`, and `Console`, the one path every frontend awaits (refusal audit
  rows, the node table refresh, ops routed on `RuntimeEnv.audits`, so shutdown drains one past
  the reply deadline).
- `mod.rs`: `CommandSpec`, `TargetRule`, `SpecKind` (`Op`, `Custom`, `Builtin`), `OpParser`,
  `CustomExec`, `Builtin`, the `Commands` world resource.
- `registry.rs`: `CommandRegistry` (lookup by name or alias in any case, `custom`, `visible_to`)
  and the build checks, `CommandError`.
- `remote.rs`: `RemoteCommands` from node's `ListCommandsRsp`, `command_info`, `reported`, the
  `TargetRule` and `CommandTargetRule` conversions.
- `serve.rs`: `R.game.{id}.admin.command`, `R.game.{id}.admin.run`, `R.game.server.announce`
  and the 30 s command table refresh; `announce_notify`.
- `stdin.rs`: `run_stdin` (lines read on a plain thread) and `serve_with_stdin`, which the game
  binary and the all-in-one run; SIGTTIN is ignored, so a background read ends the reader.
