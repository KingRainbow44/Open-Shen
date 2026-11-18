# Index of `console/`

Admin commands on the game server: command specs, the registry, argument parsing with pack
names, and the region's table of commands other game servers registered.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `args.rs`: `tokenize` (quotes and `\"`), `ArgReader` (numbers, ranges, finite floats, flags,
  ids or pack names through `Names`), `ArgError`.
- `mod.rs`: `CommandSpec`, `TargetRule`, `SpecKind` (`Custom`, `Builtin`), `CustomExec`.
- `registry.rs`: `CommandRegistry` (lookup by name or alias in any case, `custom`, `visible_to`)
  and the build checks, `CommandError`.
- `remote.rs`: `RemoteCommands` from node's `ListCommandsRsp`, `command_info`, the `TargetRule`
  and `CommandTargetRule` conversions.
