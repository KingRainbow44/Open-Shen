# Index of `src/`

Sources of `open-shen-types`: id newtypes, the version-neutral entity id, math, shared enums,
retcodes, session values and permission sets.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `codes/enums.rs`: `ElementType`, `WeaponType`, `ItemType`, `EquipType`, `SceneType`, `LifeState`,
  `PlayerDieType`: client codes and 7.2 excel strings.
- `codes/fight_prop.rs`: `FightProp`, every Grasscutter fight property plus the HP debt props.
- `codes/mod.rs`: Client code table module list.
- `codes/retcode.rs`: `Retcode` newtype, the hand-kept `KNOWN` subset of `retcode.proto` names,
  a `Display` that names a known code (`retcode -1, RET_FAIL`) and `refusal` (the reply sentence
  naming a refused retcode).
- `command_grants.rs`: `SPLIT_COMMANDS`, every command with subcommand nodes and its subcommands,
  `PermissionSet::migrate_command_grants`, the one-time rewrite of grants stored before them, and
  `PermissionSet::exact_command_warnings`, a warning per exact node that reaches no subcommand
  (`exact_command_gaps`, each such node with the grant it suggests).
- `ids/entity.rs`: `EntityId` (neutral `category << 27 | index`), `EntityCategory`, `to_wire` and
  `from_wire` per client shift, `is_client_allocated`, `i64` conversions for Lua.
- `ids/item.rs`: `ItemCount`, an item id with a count.
- `ids/mod.rs`: Id newtypes (`Uid`, `Guid`, excel, scene and schedule ids), `Guid` packing,
  `AbilityHash::of`, `ItemLimitType` and the official codes the server sets, `NAMED` by name.
- `lib.rs`: Re-exports only; every module is private.
- `macros.rs`: Crate-private `id!` (shared id derives) and `code_enum!` (variant, code and excel
  string from one table, plus `Unknown`; `from_name` in any case, the shared prefix optional,
  `short_name`); public `shared_prefix`, the underscore-ended prefix a list of names shares.
- `math.rs`: `Vec2`, `Vec3` (positions and Euler rotations), distances, `xz`, arithmetic.
- `permission.rs`: `PermissionNode` grammar, `PermissionSet` with negation, `allows`,
  `allows_under` (the node or one below it), `covers` and the accounts table `to_db_string` form;
  the limits `PermissionNode::MAX_LEN` and `PermissionSet::MAX_NODES`.
- `season.rs`: `current_season` and `next_season` over a table's `SeasonRow`s: a dated row first,
  then the undated ones after it, then the newest again (`Season::repeat`), the usual break kept.
- `session.rs`: `ClientSeq` and `CloseReason` (official `ENET_*` disconnect codes).
- `time.rs`: `UnixMillis`, wall-clock milliseconds with saturating arithmetic; `TimeZone`, a
  region's IANA zone from `jiff`'s bundled tz database or the host's (`host`), `to_local`,
  `from_local`, `local_day`, `week_day`, `monday`, `day_start` and `wall_clock_text` (official
  `getStrByTime`).
