# Index of `src/`

The crate's modules. Everything is blocking file I/O; async callers use `spawn_blocking`.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `config.rs`: `ResourcesConfig`, the `[resources]` section with `path`.
- `error.rs`: `PackError` (paths relative to the pack root, JSON line and column) and
  `LoadError`.
- `excel/item.rs`: `ConstValues` (`ConstValueExcelConfigData` by name, slot parsing) and
  `SpeedLimits`.
- `index.rs`: `PathHash` and `PathHashIndex`, the hash to pack path lookup of `Index/PathHash.json`.
- `json.rs`: `read_json`, `read_rows` with `Presence`, and `read_dir` for overlay directories.
- `lib.rs`: Re-exports only.
- `manifest.rs`: `PackManifest` and `PACK_FORMAT`, the `pack.toml` format major pin; parse
  errors carry line and column.
- `names.rs`: `NameIndex` over `Index/Names/<LANG>.json`: `NameKind`, `Lang`, `NameMatch`, exact then
  prefix lookup.
- `pack.rs`: `PackDir`: opens and validates the pack root, `scripts_root`, `exists`, file reads
  that refuse paths leaving the pack root.
- `table.rs`: `Row`, `Table` (sorted, binary search, duplicate and key-0 rules) and `MultiTable`.
