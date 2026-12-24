# Index of `src/`

Sources of `open-shen-lua`. No file I/O: `ScriptCache::preload` compiles the sources the resources
reader read, and a `Vm` only loads bytecode from memory.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `cache/inline.rs`: `require "<name>"` inlining of `Common/<name>.lua` at preload, and `LineMap`,
  which points error lines back at the module they came from.
- `cache/mod.rs`: `ScriptCache` (`preload` on one compiler state per thread, BOM strip, `require`
  inlining, cached compile failures, extracted `GroupScript` sharing, `evict_idle`, failures
  logged once per path and memory failures throttled apart) and `CompiledScript`.
- `config/extract.rs`: `TableReader`, typed reads with errors naming the chunk and field path,
  number or name keyed maps.
- `config/group.rs`: `GroupScript` and its parts (monsters, npcs, gadgets, regions, points,
  triggers, variables, suites, `InitConfig` with its `SubFlowType`, garbage gadgets, flow
  `suite_disk`, `GroupMonsterPool` entries of `monster_pools`, `pos_follow` from the monsters',
  gadgets' and regions' `follow_entity`); suite and duplicate id cleanup;
  `MonsterPoolScript` from a scene's `monster.pool.lua`; a gadget's `CrucibleConfig`, read only
  with a `progress_stage`, its `offering_config` offering id, and a member's
  `server_global_value_config`.
- `config/mod.rs`: Declares the script config readers `extract`, `group` and `scene`.
- `config/scene.rs`: `SceneScript` (with `born_point_list` as `born_points`), `DummyPointScript` (a `scene<N>_dummy_points.lua` entry),
  `BlockScript`, `BlockGroupEntry`, `Replaceable`, `VisionTypeMutex` (a
  `scene<N>_vision_type_mutex.lua` `mutex_table`, duplicates and cycles refused), and the
  `groups_replacement.lua` reader.
- `error.rs`: `LuaError` and the `mlua::Error` classification (budget, memory, syntax).
- `lib.rs`: Re-exports, `mlua` included.
- `vm/context.rs`: `ContextFields`, `ScriptEvent`, the `context` and `evt` tables, `HOST_KEY`, and
  `host` for `ScriptLib` bindings.
- `vm/mod.rs`: `Vm`, `VmLimits`, `ChunkKey`, `ENVS_REGISTRY`; memory limit, instruction budget,
  `fork`, chunk environments, `load_dummy_points` and `load_vision_type_mutex` (no file is
  none), `reload_chunk`,
  `load_monster_pools`, `load_group_chunk` (with the group's script, extracted again once the
  cache evicted it), `Vm::load_group_at` and `load_group_chunk_at` (a group's chunk from a script
  outside the scene folders, as pattern groups run), `group_script_in_call` and `Vm::group_script` (the same script read from a
  fresh env nobody keeps) and `run_chunk_in_call` for a binding's `&Lua`, `seal_globals`,
  `condition`, `action` and positional `call_with_args` calls (`CallArg`: integer or boolean),
  `call_lib` (a global library function under a fresh budget, for a caller outside Lua).
- `vm/sandbox.rs`: `SandboxSpec`, `ConstTable`, `UNKNOWN_CONSTANT`, the trimmed standard library,
  `math.pow`, `os.time`, `os.clock`, `print`, budget-aware `pcall`/`xpcall`, per-environment
  `_G`, and read-only library, constant and installed tables.
