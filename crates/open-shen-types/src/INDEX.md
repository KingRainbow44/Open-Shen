# Index of `src/`

Sources of `open-shen-types`: id newtypes, the version-neutral entity id, math, shared enums,
retcodes, session values and permission sets.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `ids.rs`: Id newtypes (`Uid`, `Guid`, excel and scene ids), `Guid` packing, `AbilityHash::of`.
- `lib.rs`: Re-exports only; every module is private.
- `macros.rs`: Crate-private `id!`, the derives and conversions every id shares.
