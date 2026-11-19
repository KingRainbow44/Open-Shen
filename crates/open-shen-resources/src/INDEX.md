# Index of `src/`

The crate's modules. Everything is blocking file I/O; async callers use `spawn_blocking`.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `archive.rs`: `ZipPack`, a pack inside a `.zip`: entry name, link and duplicate checks, the root
  or one-folder layout, `MAX_ENTRY_BYTES` capped reads and the `MAX_PACK_BYTES` total.
- `area.rs`: `Area` with `reads_path_hashes`, and the per-area tables (`AvatarTables`,
  `WeaponTables`, `ItemTables`, `SceneTables`, `GadgetTables`, `MonsterTables`, `NpcTables`,
  `DropTables`) with their loaders, which collect every error of the area.
- `binout/mod.rs`: `scene_of_file`, the scene of a `scene<N><suffix>` binout file name.
- `binout/quest.rs`: `SubQuestRow` (finish and fail conds and execs, rewind, mp block) from
  `BinOutput/Quest/<main id>.json`, whose main fields are left to the excel.
- `binout/scene_point.rs`: `ScenePoints`, `ScenePoint` and `ScenePointKind` (`$type`, `Other`
  for the rest) from `BinOutput/Scene/Point/scene<N>_point.json`.
- `binout/world_area.rs`: `WorldAreaShapes` (level 1 polygons by `areaID1`, a duplicate fails)
  and `AreaPolygon::contains` (official `isInSimplePolygon` on x and z, not the 0.001-tolerant
  strip test of official's area check) from `BinOutput/Scene/WorldArea/scene<N>_worldArea.json`,
  read into `SceneTables` when present.
- `config.rs`: `ResourcesConfig`, the `[resources]` section with `path`, a directory or `.zip`.
- `error.rs`: `PackError` (paths relative to the pack root, JSON line and column, `Zip`) and
  `LoadError`.
- `excel/avatar.rs`: Avatar, skill depot, skill, curve, promote, costume, proud skill and talent
  rows; `QualityType`, `InherentProudSkillOpen`, `AddProp`, `CurveInfo`, `PropGrowCurve`.
- `excel/gadget.rs`: `GadgetRow` (type name, vision level), `GatherRow` keyed by `pointType` (point location),
  `GadgetInteractRow` with `InteractAction` and `InteractCond`, padding dropped.
- `excel/item.rs`: `ConstValues` (`ConstValueExcelConfigData` by name, slot parsing),
  `SpeedLimits`, `MaterialRow` (item type, stack limit, use on gain), `ReliquaryRow` (main and
  append depots, `appendPropNum`), `FurnitureRow` (stack limit, `SpecialFurnitureType`),
  `ReliquaryMainPropRow` and `ReliquaryAffixRow` with the overlay weights.
- `excel/mod.rs`: `warn_unknown`, one warning per file and enum field holding `Unknown` values;
  `item_counts`, an `[{id, count}]` column without its padding.
- `excel/monster.rs`: `MonsterRow` with `HpDrop` (padding dropped), `MonsterCurveRow`,
  `MonsterDescribeRow`, `MonsterAffixRow`, `MonsterMultiPlayerRow` with `MultiPlayerProp`,
  `EnvAnimalGatherRow` keyed by `AnimalEntity` and id.
- `excel/npc.rs`: `NpcRow`, the id alone.
- `excel/player.rs`: `PlayerLevelRow`, `OpenStateRow` with `OpenStateCond` and `OpenStateCondType`,
  `LevelLockRow`, `ProfilePictureRow`, `OverflowTransformRow`, `AvatarHeroEntityRow`.
- `excel/quest.rs`: `MainQuestRow` (from `MainQuestExcelConfigData`, which carries the single
  `activeMode` the 7.2 binout omits), `ChapterRow`, `QuestGlobalVarRow`, `QuestCond`,
  `QuestContent` (`target`, the scrambled 7.2 `param_str`), `QuestExec`, `MainQuestType`,
  `PlayMode`, and `LogicType` with `eval`, official `evaluateLogicComb`.
- `excel/quest_type.rs`: `QuestCondType`, `QuestContentType` and `QuestExecType`, every 7.2 name
  with its client code; `TypeName`, a known variant or the raw string.
- `excel/scene.rs`: `SceneRow` with type and subtype, `WorldAreaRow` and `WorldAreaType`,
  `SceneTagRow` with `SceneTagCond`, `LevelTagRow`, `WeatherRow` keyed by `areaID`,
  `WorldLevelRow` keyed by world level.
- `excel/weapon.rs`: Weapon, weapon curve and weapon promote rows.
- `formula/drop.rs`: `drop::roll`, official `processDropNode` over the drop overlays with the
  randomness passed in, so tests script each draw; `DropError` for official's failed rolls and
  `reachable_items`, every item a drop can give.
- `formula/prop.rs`: `BaseProps`, `avatar_base_props` and `weapon_base_props` from curves and
  promote rows.
  - [ ] **In-game:** log in with a fresh account and open the character screen; the main
    character's base HP, ATK and DEF match the 7.2 client's own values for level 1.
  - [ ] **In-game:** level an avatar to 20 and ascend it once through admin commands; the stats on
    the character screen match the values the client shows for that level and ascension.
- `index.rs`: `PathHash`, `PathHashRow` and `PathHashIndex`, the hash to pack path lookup of
  `Index/PathHash.json`, with a public `from_rows`.
- `json.rs`: `read_json`, `read_rows` with `Presence`, and `read_dir` for overlay directories.
- `lib.rs`: Re-exports only.
- `load.rs`: `ResourcePack`: `load` and `load_from` with one thread per requested area, the path
  index slot read when a requested area needs it, accessors, `for_tests` and setters, the dangling
  reference count.
  - [x] **In-game:** start the game server with `resources.path` at a 7.2 pack, log in; the server
    log shows the load line with an elapsed time under 5 s and the avatar spawns in Mondstadt.
  - [ ] **In-game:** start the game server with `resources.path` at the 7.2 pack's `.zip`, log in;
    the load line shows an elapsed time under 5 s and the avatar spawns in Mondstadt.
  - [ ] **In-game:** build `packs/7.2.0` from animegamedata2 and AstaPS-Resource, point
    `resources.path` at it, log in and walk to the Statue of The Seven at Mondstadt; the statue
    and the nearby teleport waypoint are interactable.
- `manifest.rs`: `PackManifest` and `PACK_FORMAT`, the `pack.toml` format major pin; parse
  errors carry line and column.
- `names.rs`: `NameIndex` over `Index/Names/<LANG>.json`: `NameKind`, `Lang`, `NameMatch`, exact
  then prefix lookup, `name` (an id's least name in one language); rows of an unknown kind are
  dropped.
- `pack.rs`: `PackDir` over `PackSource` (directory or zip): opens and validates the pack, `exists`,
  `read_scripts`, `read_scene_meta_scripts` (only `Scene/<id>/scene<id>.lua`, as
  `SceneMetaScript`), file reads and listings that refuse paths leaving the pack root.
- `quest.rs`: `QuestTables` and its loader: `subs_of`, `accept_candidates`, `post_quests`
  (official `findPostQuestSet`), `entrances_of` (official `findParentQuestEntrance`),
  `chapter_begun_by`, `chapter_ended_by`.
- `server/chest_drop.rs`: `ChestDropRow` and `ChestDrops`, the `Server/ChestDrop.json` chest drop
  tag overlay by tag and `minLevel`, with `find` at the highest `minLevel` not above a level;
  optional, and a repeated tag and level or a tag not starting at level 1 fails the load.
- `server/drop.rs`: `DropRow`, `DropEntry` and `CountRange`, the `Server/DropTable.json` and
  `Server/DropSubTable.json` overlays in one table, both optional; a malformed `countRange`, or
  one whose roll would overflow, fails the load naming file and row.
- `server/quest_accept.rs`: `AcceptData` and `OverlaySource`, the optional
  `Server/QuestAccept.json` overlay of accept conds and begin execs; a repeated `subId` fails the
  load.
- `server/reliquary_weight.rs`: The optional `Server/ReliquaryMainStatWeight.json` and
  `Server/ReliquarySubStatWeight.json` overlays, written onto the main prop and affix rows; a
  weight for an id the excel lacks, or one id weighted twice, fails the load.
- `server/vision.rs`: `VisionRow` and `VisionRows`, the `Server/VisionLevel.json` overlay (040) by
  level name with `iter` over every row, read into `SceneTables::vision`; empty when the pack has
  none.
- `table.rs`: `Row`, `Table` (sorted, binary search, duplicate and key-0 rules) and `MultiTable`.
