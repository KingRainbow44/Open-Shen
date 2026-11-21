# Index of `open-shen-lua/`

The `mlua` wrapper for scene, block, group, gadget and quest scripts: sandbox, compiled script
cache, one `Vm` per world task, and extraction of script tables into Rust structs.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/`: The crate source, indexed in `src/INDEX.md`.
- `tests/pack.rs`: Skipped unless `OPEN_SHEN_TEST_PACK` names a pack, a directory or a zip:
  compiles every script `PackDir::read_scripts` reads and loads every scene, dummy point file, block and group. A second test loads with empty constant
  tables and allows no failure. Vision type mutex files load with the rest, and scene 3's is
  checked for one known pair.
