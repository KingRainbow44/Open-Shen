# Index of `open-shen-commands/`

The pure command tree: building, parsing, permissions, suggestions, usage and help for console
and chat commands, with no game types; the game supplies handlers, lookups and players.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/arg/args.rs`: `Args`, the parsed values by name and the caller's `Locale`, with getters that
  return `Failure` instead of panicking; `destinations`, the players its positions name, and
  `resolve_positions`, which makes every `~` absolute.
- `src/arg/lookup.rs`: The `Lookup` trait the game implements, `LookupKey` with its wire names and
  unknown-key fallback and `noun`, its `commands-noun-*` message, `Resolved` and `Candidate`, whose
  `reads_back` says whether its name, quoted into a positional slot, resolves to it alone
  (completion and GM talk's `unique` both ask it; after `key=` no quote may open, which completion
  alone checks). A build older than a key reads it as unknown, so mid-upgrade the narrowed keys
  (`catchable_monster` and the like) complete nothing there.
- `src/arg/mod.rs`: `ArgType` (int, float, duration, word, choice, lookup, player, position,
  location, greedy, repeat, and the unknown-type fallback), `ArgValue`, single-word parsing and
  canonical forms;
  `duration_seconds` reads `90` or descending `d`, `h`, `m`, `s` groups (`1h30m`) as seconds.
- `src/arg/player.rs`: `PlayerSpec` selectors and nicknames, the `Players` trait, `Caller` and
  `OnlinePlayer::reads_back`, `Candidate::reads_back` for a nickname in a player slot.
- `src/arg/position.rs`: `Position` (a player, or three `Axis` values, absolute or `~` relative, and
  a location's scene), `Origin`, the caller's scene and position, `Unresolved`, why `~` could not be
  made absolute, and the walk's reading of a position slot (`Reading`, one player or three axes,
  then a location's scene).
- `src/error.rs`: `ParseError` and `ErrorKind` with `message` in a locale (`Display` is en-US),
  `Failure` for handlers, the did-you-mean over `strsim`.
- `src/lib.rs`: Module list and the crate's re-exports.
- `src/parse/line.rs`: `CommandRegistry::run_line`, one typed line to `LineOutcome`: run, reply, set
  target, invalid or denied.
- `src/parse/mod.rs`: `CommandTree::parse`, the walk: literals first, backtracking, furthest error,
  the omitted target slot, named parameters, an unknown type passing the rest of the line as typed
  (a target slot past it filled only by a left-out target, a typed `@` word refused), `Context` with
  the caller's locale, `Parsed` with its canonical line and its words as typed (quotes kept) without
  the target; `command_name`.
- `src/parse/named.rs`: Named parameter words: `lv90`, `lv=90`, `level=90`.
- `src/reader.rs`: The tokenizer every frontend reads lines with, the CLI's `command_line` its
  inverse, with spans, partial reads, `quote` and `Word::typed`, a word written back as typed.
- `src/registry/doc.rs`: `CommandRegistry::reference`, the Markdown command reference page: summary,
  usage lines, named parameters, aliases, target and nodes per command.
- `src/registry/help.rs`: `HelpLayout` and `list`, `page`, `describe` and `unknown_command` on the
  registry: what a caller may run, paged for the terminal or chat (`paged`, also for a list
  built elsewhere), one command's paths, parameters, aliases, target and nodes, summaries read in
  the caller's locale.
- `src/registry/mod.rs`: `CommandRegistry` with the `help` and `target` builtins, other games'
  trees (an alias already taken dropped, never the tree), the nodes checked outside every command
  (`declare`; they stay on this game, off the wire, so the CLI shell and other games do not list
  them), every check on names, nodes, targets, arguments and parameters, and `is_parameter`, a
  word shaped like any command's named parameter.
- `src/registry/suggest.rs`: `CommandRegistry::suggest`, completion at a cursor within the caller's
  grants: commands, literals, players, names, parameters and their values, positions (nicknames,
  `~`, the axes left, a location's scene), hints.
- `src/render.rs`: The palette (`Style::color`) and the renderers: `plain` with `Error: ` and
  carets, `message` (one string, no `Error: `), `ansi` in 24-bit or 256 colors, `spans` with colors
  for GM talk and the admin API, and `unity_rich`, chat messages packed by whole lines with player
  text unable to open a tag (`unity_rich_ending` adds a closing line where it fits).
- `src/testing.rs`: Test-only fixtures: a stub pack, online players and sample commands.
- `src/text.rs`: `Style`, `Span`, `Text`, `Reply` with its chat `breaks`, and the `text!` macro.
- `src/tree/grant.rs`: Permissions a parsed line needs, `.others` and `command.selector.many` after
  target expansion (a position's named player counts for `.others` like a target), `allowed_nodes`
  and `allows_any`.
- `src/tree/mod.rs`: `CommandTree`, its nodes and the builder: `command`, `literal`, `arg`, `param`,
  `player`, `CommandDef::map_runs`; `localized`, a summary that is a message id read in a locale
  (English text, not yet moved, kept as is); `legacy` and `RAW_WORDS`, a raw-word tree for a
  tree-less peer's command, kept for one release.
- `src/tree/usage.rs`: Usage lines generated from a tree, cut to the caller's grants, for help and
  parse errors.
- `src/tree/wire.rs`: `FlatTree`, the serde form other servers receive, its stable hash, its rebuild
  and `localized` for a frontend showing its summaries, held to size, depth and every registry
  check.
- `tests/messages.rs`: Every `commands-*` id this crate and the dispatcher name is in
  `locales/en-US/commands.ftl`, every one there is named, and every `LookupKey` has its noun.
