# Index of `open-shen-world-gadget/`

Gadgets for one world task (plan 048, M2): spawning from group members, gadget states and
interactability, the interact check and apply halves, chests, gather points with respawn,
worktops and the group save part.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `build.rs`: Compiles `proto/` into package `open_shen.world_gadget` with `InternalBuild`.
- `proto/save.proto`: Save part `GroupGadgetsCompBin`; pinned by `proto/schema.lock`.
- `src/chest.rs`: `Chest`, `ChestOpened`, the chest check, reward and open, the opened chest
  record that outranks script and saved state, and the opened chest cleanup once its group
  unloads.
  - [ ] **In-game:** open a common chest; it plays the open animation and its items reach the
    bag. Blocked until 017's drop tables and 032's `GadgetInteractReq` handler exist.
  - [ ] **In-game:** open a chest, walk out of range until its group unloads, return; the chest
    is gone and nothing can be opened in its place.
  - [ ] **In-game:** open a chest whose group a script then refreshes keeping chest records
    (`ChestRecords::Keep`); the chest comes back opened and cannot be opened again.
  - [ ] **In-game:** open a chest, have its script refresh the group with `ChestRecords::Keep`,
    then with `ChestRecords::Clear` keeping the chest; it opens again. Fails until 046's suite
    `clean` clears chest records before its revert: the chest stays opened until the next refresh.
  - [ ] **In-game:** try a chest whose script gives only a `drop_tag`; it refuses to open
    (`GADGET_INTERACT_COND_NOT_MEET`) and stays closed. Holds until 017's chest drop mapping
    exists.
  - [ ] **In-game:** try to open a chest still locked by its puzzle; the client shows the locked
    message and nothing drops.
- `src/consts.rs`: `GadgetState` and `GadgetType` (official 3.4 codes), the `GadgetState` Lua
  table and `SANDBOX_TABLES`.
  - [ ] **In-game:** a group script sets a gear to `GadgetState.GearStart`; the gear starts moving.
- `src/error.rs`: `SpawnError`, `GadgetError`.
- `src/gadget.rs`: `Gadget`, `GadgetStateComp`, `Interactable`, `GadgetSpawn`, `spawn_gadget`,
  046's spawn and remove builders, `report_death` and the `SceneGadgetInfo` hook.
  - [ ] **In-game:** walk towards a group of gadgets and away again; they appear as you approach
    and vanish once out of range.
- `src/gather.rs`: `Gather`, `GatherConfig`, `Gathered`, the gather check and pick, and the
  respawn timer.
  - [ ] **In-game:** pick a Windwheel Aster; it disappears and a script watching
    `ANY_GADGET_DIE` reacts. Item delivery is blocked until 017's material rows and 032's handler
    exist.
  - [ ] **In-game:** pick a plant, wait past `respawn_after` and return to its group; the plant
    is back within `check_every` (60 s) of the group loading, not at once.
- `src/interact/check.rs`: `InteractDistance` from the const table, `InteractLogLimit`,
  `InteractLogRecord`, the visibility and distance checks, `record_distance`, `flush_logs`.
  - [ ] **In-game:** interact with a chest at the first moment the client offers it; the server
    never answers `DISTANCE_LONG`.
- `src/interact/mod.rs`: `InteractPlan`, `plan` and `apply`, the two halves of 032's
  `GadgetInteractReq`, and `GadgetInteracted`.
- `src/lib.rs`: Module list, re-exports and `PLUGIN` (`world-gadget`).
- `src/persist.rs`: `GADGET_PARTS`, `SavedGadgets`, `GadgetPart`: persistent gadgets and chests
  per group, saved from live members and applied once, to each member's first spawn after load.
- `src/proto.rs`: Generated `open_shen.world_gadget` messages.
- `src/state.rs`: `set_state`, `set_interactable`, `revert_to_script`, `GadgetStateChanged` and
  the `GadgetStateNotify` send.
- `src/testing.rs`: Test harness: a world from the real plugins, a small pack, Lua probes.
- `src/worktop.rs`: `Worktop`, `set_options`, `del_option`, the `SelectWorktopOptionReq` handler
  and `WorktopSelected`. Options start empty until 019 parses the script's `worktop_config`.
  - [ ] **In-game:** at a worktop whose script offers an option, pick it; the option's effect
    happens and the option list updates.
