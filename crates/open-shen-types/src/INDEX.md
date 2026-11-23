# Index of `src/`

Sources of `open-shen-types`: id newtypes, the version-neutral entity id, math, shared enums,
retcodes, session values and permission sets.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `entity.rs`: `EntityId` (neutral `category << 27 | index`), `EntityCategory`, `to_wire` and
  `from_wire` per client shift, `is_client_allocated`, `i64` conversions for Lua.
  - [ ] **In-game:** log in fresh with the 7.2 client; the avatar spawns, can be switched to its
    team mates, and the team bar shows every member (the v72 serializer writes avatar and team
    ids at shift 27).
  - [ ] **In-game:** walk to an enemy camp and attack a monster; the hit registers and the gate's
    trace shows the attack's target id decoding to `EntityCategory::Monster`.
  - [x] **In-game:** open a chest gadget; the chest opens, so the client resolved the gadget id.
- `enums.rs`: `ElementType`, `WeaponType`, `ItemType`, `EquipType`, `SceneType`, `LifeState`,
  `PlayerDieType`: client codes and 7.2 excel strings.
- `fight_prop.rs`: `FightProp`, every Grasscutter fight property plus the HP debt props.
- `ids.rs`: Id newtypes (`Uid`, `Guid`, excel and scene ids), `Guid` packing, `AbilityHash::of`.
- `item.rs`: `ItemCount`, an item id with a count.
- `lib.rs`: Re-exports only; every module is private.
- `macros.rs`: Crate-private `id!` (shared id derives) and `code_enum!` (variant, code and excel
  string from one table, plus `Unknown`).
- `math.rs`: `Vec2`, `Vec3` (positions and Euler rotations), distances, `xz`, arithmetic.
- `permission.rs`: `PermissionNode` grammar, `PermissionSet` with negation, `allows`, `covers`
  and the accounts table `to_db_string` form.
- `retcode.rs`: `Retcode` newtype, the hand-kept `KNOWN` subset of `retcode.proto` names.
- `session.rs`: `ClientSeq` and `CloseReason` (official `ENET_*` disconnect codes).
- `time.rs`: `UnixMillis`, wall-clock milliseconds with saturating arithmetic; `TimeZone`, a
  region's IANA zone from `jiff`'s bundled tz database or the host's (`host`), `to_local`,
  `from_local`, `local_day`, `week_day`, `monday` and `day_start`.
