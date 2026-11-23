# Index of `src/`

Sources of `open-shen-lua`. No file I/O: `ScriptCache::preload` compiles the sources the resources
reader read, and a `Vm` only loads bytecode from memory.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `cache.rs`: `ScriptCache` (`preload` on one compiler state per thread, BOM strip, `require`
  inlining, cached compile failures, extracted `GroupScript` sharing, `evict_idle`, failures
  logged once per path and memory failures throttled apart) and `CompiledScript`.
- `config/group.rs`: `GroupScript` and its parts (monsters, npcs, gadgets, regions, points,
  triggers, variables, suites, `InitConfig` with its `SubFlowType`, garbage gadgets, flow
  `suite_disk`, `GroupMonsterPool` entries of `monster_pools`); suite and duplicate id cleanup;
  `MonsterPoolScript` from a scene's `monster.pool.lua`.
  - [ ] **In-game:** walk to a hilichurl camp whose group writes `monsters = { [94009] = {..} }`
    (scene 1 group 111101094, or scene 3 group 133002118's gadgets); its members spawn.
- `config/scene.rs`: `SceneScript`, `DummyPointScript` (a `scene<N>_dummy_points.lua` entry),
  `BlockScript`, `BlockGroupEntry`, `Replaceable`, `VisionTypeMutex` (a
  `scene<N>_vision_type_mutex.lua` `mutex_table`, duplicates and cycles refused), and the
  `groups_replacement.lua` reader.
- `context.rs`: `ContextFields`, `ScriptEvent`, the `context` and `evt` tables, `HOST_KEY`, and
  `host` for `ScriptLib` bindings.
- `error.rs`: `LuaError` and the `mlua::Error` classification (budget, memory, syntax).
- `extract.rs`: `TableReader`, typed reads with errors naming the chunk and field path, number
  or name keyed maps.
- `inline.rs`: `require "<name>"` inlining of `Common/<name>.lua` at preload, and `LineMap`, which
  points error lines back at the module they came from.
  - [ ] **In-game:** with 046 and 053 in place, walk up to a seelie group that requires
    `V2_8/AnimalSeelie` (the module reads the group's `local defs`); the seelie spawns and starts
    its route, and the server log has no `defs` error for the group.
- `lib.rs`: Re-exports, `mlua` included.
- `sandbox.rs`: `SandboxSpec`, `ConstTable`, `UNKNOWN_CONSTANT`, the trimmed standard library,
  `math.pow`, `os.time`, `os.clock`, `print`, budget-aware `pcall`/`xpcall`, per-environment
  `_G`, and read-only library, constant and installed tables.
- `vm.rs`: `Vm`, `VmLimits`, `ChunkKey`, `ENVS_REGISTRY`; memory limit, instruction budget,
  `fork`, chunk environments, `load_dummy_points` and `load_vision_type_mutex` (no file is
  none), `reload_chunk`,
  `load_monster_pools`, `load_group_chunk` (with the group's script, extracted again once the
  cache evicted it), `group_script_in_call` and `Vm::group_script` (the same script read from a
  fresh env nobody keeps) and `run_chunk_in_call` for a binding's `&Lua`, `seal_globals`,
  `condition`, `action` and positional `call_with_args` calls (`CallArg`: integer or boolean).
  - [ ] **In-game:** teleport to a waypoint next to a group whose chest unlocks after its monsters
    die, kill the monsters; the chest changes to its unlocked state and opens.
  - [ ] **In-game:** walk into a region-triggered group (a seelie at the start of its route); the
    seelie starts moving when the avatar enters the region.
  - [ ] **In-game:** with a deliberately broken copy of one group script in the pack, log in and
    walk to it; the rest of the area loads, that group's entities are absent, and the server log
    has one `error!` naming the file and line.
