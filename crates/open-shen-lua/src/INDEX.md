# Index of `src/`

Sources of `open-shen-lua`. No file I/O: `ScriptCache::preload` compiles the sources the resources
reader read, and a `Vm` only loads bytecode from memory.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `cache.rs`: `ScriptCache` (`preload`, BOM strip, cached compile failures, extracted `GroupScript`
  sharing and `evict_idle`) and `CompiledScript`.
- `config/group.rs`: `GroupScript` and its parts (monsters, npcs, gadgets, regions, points,
  triggers, variables, suites, `InitConfig`, garbage gadgets); suite and duplicate id cleanup.
- `config/scene.rs`: `SceneScript`, `BlockScript`, `BlockGroupEntry`, `Replaceable`, and the
  `groups_replacement.lua` reader.
- `context.rs`: `ContextFields`, `ScriptEvent`, the `context` and `evt` tables, `HOST_KEY`, and
  `host` for `ScriptLib` bindings.
- `error.rs`: `LuaError` and the `mlua::Error` classification (budget, memory, syntax).
- `extract.rs`: `TableReader`, typed reads with errors naming the chunk and field path.
- `lib.rs`: Re-exports, `mlua` included.
- `sandbox.rs`: `SandboxSpec`, `ConstTable`, `UNKNOWN_CONSTANT`, the trimmed standard library,
  `math.pow`, `os.time`, `os.clock`, `print`, budget-aware `pcall`/`xpcall`, and per-environment
  `require` and `_G`.
- `vm.rs`: `Vm`, `VmLimits`, `ChunkKey`, `ENVS_REGISTRY`; memory limit, instruction budget,
  chunk environments, `condition`, `action` and positional `call_with_args` calls.
  - [ ] **In-game:** teleport to a waypoint next to a group whose chest unlocks after its monsters
    die, kill the monsters; the chest changes to its unlocked state and opens.
  - [ ] **In-game:** walk into a region-triggered group (a seelie at the start of its route); the
    seelie starts moving when the avatar enters the region.
  - [ ] **In-game:** with a deliberately broken copy of one group script in the pack, log in and
    walk to it; the rest of the area loads, that group's entities are absent, and the server log
    has one `error!` naming the file and line.
