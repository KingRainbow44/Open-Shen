# Index of `open-shen-resources/`

The resource pack reader: pack directory, `pack.toml` format pin and JSON reads with file-level
errors.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/`: The crate source, indexed in `src/INDEX.md`.
- `tests/fixtures/pack-minimal/`: Hand-written format 1 pack (`pack.toml`, `Index/PathHash.json`,
  `Index/Names/EN.json`), no copied game data.
- `tests/load.rs`: `PackDir::open` against a missing pack directory and a path naming a file.
