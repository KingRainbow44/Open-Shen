# Index of `src/`

Sources of `open-shen-types`: id newtypes, the version-neutral entity id, math, shared enums,
retcodes, session values and permission sets.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `entity.rs`: `EntityId` (neutral `category << 27 | index`), `EntityCategory`, `to_wire` and
  `from_wire` per client shift, `is_client_allocated`, `i64` conversions for Lua.
- `ids.rs`: Id newtypes (`Uid`, `Guid`, excel and scene ids), `Guid` packing, `AbilityHash::of`.
- `item.rs`: `ItemCount`, an item id with a count.
- `lib.rs`: Re-exports only; every module is private.
- `macros.rs`: Crate-private `id!`, the derives and conversions every id shares.
- `math.rs`: `Vec2`, `Vec3` (positions and Euler rotations), distances, `xz`, arithmetic.
- `time.rs`: `UnixMillis`, wall-clock milliseconds with saturating arithmetic.
