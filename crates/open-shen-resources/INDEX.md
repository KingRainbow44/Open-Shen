# Index of `open-shen-resources/`

The resource pack reader and typed tables: pack directory or zip, `pack.toml` format pin, JSON
reads with file-level errors, `Table` lookups and `ResourcePack`.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `examples/missing_quest_accept.rs`: Writes `docs/wiki/missing-resources/quest-accept.md` from a
  pack: every main quest with sub quests that have no `Server/QuestAccept.json` row.
- `src/`: The crate source, indexed in `src/INDEX.md`.
- `tests/fixtures/accept-cycles.txt`: The real pack's known accept cycles, the sub quests of
  each: those no official 3.4 row breaks, then those the resource pack's `Official` rows break.
- `tests/fixtures/pack-minimal/`: Hand-written format 2 pack with a few rows per M1 table, the
  buff, share cooldown, gadget, gadget chain, gather, interact, material, reliquary, reliquary main prop, affix, level, set and power
  up, equip affix, avatar level, extra level, glider, trace effect, weapon skin, trial avatar, trial template, trial reliquary,
  friendship level, card and entry (one row per file), expedition,
  weapon level and furniture tables, the monster, monster special name, env animal
  gather, env animal weight (one firefly row), npc, dungeon, dungeon pass, dungeon roster, general match, mp play match, match punish, match new rule, draft, gallery and world level tables, two map area rows, two scene trigger rows, two refresh policy rows, scene 3's points, level 1 area polygon,
  weather areas and two weather template rows, one climate area, a one-type `Server/ConfigClimate.json` and one ambush environment zone, a level tag series,
  `Index/PathHash.json` with the two binout files it names, `Index/Names/EN.json`, a two-row
  `Server/VisionLevel.json`, one row each in `Server/DropTable.json`, `Server/DropSubTable.json`,
  `Server/DropMaterial.json` and the main and sub stat weight overlays, two rows in
  `Server/DailyTaskPool.json`, one cond group in `Server/NewActivityCondGroupExcelConfigData.json`,
  two band rows in
  `Server/DropSubfield.json` and one ore row in `Server/EntityDropSubfield.json`, three in
  `Server/ReliquaryPowerupWeight.json`, two in `Server/ChestDrop.json`, two main quests with three
  sub quests, made-up daily task, city, rand task, coop (with one `BinOutput/Coop` config) and personal line rows, a chapter with its tribal chapter row, two quest global vars and two rows in `Server/QuestAccept.json`, two random quest entrance rows and one row per craft
  table (two forge update rows), two global watcher, two push tip, two catalog and two world watcher rows, two achievement and goal rows and one or two rows per codex table, a tower schedule with
  three floors, one row per other tower table and one `Server/TowerScheduleOverride.json` row, one Theater schedule, cast config, level and reaction target row and two `Server/RoleCombatAct.json` rows (one act, two levels in file order, the higher `levelId` first without a dungeon, waves or entries) with one `Server/RoleCombatActRoll.json` row weighting both, two `Server/LeyLineFight.json` rows (the higher `levelConfigId` first, without a dungeon), one `Server/LeyLinePopularAvatar.json` and one `Server/LeyLineReliquaryDrop.json` row,
  one city's reputation, request, explore and entrance rows, one tribe with its level, explore and
  quest rows, one bounty with its monster, region and two groups, one
  Aranara collection row, one routine type and one routine row, and one handbook chapter, target and enemy,
  one card game character, skill and rule row with the other card game tables empty, the four
  `CONST_VALUE_GCG_*` limits, the shop, battle pass, product and activity shop tables empty, two mail rows (one with a reward), two statue level
  rows, one offering's level, version and open state rows, and one blossom refresh with two
  camps, its open, section order, chest and revise level rows; no copied game
  data.
- `tests/load.rs`: `PackDir::open` errors, `ResourcePack::load` of the fixture, of a zip of it and
  of broken copies, the daily task pool, the activity cond group table, the Theater act and act roll tables and the group var writers absent or with an unknown column (a repeated act roll or act level too), the three Stygian Onslaught overlays absent, repeated or with an unknown column, the ability area, home group configs, day execs, fleur fair sections and the
  encounter point config from written files, the train curves absent, written, repeated or with an unknown field (in a point too), and the real pack tests (load, 7.2
  ability tables, the Stormterror scene's level avatar ability and specified avatars, player,
  scene (weather and climate areas
  and triggers included), avatar (weapon skins and extra levels
  included), friendship, expedition and weapon row goldens, gadget, monster and env animal
  gather rows, story Dvalin's flat bases, material, reliquary, main prop, affix, artifact level,
  set, equip affix and
  furniture rows, the card game rows, the vision, drop and drop material overlay seeds, the 7.2 quest rows (daily task, coop and
  personal line counts among them) with the quest accept seed, the random entrances' filters, the map mark deleting scenes, every map layer placed in one world scene, the material delete seed, no accept cycle the fixture lacks, main 303's hand-written statue
  rows (two `Curated`, 61 `Inferred`) and, on a format 2.2 pack, its
  gain items, the 7.2 craft rows, the 7.2 global watcher, push tip and world watcher rows, the 7.2 achievement and codex rows, the world spawn seed, the 7.2 tower rows, the 3.4 strengthen tables, the 7.2 Theater rows, the 7.2 exploration rows (tribes grouped by `tribeId` among them), the 7.2 vintage present and camp, luminance stage, salvage stage and challenge and region search rows, the 7.2 coin collect skill and instable spray buff rows, the 7.2 activity sale rows, the 7.2 activity shop sheets, the 7.2 gallery ability lists and mist trial levels, the Snezhnaya world area ability group lists, the Anemo Traveler skill's invoke
  sites, the 7.2 heal tags, the other-player revive and the 3.4 exhibition rows), skipped
  unless `OPEN_SHEN_TEST_PACK` names a pack.
