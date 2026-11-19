# Index of `open-shen-script-world-gadget/`

The binding crate for world-gadget (plan 053): the `ScriptLib` gadget class functions, bound into
the core's `ScriptLib` through `open-shen-script`'s binding API.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/gadget.rs`: `SetGadgetStateByConfigId`, `SetGroupGadgetStateByConfigId`,
  `GetGadgetStateByConfigId`, `ChangeGroupGadget`, `CreateGadget`, `SetGadgetEnableInteract`,
  `SetWorktopOptionsByGroupId`, `DelWorktopOptionByGroupId`.
  - [ ] **In-game:** activate shrine 328001 of group 133001328 (scene 3, near x 1589, y 280,
    z -1510); its `GADGET_STATE_CHANGE` trigger calls `SetGadgetStateByConfigId` on chest 328003
    and the chest beside it unlocks. Waits on 032's `GadgetInteractReq` handler.
  - [ ] **In-game:** after that, leave chest 328003 closed, walk away until group 133001328
    unloads and come back; its `GROUP_LOAD` trigger reads the shrine's `GearStart` through
    `GetGadgetStateByConfigId`, sets the chest with `SetGroupGadgetStateByConfigId`, and the chest
    appears unlocked.
  - [ ] **In-game:** solve an elemental torch puzzle in the open world; each lit torch stays lit
    and the chest appears when all are lit.
  - [ ] **In-game:** step on a pressure-plate or worktop puzzle that offers an option on
    interaction; the option shows, choosing it starts the mechanism, and the option disappears
    afterwards.
- `src/lib.rs`: `PLUGIN` (`script-world-gadget`) and the installer pushed into 046's
  `VmInstallers` after the core's.
- `src/testing.rs`: Test harness: a world from the real plugins, a small gadget pack, the `Record`
  probe.
