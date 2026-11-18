# Index of `persist/`

The persistence registry: per-tag save and load entries, the in-memory envelope, dirty tracking,
restoring roots from an envelope and moving a player out of a world.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `envelope.rs`: `SaveEnvelope`, `StoredBlob`, `PreservedComponents`.
- `load.rs`: `LoadCx` (`object`, `claim`, `link`), `LinkSlot`, `WorldRole`, `restore_player`,
  `restore_into`; guid fix-up, a dangling link restarts the restore once on a fresh root (the
  link dropped, or its slot and guid kept for `SaveCx::unresolved` while a part is not loaded;
  dangling again breaks the claim rule and treats the object as gone, objects nested under it
  at any depth moved back under the root), unclaimed objects despawned, or kept `Disabled` while
  a part is not loaded, atomic restore.
  - [ ] **In-game:** as a guest in a co-op world, change the team and obtain an avatar, log out,
    then log in alone; the team change and the new avatar are both kept.
- `migrate.rs`: `SchemaVersion`, `MigrationStep`, `migrate`, `MigrateError`.
- `mod.rs`: `PersistEntry`, `PersistRegistry`, `PersistRegistryError`, `PersistError`, `PartError`.
- `moving.rs`: `extract_player`, snapshot then recursive despawn.
- `save.rs`: `SaveCx` (`unresolved`), `DirtyCx`, `changed_on_root`, `changed_on_objects`,
  `changed_on_entities` (removals outside the root's tree), `SaveCursor` (cache, unresolved
  links, outside lists), `needs_save`, `snapshot`, `mark_dirty`, `clamp_save_cursors` (tick
  schedule system).
  - [ ] **In-game:** log in, equip a different weapon on the current avatar, log out, wait for the
    save to finish, log in again; the avatar holds the new weapon and its ATK matches the
    character screen from before the logout.
  - [ ] **In-game:** join a friend's world as a guest while the guest's current avatar has a
    weapon equipped; the guest avatar appears in the host world holding that weapon, and after
    returning home the weapon is still equipped (needs 033_GAME_COOP_TRANSFER).
- `tag.rs`: `PersistScope`, `check_tag` (015's `<crate>/<component>` grammar).
- `test_entries.rs`: Test-only entries `LEVEL`, `BAG`, `REALM_BAG`, `TINT`, `LINKS`, `FAVOURITE`,
  `GIFT`, `NEST`, `DEEP_NEST`, `CROWD` and the scope counters, with their components (`Item`,
  `Tint`, `Links`, `Members`).
