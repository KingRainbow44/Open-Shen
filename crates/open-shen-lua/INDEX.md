# Index of `open-shen-lua/`

The `mlua` wrapper for scene, block, group, gadget and quest scripts: sandbox, compiled script
cache, one `Vm` per world task, and extraction of script tables into Rust structs.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/`: The crate source, indexed in `src/INDEX.md`.
- `tests/pack.rs`: Ignored test that compiles every script under `$OPEN_SHEN_TEST_PACK/Scripts` of a
  pack directory and loads every scene, block and group; fails when run with the variable unset.
  A second ignored test loads with empty constant tables and allows only `vision_level` failures.
