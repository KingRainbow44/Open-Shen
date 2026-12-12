# Index of `open-shen-ecs/`

The `bevy_ecs` foundation every logic crate builds on: the allowed subset, stable ids, outbox,
signal queue, clocks, timers, world RNG, seam components and the plugin contract.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/`: The crate source, indexed in `src/INDEX.md`.
- `tests/listened.rs`: `emit_listened` under a counting allocator: no listener, nothing built,
  queued or allocated.
- `tests/subset.rs`: Asserts the root `clippy.toml` bans bevy messages, observers and reflection.
