# Index of `open-shen-commands/`

The pure command tree: building, parsing, permissions, suggestions, usage and help for console
and chat commands, with no game types; the game supplies handlers, lookups and players.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/arg.rs`: `ArgType` (int, float, word, choice, lookup, player, greedy, repeat), `ArgValue`,
  single-word parsing and canonical forms.
- `src/args.rs`: `Args`, the parsed values by name, with getters that return `Failure` instead of
  panicking.
- `src/error.rs`: `ParseError` and `ErrorKind` with their messages, `Failure` for handlers, the
  did-you-mean over `strsim`.
- `src/grant.rs`: Permissions a path needs, `.others` and `command.selector.many` after target
  expansion, `allows_path` and `allows_any`.
- `src/help.rs`: The `help` builtin: the command list a caller may run, one command's usage,
  aliases and nodes.
- `src/lib.rs`: Module list and the crate's re-exports.
- `src/line.rs`: `run_line`, one typed line to `LineOutcome`: run, reply, set target, invalid or
  denied.
- `src/lookup.rs`: The `Lookup` trait the game implements, `LookupKey`, `Resolved` and
  `Candidate`.
- `src/named.rs`: Named parameter words: `lv90`, `lv=90`, `level=90`.
- `src/parse.rs`: The walk over a tree: literals first, backtracking, furthest error, the omitted
  target slot, named parameters, `Parsed` and its canonical args.
- `src/player.rs`: `PlayerSpec` selectors and nicknames, the `Players` trait, `Caller` and
  expansion to uids.
- `src/reader.rs`: The tokenizer, byte for byte the game console's, with spans, partial reads and
  `quote`.
- `src/registry.rs`: `CommandRegistry` with the `help` and `target` builtins, and every build
  check on names, nodes, arguments and parameters.
- `src/render.rs`: The plain renderer: `Error: ` prefix and caret lines under error spans.
- `src/suggest.rs`: Completion at a cursor: commands, literals, players, lookup names, parameters
  and hints.
- `src/testing.rs`: Test-only fixtures: a stub pack, online players and sample commands.
- `src/text.rs`: `Style`, `Span`, `Text`, `Reply` with its chat `breaks`, and the `text!` macro.
- `src/tree.rs`: `CommandTree`, its nodes and the builder: `command`, `literal`, `arg`, `player`,
  `legacy`.
- `src/usage.rs`: Usage lines generated from a tree, for help and parse errors.
- `src/wire.rs`: `FlatTree`, the serde form other servers receive, its stable hash and its
  checked rebuild.
