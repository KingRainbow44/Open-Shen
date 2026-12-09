# Index of `open-shen-commands/`

The pure command tree: building, parsing, permissions, suggestions, usage and help for console
and chat commands, with no game types; the game supplies handlers, lookups and players.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/lib.rs`: Module list and the crate's re-exports.
- `src/reader.rs`: The tokenizer, byte for byte the game console's, with spans, partial reads and
  `quote`.
- `src/text.rs`: `Style`, `Span`, `Text`, `Reply` with its chat `breaks`, and the `text!` macro.
