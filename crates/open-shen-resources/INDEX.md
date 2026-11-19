# Index of `open-shen-resources/`

The resource pack reader and typed tables: pack directory or zip, `pack.toml` format pin, JSON
reads with file-level errors, `Table` lookups and `ResourcePack`.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/`: The crate source, indexed in `src/INDEX.md`.
- `tests/fixtures/pack-minimal/`: Hand-written format 2 pack with a few rows per M1 table, the
  gadget, gather, interact, material, reliquary, reliquary main prop and affix and furniture
  tables, the monster, env animal gather, npc and world level tables, scene 3's points and level 1
  area polygon, `Index/PathHash.json` with the two binout files it names, `Index/Names/EN.json`, a
  two-row `Server/VisionLevel.json`, one row each in `Server/DropTable.json`,
  `Server/DropSubTable.json` and the two reliquary weight overlays, and two in
  `Server/ChestDrop.json`, two main quests with three sub quests, a chapter, two quest global vars
  and two rows in `Server/QuestAccept.json`; no copied game data.
- `tests/load.rs`: `PackDir::open` errors, `ResourcePack::load` of the fixture, of a zip of it and
  of broken copies, and the ignored real pack tests (load, 7.2 player, scene, avatar and weapon
  row goldens, gadget, monster and env animal gather rows, material, reliquary, main prop, affix
  and furniture rows, the vision and drop overlay seeds, the 7.2 quest rows) that need `OPEN_SHEN_TEST_PACK`.
