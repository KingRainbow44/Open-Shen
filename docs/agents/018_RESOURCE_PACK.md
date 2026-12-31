# Human - Resource Pack

"Own resource pack repo"

"External path, tool in pack repo"

"Use 7.1-era Lua for 7.2"

"Publish built packs"

"Seed server overlay from fan-made data"

"Engine + authored card scripts in the pack"

"Add a reminder somewhere regarding the GCG system: since we don't have the cards' behavior, we
can technically rewrite it ourselves using the descriptions of the cards' abilities. These
descriptions are in the game's textmaps, so we can use those. We just need to find a way to pull
the textmap strings for the GCG system exclusively. Then, an agent can pick at each card."

---

# Agent - Resource Pack

## Scope

The separate resource pack repository, `Open-Shen-Resources`, named to sit next to
`Open-Shen-Protocol`: its layout, the pack format specification (format 2), version folders, name
maps for obfuscated keys and hashed file names, the name index for commands (034), the scene point
arrays (041), the `Server/` overlay format, the build tool that turns raw dumps into a pack,
validation, the extraction of card-game text for card authors (076), and licensing and
distribution.

Left to other plans: the reader inside the server (`016_RESOURCES_READER`) and the typed tables
(`017_RESOURCES_TABLES`). This plan describes work in another repository; nothing here is built
inside Open Shen except the format pin in 016 and `gcg-text` (Design, "Card game text").

## Depends on

- `016_RESOURCES_READER`: `PACK_FORMAT = 2`, `ResourcePack::load`, which the tool's `validate`
  command calls.
- `017_RESOURCES_TABLES`: the overlay row structs (`server/` module), which are the overlay
  schema.
- `019_LUA`: the Lua flavour (5.4) the tool compile-checks scripts against.
- `061_WATCHER`: `open_shen_player_watcher::handler` and `TriggerMode::Client`, which `validate`
  reads to know the client-mode trigger types.
- `034_GAME_COMMANDS`: reads the name index through 017's `NameIndex`.
- `041_WORLD_SCENE_ENTER`: reads the scene point arrays through 017's `ScenePointArrays`.
- Raw sources, per version: animegamedata2 (7.2.0 `ExcelBinOutput`, `BinOutput`, `TextMap*.json`;
  no Lua), AstaPS-Resource (`Scripts/`, 7.1-era decompiled Lua; `Server/` seeds), and, optionally,
  a maintainer-supplied map data set, obtained into the workspace when the build stage is reached.

## Design

### Repository layout

```
Open-Shen-Resources/
  README.md
  SPEC.md                    the pack format, versioned with `format` / `format_minor`
  LICENSE
  Cargo.toml                 workspace with one member: tool/
  tool/                      `open-shen-pack` CLI
    src/main.rs              clap-free argument parsing with std::env::args (agent)
    src/build/excel.rs       merge, rename, normalise excel
    src/build/binout.rs      folder allowlist, hashed names, path index
    src/build/scripts.rs     copy, normalise, compile-check Lua
    src/build/overlay.rs     merge common and version overlays
    src/validate.rs          load through open-shen-resources, strict checks
    src/schema.rs            field report for one table
    src/report.rs            report.json writer
  sources/<version>.toml     where the raw inputs come from for that version
  names/excel/<Table>.json   obfuscated key -> name, per table
  names/binout/<version>/<path>.json   obfuscated key -> name, per binout file or folder
  names/paths.json           path hash -> pack-relative name
  names/SOURCES.md           how each name map entry was obtained
  overlay/common/<Table>.json
  overlay/<version>/<Table>.json
  packs/<version>/           build output, not committed (see distribution)
```

The tool depends on `open-shen-resources` by git revision, so `validate` is the server's own
reader and the overlay schema is the server's own structs; there is no second schema to drift
(agent). It depends on `open-shen-player-watcher` at the same revision for one fact only, which
trigger types are client-mode (`validate`, below).

### Version folders

One built pack per client version: `packs/7.2.0/`. The server's `resources.path` names one
folder, or a `.zip` holding one (016). Several client versions sharing a world (001) read the newest pack; an older client
receives only ids it knows because the protocol layer, not the pack, handles version differences.

`sources/7.2.0.toml`:

```toml
[excel]                      # ExcelBinOutput and BinOutput
dump = "animegamedata2"
revision = "<git commit of the dump>"
[scripts]
dump = "AstaPS-Resource"
revision = "<git commit>"
lua_era = "7.1"              # recorded in pack.toml; 7.2 Lua is not available
[overlay_seed]
dump = "AstaPS-Resource"
revision = "<git commit>"
[map_data]                   # optional; a maintainer-supplied map data set
path = "<local path>"
revision = "<date or hash of the copy used>"
```

The 7.2 pack uses the 7.1-era Lua (human: "Use 7.1-era Lua for 7.2"), with `lua_era = "7.1"`
recorded, accepting that 7.2 content groups are missing until a 7.2 set exists. Which overlay
tables the map data set seeds is decided when it is obtained; each such table names it as its
provenance in `overlay/README.md`, and its project and path are never written in a tracked file.

### Pack format 2 (SPEC.md)

The converted format stays (human: "Converted pack format is looking fine"). It keeps the
community dump's folder names (`ExcelBinOutput`, `BinOutput`, `Scripts`) but not their contents:
keys are renamed, digit-string hashes become numbers, split tables are merged, and `Index/`,
`Server/`, `pack.toml` and `report.json` are its own. A pack is therefore not a drop-in
Grasscutter or AstaPS resource folder, nor one of those a pack.

```
packs/<version>/
  pack.toml
  ExcelBinOutput/<Table>.json
  BinOutput/<Folder>/<file>.json
  BinOutput/_unknown/<hash>.json
  BinOutput/Scene/PointArray/scene<N>_point_array.json
  Index/PathHash.json
  Index/Names/<LANG>.json
  Scripts/{Common,Gadget,Quest,Scene}/...
  Server/<Table>.json
  Server/<Area>/<Kind>/<name>.json
  report.json
```

`pack.toml`:

```toml
[pack]
format = 2
format_minor = 0
client_version = "7.2.0"
built_at = "2026-11-16T00:00:00Z"
builder = "open-shen-pack 0.1.0"
[sources]
excel = "animegamedata2@<commit>"
scripts = "AstaPS-Resource@<commit>"
lua_era = "7.1"
```

Rules for every JSON file in a pack:

1. UTF-8, no BOM, LF line endings, pretty-printed with two-space indent and object keys sorted,
   so a rebuild from the same inputs is byte-identical and diffs read row by row (agent).
2. Excel and overlay tables are a top-level array of row objects.
3. Field names are the deobfuscated camelCase names wherever `names/` knows them; an unknown
   obfuscated key stays as it is and is listed in `report.json`.
4. 64-bit hashes are JSON numbers, never strings.
5. A table split across `<Table>_0.json`, `<Table>_1.json` in the dump (7.2: `TalkExcelConfigData`)
   is one file, rows concatenated in suffix order.

Compatibility: adding a file, a folder, a field, an `Index/PathHash.json` source or an
`Index/Names` kind is a `format_minor` bump; renaming, removing or changing the type of anything
the reader reads is a `format` bump, which needs a server release that accepts it (016's pin). A
reader keeps a path index entry whose `source` it does not know and drops a name row whose `kind`
it does not know. Format 2 removed the `convention` source, changed the file some hashes name
(an `_unknown/` file instead of a convention stand-in) and moved the hash-named main quest files
to `Quest/<id>.json`, keeping 1.2's re-keying of the main quest files by path hash; a format 2
reader refuses format 1 packs, which a rebuild replaces. The quest move is still format 2.0, not a
minor bump (it renames files) nor 3.0: no format 2 pack or reader had been released.

### JSON, not a binary format (agent)

Measured with `serde_json` on the 7.2 excel files: typed parsing runs at 0.77 to 1.04 GB/s, all
337 MB of excel parse untyped in 1.8 s on one thread, and the server's eventual set of about
480 MB parses in roughly 0.6 s at typed speed, well inside 016's 5 s budget. MessagePack or
bincode would cut file size and perhaps halve parse time, but would lose readable diffs of the
curated data and need a converter for every inspection. A binary format can come later as a
`format` bump if a measured start exceeds the budget.

### Name maps

- `names/excel/<Table>.json`: `{ "<obfuscated key>": "<name>" }`. Applied to keys at every depth
  of every row of that table. A mapped name that already exists in the same object is a build
  error (collision). Measured share of obfuscated key occurrences in 7.2: about 8.6% overall; for
  example 16 of 63 keys in `AvatarExcelConfigData`, 13 of 37 in `MainQuestExcelConfigData`, none
  in `WeaponExcelConfigData`.
- `names/binout/<version>/<path>.json`: the same shape, applied at every depth of the binout
  file or of every file in the folder at `<path>` (agent). Obfuscated binout names change between
  client versions (Starlight's 7.0 fallback names do not occur in 7.2), so
  these maps are per version. The 7.2 rename table for `LevelEntity` (66 files, every key except
  `$type` obfuscated) and `Common/ConfigGlobalCombat.json` (`defaultAbilities.IJAKKGBINDD` ->
  `defaultTeamAbilities`, whose values are `TeamAbility_*` names; `ECKEKIALKKH`, `DGMMHCBBEJK`)
  lives here (agent). `ECKEKIALKKH` (1 entry) is `nonHumanoidMoveAbilities` (row below); both
  are in `names/binout/7.2.0/Common/ConfigGlobalCombat.json`, and 017 reads them by name with no
  alias. `LevelEntity` has no table yet: its keys need 7.2 client evidence. `DGMMHCBBEJK` (12) is
  `evaluateGlobalValueAbilities` (row below), not the dungeon list: 3.4's `dungeonAbilities` is
  empty and 7.2 drops empty lists, so the table has no `dungeonAbilities` entry. The 7.2
  `Ability` table names `LimitHpDebtsByTagMixin`'s `LEKFLPFPKLC` `maxHpDebtRatio` and
  `GLMIOJMEJMA` `hpDebtTags`, and the heal tag predicate `EKFEGIIACOL` `ByHealTag`, which is a
  `$type` value, not a key, so that entry renames the value of `$type` only (043, 045; agent). A
  value entry is keyed `"$type:<value>"` in the same map, `"$type:EKFEGIIACOL": "ByHealTag"`
  (agent), and renames that `$type` value at every depth of the mapped files, keys untouched.
- `names/paths.json`: `{ "<u64 hash>": "BinOutput/Monster/ConfigMonster_<name>.json" }`. A
  hash-named file whose hash is in the map is written under the mapped name.
- `$type` values that are hashes rather than names (`BinOutput/WidgetNew/ConfigWidgetNew.json`,
  072) are renamed by `"$type:<value>"` entries like the heal tag predicate above. They come from
  analysis of the 7.2 client, never from the shape of the fields under them.

Each entry is curated by hand from reverse-engineering evidence and never guessed by the tool.
Evidence, in order: the 3.4 name of the same field in hk4e-sources' generated config classes
(`hk4e_data/src/txt_data_auto/`, `json_data_auto/`), matched by type and values; then runtime
inspection or static analysis of the 7.2 client. `names/SOURCES.md` records how each entry was
obtained, and the pull request that adds an entry carries the evidence. An entry is added when a
server plan needs the field; until then that plan runs on its configured fallback (017 rule 3), so
a missing entry never stops a feature.

### Entries server plans need

Each row below is a name map entry a server plan reads. "Located" means the 7.2 key is known and
the entry is written as shown; the others still need their evidence (above). Until an
entry exists its consumer runs on its configured fallback.

| Table or file | 7.2 key | Name | Status | Consumer |
|---|---|---|---|---|
| `Common/ConfigGlobalCombat.json` | `defaultAbilities.IJAKKGBINDD` | `defaultTeamAbilities` | added, located (`TeamAbility_*` values) | 044 |
| `Common/ConfigGlobalCombat.json` | `defaultAbilities.ECKEKIALKKH` | `nonHumanoidMoveAbilities` | added, located (the one list holding only `Unique_AbilityCrash`, an `onCrash` ability; AstaPS maps the same list to this name by its content); 017's alias is dropped | 044 |
| `Ability` | `LEKFLPFPKLC`, `GLMIOJMEJMA`; `$type` value `EKFEGIIACOL` | `maxHpDebtRatio`, `hpDebtTags`; `ByHealTag` | added, located (the one `LimitHpDebtsByTagMixin`'s dynamic float key and string list; the 7.2 client's heal tag check, Starlight's name) | 043, 045 |
| `Common/ConfigGlobalCombat.json` | `defaultAbilities.DGMMHCBBEJK` | `evaluateGlobalValueAbilities` | added on pack branch `feat/resources-global-value-abilities`, located (its 12 entries open with the four OverGrow abilities of the official 3.4 list); 017 also reads the key by alias, so no rebuild | 043 |
| `OverflowTransformExcelConfigData` | `LMHOIAPIKIF` | `transformBaseCount` | located (3.4 `transform_base_count`; 1 on the one row) | 054 |
| `ProfilePictureExcelConfigData` | `FBFBNKHLFAO` | `unlockType` | added, located (`PROFILE_PICTURE_UNLOCK_BY_*` values; post-3.4, so no 3.4 name); 017 keeps its alias for older packs | 054 |
| `RandomQuestEntranceExcelConfigData` | `filterList[].NJEPLOJHBCE`, `DIDEGDKGONM`, `NEBMMPNGPJG` | `filterType`, `filterFactor`, `filterParamList` | added, located by type against the 3.4 `RandomQuestFilterConfig` (hk4e-sources): the one `RQ_FILTER_*` enum, the one placeholder string, the one number list | 058 |
| `SceneExcelConfigData` | `EBDNOHNPCAI` | `isDeleteMapMarkPoint` | added, located by value: true on scenes 4, 7 and 9, exactly the official 3.4 rows that set it, and on no other scene the 3.4 table has; AstaPS-Resource's `isDeleteMapMarkPoint` (`HFGEEFKGLCB`) is none of the three; not read yet | 057 |
| `AvatarSkillExcelConfigData` | `DLHLHKFPKDI`, `GCDLBAKIMND`, `KMGPLDMAFNC` | `specialEnergyCostType`, `specialEnergyCostMax`, `specialEnergyCostStart` | added, located by value (AstaPS-Resource's rows 11065, 11145 and 11147); 017 keeps its aliases for older packs | 045 |
| `AvatarSkillDepotExcelConfigData` | `LHFOOPMJHBN`, its entries' `FINHFCNILNN` and `HGNPCIHMABD` | `specialProudSkillOpens`, `unlockCondition` and the condition's params | located by type (11-27-2026): beside `proudSkillGroupId` each entry holds one enum, read as `SPECIAL_PROUD_SKILL_OPEN_CONDITION_TYPE_*`, and one number list, whose values (one per entry, 26 entries on 26 depots, all `QUEST_FINISH`) are each a sub quest of `BinOutput/Quest`, as the 7.1 client's entry class holds an id, one enum and one number array; post-3.4, so no 3.4 name, AstaPS-Resource names the list and the type, and no source names the params, so they get no entry; read by 056 (017), the params in 7.3 as `IPCOMNMKAGB` | 056 |
| `AvatarFlycloakExcelConfigData` | `FLEHHGDBLBH`, `FBBOPPGICOK` | `flycloakId`, `materialId` | recovered (11-28-2026): the pack's keys are the row class's dump field names (`FLEHHGDBLBH` at 0x28, `FBBOPPGICOK` at 0x38), and the 7.2 client's table loader keys its rows by 0x28, so `FLEHHGDBLBH` is the table's id, `flycloakId` (017's 11-28-2026 entry), and `FBBOPPGICOK` `materialId` is inferred from 3.4's field order; the values are equal on all 19 rows; 017 reads `flycloakId`, with `FLEHHGDBLBH` as its alias; added (pack format 2.21; on the pack repository's main and the live `7.2.0` pack, 11-29-2026) | 056 |
| `AvatarExtraLevelExcelConfigData` | `DEBJGHMLJKG`, `IICJAJNFIOC` | `fromLevel`, `toLevel` | added, located by value (90 to 95, 95 to 100) | 056 |
| `AvatarWeaponSkinExcelConfigData` | `FBONEHOCBGM` | `weaponSkinId` | added, located by value (the ids `ITEM_USE_ADD_WEAPON_SKIN` lists, and AstaPS-Resource's `weaponSkinId` on the same `itemId`); the 7.2 client's skin table loader keys its dictionary by this field | 056 |
| `AvatarWeaponSkinExcelConfigData` | `OHIOEHOEJMI` | the use time type | to locate: the 7.2 client types it as the `USE_TIME_TYPE_*` enum (20 rows read `USE_TIME_TYPE_LEY_LINE`), but keeps no field names for the table, and AstaPS-Resource's dump leaves it obfuscated too; the enum is `USE_TIME_TYPE_NONE` 0 and `USE_TIME_TYPE_LEY_LINE` 1, read by the 7.2 client only for the skin ban message, so nothing here needs it (056) | 056 |
| `AvatarWeaponSkinExcelConfigData` | `NJOCABMDBMO` | not the group id | to locate: values 1001, 1002 and 101, each 1001 or 1002 spanning two `AvatarWeaponSkinGroupExcelConfigData` groups, so group membership comes from the group table's own skin lists; no plan reads it | 056 |
| `MaterialExcelConfigData` | none by the 3.4 name | `autoEnterBag` | not in the 7.2 data (no obfuscated material key matches it); the pack tool seeds the column from the official 3.4 values and the 8 later materials the official 4.0 values mark (format 2.12), and `Server/DropMaterial`'s `autoPick` stands in only on an older pack | 048 |
| `ForgeExcelConfigData`, `CombineExcelConfigData` | none by the 3.4 name | `unlockMethod`, `unlockParam` | not in the 7.2 data; the pack tool seeds both columns from the official 3.4 values (format 2.13), a row newer than 3.4 reading `FORMULA` when a 7.2 material's unlock item names it, `NONE` otherwise (`079#forge-and-combine-unlock-methods`) | 068 |
| `DungeonChallengeConfigData` | none by the 3.4 name | `isSettleWhenAllRelatedPlayerExitSightAsChild` | not in the 7.2 data (the 7.2 table has no obfuscated key); the pack tool seeds the column from the official 3.4 values, true on challenges 235 and 236 (format 2.14, `079#challenge-settle-and-counting`) | 047 |
| `ServerMessageExcelConfigData` | none by the 3.4 name | `luaKeys` | not in the 7.2 data; to seed from the official 3.4 values (no pack format yet) as one comma-joined string per row, `"ROGUE_FREE_TRIGGER_RUNE,ROGUE_FREE_REFRESH_CARD"`, on ids 1 to 9 (`079#lua-key-server-messages`); 017 also reads a list of strings, and any other value as no keys | 053 |
| `HideAndSeekSkillExcelConfigData` | none by the 3.4 name | `galleryAbilityGroupIndex` | not in the 7.2 data; to seed from the official 3.4 values (no pack format yet) as a u32 on all 14 rows, with 0 written out on skills 3 and 14, not left out (`079#hide-and-seek-skill-gallery-indexes`); once any row has one, 017 reads a row without it as 0, as official `getSkillGalleryIndex` does | 062 |
| `GCGRuleExcelConfigData` | `NHAGNPBLKNA`, `EGFNJPBJFGM` | `initTimeOut`, `disconnectTimeOut` | added, located by value: 7.2 rule 1 matches AstaPS-Resource's rule 1 (100, `disconnectTimeOut` 120) | 037, 074 |
| `GCGRuleExcelConfigData` | none | the monster think time | not in the 7.2 client: its rule class holds no list or scalar a think time could be (037, 11-24-2026), so it is server data (`079#gcg-ai-trees-and-timing`); 037's 1 s config stands in | 037 |
| `GCGRuleExcelConfigData` | `GGMHGAOOLCH`, `AGHKEPGNNDE`, `NMIOMMNKBEF` | `handCardLimit`, `firstDrawNum`, `secondDrawNum` | located by value against AstaPS-Resource's rules 1 to 3 (10, 5, 5; the only key at 10 on rules 2 and 3); the two draw counts are 5 on every row, so their order is to confirm on the 7.2 client before a row tells them apart; `handCardLimit` added (the pack's `names/SOURCES.md`), the draw counts not, 017 reads all three through aliases | 076 |
| `GCGRuleExcelConfigData` | `FENBFAOFJHF`, `EEHLFDDJNBH`, `CNPONNEIBDM`; `PNKOHBGIJPM`; `PPHOAOPGFGF` | `startBonusTime`, `rollBonusTime`, `roundTime`; `turnTime`; `clientProgressBarTailScaleTime` | the three pools by value on rule 1 (45, 40, 60, each the only key at its value); `turnTime` from the 7.2 client: the rule's native config getter 0x1478C5950 reads `PNKOHBGIJPM` (offset 0x4C of the row class) under the property token `IKIBBJFEHHE`, the same token as the `turnTime` parameter of the turn event's `Init` (7.2 0x1497E4E70; 2.8's readable `EvtGVTurnStart.Init(targetID, anchorPos, targetPos, turnTime, curveIndex)`), and getter 0x1478C58D0 reads `PPHOAOPGFGF`, so that key is the other 25; the four timer keys read through 017 aliases, not renamed in the pack | 076, 037 |
| `BinOutput/GCG/Gcg_DeclaredValueSet` | `$type` values `BFOANHFKJJE`, `LLKJNJCJEOJ`, `LLMGIPEGLEJ`; field `damageRatio` | `GCGDeclaredValueDamage`, `GCGDeclaredValueEffectAmount`, `GCGDeclaredValueIndirectDamage`; `type` | located by value: every key hash each one sits at is used by its official kind and by no other kind (-2060930438, the common damage key, among them), its `value` is an integer, and its `damageRatio` reads that kind's `type` (`EffectNum`, `IndirectDamage`; none for damage, which has no `type`); added, the `damageRatio` rename covering the folder's two other hashed kinds too; 017 keeps its aliases for older packs | 076 |
| `MatchNewRuleExcelConfigData` | `IOIILDAEIBE`; `AGHPDAGFGBD`, `LLMLEMBBHAE`; `BCMOHBGGMOD` | `isEnable`; `playerLevelBoundary`, `timeBoundary`; `dungeonSubType` | by type, value and order (the one bool; the boundary above `minLevel`, 55 or 50, and 5; the `DUNGEON_SUB_*` string; AstaPS-Resource's 3.4 column order); no client class reads the table (037, 11-24-2026); added: official `DungeonMatchPool` counts a player as old at `player_level >= player_level_boundary`, which only the 55 or 50 key fits; `MatchNewRuleRow` keeps its aliases | 037 |
| `MatchExcelConfigData` | `JNFFFEJOJCH`, `KPJOLGGKMLH` | `maxPlayerNum`, `minPlayerNum` | candidates by value (`JNFFFEJOJCH` is never below `KPJOLGGKMLH`; rows 103801 to 103803 read 4 and 2), to confirm on the 7.2 client: AstaPS-Resource maps the two the other way, which gives a max below the min; 017 reads them through aliases meanwhile; the general match 103801 check on `src/matching/service.rs` in `src/open-shen-multi/INDEX.md` confirms it | 037 |
| `DraftExcelConfigData` | `MMAEHAEJPDE` | `isNeedTwiceConfirm` | candidate by value, to confirm on the 7.2 client: one of the row's three scrambled booleans, true on the galleries 1001, 1003 to 1005 and 2001 to 2004 only, the rows a second confirm round fits; 017 reads it through an alias meanwhile, and a draft without it runs at the invite agree | 071 |
| `ConstValueExcelConfigData` `CONST_VALUE_SOCIAL_CONFIG` | positional `value` slots | friend cap, request cap, blacklist cap | settled by 036 (human answer: slots 0, 1 and 2); positional slots are no name map entry, so `names/` carries nothing | 036 |
| `ReputationLevelExcelConfigData` | `LBPGCPBMBBK`, `OOHICIKJAHN` | `requestNum`, `requestAcceptNum` | added on a name map branch awaiting merge, the rows reading both keys meanwhile; both are 3 on all 46 rows, and the 7.2 client reads neither, so their order cannot be obtained from it (069, 12-03) | 069 |
| `RoutineTypeExcelConfigData` | `AGOEELJPFGM`, `JBCBBJKPJNC` | `refreshNum`, `rewardLimitNum` | not added: both are 5 on the one row, so the order is an agent pick read through aliases; the 7.2 client's code cannot tell them apart (069, 12-03) | 069 |
| `AranaraCollectionExcelConfigData` | `PHHOGPAAAPH` | `type` | added, located (the row's one field besides `id`, `ARANARA_COLLECTION_TYPE_*` values) | 069 |
| `TribalReputationExcelConfigData`, `TribalReputationLevelExcelConfigData`, `TribalReputationExploreExcelConfigData`, `TribalReputationQuestExcelConfigData`, `TribalReputationEntranceExcelConfigData` | `APMMIEAGIDA` | `tribeId` | added, located, recovered (the one field every tribal table shares; values 1 to 6 group each tribe's rows; post-3.4, so no 3.4 name) | 069 |
| `HomeworldLevelExcelConfigData` | `EMPOBPPEDJI`, `MOJLHFEFMBB` | `furnitureMakeSlotCount`, `deployNpcCount` | added, located through the 3.4 names (1 to 9 and 15 at level 10; 1 to 8, which AstaPS-Resource's `deployNpcCount` matches level for level) | 075, 052 |
| `DailyDungeonConfigData` | `CHGDPBMNDEF` | `saturday` | located by shape: equal to `wednesday` on all 64 7.2 rows, as Monday and Thursday, Tuesday and Friday pair up on every row, while the other three obfuscated keys equal `sunday` on all 64; added (AstaPS-Resource's `saturday` agrees on all 64 rows); 017 keeps its alias | 050 |
| `CaptureExcelConfigData` | `OHMCGGDDLFI`, `EHFBCOGJBMG` | `captureTagConfig`, `captureType` | located by value: AstaPS-Resource's 150 named rows match 7.2's on every monster, tag type, `dropID` and `itemID` (7.2 adds 28021603); added; 017 keeps its aliases | 072, 053 |
| `WidgetNew/ConfigWidgetNew.json` | hashed `$type` values | the class names | added for the 25 values 072 recovered (Progress 11-24-2026 06:30), as their 3.4 `ConfigWidgetNew` classes; the other 19 stay hashed | 072 |
| `WidgetNew/ConfigWidgetNew.json` | `$type` value `DIKGGOAFEFN` (row 220026, the only row with it) | `ConfigWidgetToyAdeptiAbode` | located by client behaviour, not by field shape: pressing Place on 220026 makes the 7.2 client send `WidgetDoBagReq` with `widget_creator_info` (pos and rot), and official 3.4 reads `widget_creator_info` only in `WidgetGadgetCreator::onDoBagUse`; added, 072 keeps reading the hashed name too | 072 |
| `LevelDesign/Routes` | `_name`, `_points`, `_pos` | `name`, `points`, `pos` | located (3.4 `ConfigLevelRoute` field names; 23 7.2 routes already spell them so) | 048 |
| `GCGWeekRefreshExcelConfigData`, `GCGSceneDistributionExcelConfigData` | `FMNCGBOGHPH`, `CHJLNJAMCJA`, `OMAPHBJEPNL`; `DIIMJDJDOEJ`, `JAIEDJNADAA` | `npcRefreshList`, `characterNpcRefreshList`, `refreshDays`; `inviteScenePoint`, `catSuiteIndex` | added, located by value through the 3.4 names (074's table); `gcgLevel` and `dailyRefreshCount` (equal on both rows) and the two scene point lists are told apart only by the 3.4 declaration order, so they stay out of the map and 017 reads them through aliases | 074 |
| `BattlePassScheduleExcelConfigData` | `KJCEFNKLGBO`, `KMGNKDNHNOM` | `cyclePointUpperLimit`, `extraPaidAddPoint` | candidates by value, order unknown: both keys are 10000 on every 7.2 row, as both 3.4 fields are on every AstaPS-Resource row, so the cap reads the same either way; 017 reads `KJCEFNKLGBO` through an alias meanwhile | 064 |
| `BattlePassRewardExcelConfigData` | `GKOBCLIJOGM`, `JEEPPKEEOOK`, `NEILENHEHNH` | `indexId`, `freeRewardIdList`, `paidRewardIdList` | added, located by value: the row's one integer besides `level`, and the one-entry and two-entry lists AstaPS-Resource names free and paid on all 200 rows; 017 keeps its aliases | 064 |
| `ShopmallRecommendConfigData` | `condVec[].LEEOGLHOKII` | `param1Str` | located by value: the one row's level cond reads `"1"`, as AstaPS-Resource's `param1Str` on the same row; added; 017 keeps its alias | 064 |
| `CusmtomGadgetSlotExcelConfigData` | `passPartIdList`, `optionalPartsIdList` | `optionalPartsIdList`, `passPartIdList` (official `optional_parts_id_list`, `pass_part_id_list`) | located by value: the 7.2 dump names the two lists the other way round; AstaPS-Resource's `optionalPartsIdList` equals 7.2's `passPartIdList` on all 90 rows, and official refuses a part outside the optional list, which only the 90-row list allows; 017's `CustomSlotRow` reads the 7.2 keys swapped | 052 |
| `AvatarSkillExcelConfigData`; `Ability` (`ClearShareCD`) | `MGHCOOIHKFA` | `shareCDID` | added, located by value: every value is a `ShareCDExcelConfigData` id, and `ClearShareCD`'s field is the same identifier; 017 keeps the alias until the live pack is rebuilt with the map | 045 |
| `BlossomChestExcelConfigData` | `KDINCOCNHKF` | `chestGadgetId` | added, recovered from the 7.2 client's chest row reader (069); 017 reads both keys | 069 |
| `HomeWorldRaiseFishExcelConfigData` | `HKBEDFHPPID`, `BHGPIELAGNI` | pond special type, the fish special types it takes | located by value (`Fishpond`, `Fishtank`, `LavaFishpond`; `["Fish"]`, `["LavaFish"]`); post-3.4 table, no 3.4 name, not in the map, 017 reads the keys | 052 |
| `Coop` | 36 keys and `$type` values (the pack's `names/SOURCES.md`) | the 3.4 `ConfigCoop` names, `isEnd` among them | added, located by shape and value against hk4e-sources `ConfigCoop.cpp`; the three top-level bools and the select option's two cond groups stay unnamed | 060, 061 |
| `NewActivityCondExcelConfigData` | `cond[].BGLJBDDGCPF` | `param` | added, located (the 3.4 cond's one field besides `type`; AstaPS-Resource's `param` agrees on all 3,022 shared rows); 017 keeps its alias | 062 |
| `QuestGlobalVarConfigData` | `HHPODGKCNCF` | the groups whose Lua writes the var | located by value: a list of scene group ids on 101 of the 1,510 7.2 rows (220343047 on 603402, 610301006 on 7006702), on 30 of the read vars no exec writes; post-3.4 (official 3.4's row holds only `id` and `defaultValue`), no source names it, so it is not in the map and 017 reads the key as `groups`; already in the pack as the client has it, no rebuild | 080 |

### Path index

`Index/PathHash.json` is an array of `{ "hash": <u64>, "path": "<pack-relative path>",
"source": "path" | "file_name" | "name_map" }`, sorted by hash. The hashes are the client's own
(human: compute the real path hashes, convention only as a marked fallback; then: copy the
referenced `_unknown/` files into the pack under `BinOutput/_unknown/` and drop the convention
fallbacks, so the pack becomes format 2):

- The client's path hash of a binout file is the first 8 bytes, little-endian, of the MD5 of
  `Data/_BinOutput/<path below BinOutput, without .json>.MiHoYoBinData`, zero-padded to the next
  multiple of 256 bytes (a 256-byte string pads to 512). The low 40 bits are the asset index name
  hash of Genshin-Reverse's `mihoyo_name_hash`. Proven on the 7.2 dump against hashes whose file
  is known unambiguously: 2,150 of 3,518 `MonsterExcelConfigData.combatConfigHash`, 154 of 169
  `AvatarExcelConfigData.combatConfigHash` and 9,222 `NpcExcelConfigData.animatorConfigPathHash`
  values equal the hash of a named file's path (nested folders such as
  `AnimatorConfig/NPC_Controller/NPC_Controller_Special/` included), and each of the 126
  hash-named `BinOutput/Quest/` files is the hash of `Quest/<main quest id>`. Every other excel
  hash of those two tables is a hash-named file's stem. The longest allow-listed path is 146
  bytes with the suffix, so the 512-byte padding is untested on 7.2 data.
- `path`: a file with a real name; the hash is computed from its path. An all-digit stem that fits
  in `u32` is a real name too: the `Quest/<main quest id>` files are named by id, as the 126
  hash-named quest files show. That is proven on `Quest/` only; in 7.2 every other stem of that
  form is an 8-digit placeholder (below).
- `file_name`: a file named `<u64>.json` with a stem above `u32::MAX`, which the dump could not
  name; the hash is its stem.
- `name_map`: a hash-named file renamed by `names/paths.json`. Every entry's path must hash to
  its key, whether or not the dump has that file, or the build fails, so a wrong entry cannot
  slip in.
- A file the dump named by 8 lowercase hex digits is a placeholder: the digits are bits 8 to 39
  (hex digits 7 to 14) of its path hash (`GCG/Gcg_DeclaredValueSet/70379469.json` is
  `Char_Skill_17094`, hash `0x8250327037946953`). The one `names/paths.json` entry in the
  placeholder's own folder whose hash carries the digits renames it, indexed `name_map` (human:
  "Recover names"); an entry in another folder never does, and two in its folder fail the build.
  A placeholder no entry renames is written under its digits, left out of the index and listed in
  `report.json` (`unindexedBinout`). An entry's key is the hash of its own name, so its 64-bit
  check holds by construction and the 32 digits are the only outside evidence; the file's content
  has to fit the name too. 7.2 has 26, all named, so `unindexedBinout` is empty: the 22 in
  `GCG/Gcg_DeclaredValueSet/` by each file's own `name` field (one name tried per file), and the 4
  in `Monster/` by a search over names built from the 7.2 dump's names, each fit backed by the
  file's content: `ConfigAnimal_MantaRay_01`, `ConfigAnimal_Aplysia_01` and
  `ConfigAnimal_Turtle_01` (the only users of `Animal_DivingAbsorb_Testing`) and
  `ConfigMonster_Soldier_Male_Standard_Gun_Rifle_Test` (the audio set of
  `ConfigMonster_Soldier_Male_Standard_Gun_Rifle`, the weakest). The search's total was not
  recorded; one stage alone tried about 3.7e8 names, about 0.34 expected chance hits, so a
  wrong `Monster/` name is plausible. `names/SOURCES.md` holds the evidence. The
  placeholder rule wins over the `u32` one, so an 8-digit main quest id would be read as one; the
  longest in 7.2 has 5 digits.
- Main quest files: the 7.2.0 dump names 126 main quest files (ids 7022 to 77700) only by path
  hash. The build writes each under `Quest/<id>.json`, `id` being the main quest id inside it,
  indexed `path` (human: "Pack tool renames them to <id>.json"), unless `names/paths.json` maps
  it. A file whose `Quest/<id>` path does not hash back to its stem, or whose id-named file the
  dump also has, fails the build rather than overwrite one.
- Followed excel fields: the fields that name binout files by path hash, found by matching every
  excel value above `u32::MAX` against the hashes of every 7.2.0 dump file. Those whose files are
  in the pack are followed, each with the folder its files belong to:
  `AvatarExcelConfigData.combatConfigHash`, `manekinJsonConfigHash`, `KADLDGKLEPC` (the
  `ConfigAvatar_Kanban_*` files) and `ICPNLLMONLJ` (Mannequin and Traveler rows, `_unknown/` only)
  for `Avatar`, `MonsterExcelConfigData.combatConfigHash` for `Monster`. The rest name files in
  folders the pack leaves out and are not followed: the `animatorConfigPathHash` of
  `AvatarExcelConfigData`, `AvatarCostumeExcelConfigData` and `AvatarHeroEntityExcelConfigData`
  (`AnimatorConfig/`) and `NpcExcelConfigData.jsonPathHash` (`Npc/`). An obfuscated field keeps
  its obfuscated name in the tool's list until `names/excel/` maps it.
- `_unknown/`: the dump's `BinOutput/_unknown/` holds hash-named files it could not place in a
  folder (360 in 7.2.0). The folder is not allow-listed, but a file there whose stem a followed
  field names, and whose hash no allow-listed file holds, is copied to
  `BinOutput/_unknown/<hash>.json` and indexed `file_name`, or written under its
  `names/paths.json` name and indexed `name_map`. It gets the `names/binout/` maps of the folder
  its field names, and a hash fields of two folders name fails the build. A symbolic link in
  `_unknown/` fails the build, as in every input tree. In 7.2.0 that is 27 files: 23 for the 37
  `combatConfigHash` rows (33 monster, 4 avatar) no allow-listed file resolves, 2 for the 4
  Traveler `manekinJsonConfigHash` rows and 2 for the 6 `ICPNLLMONLJ` rows. Every followed row
  resolves to its own file.
- No convention fallback: format 1's `convention` source, a row's config guessed from
  `monsterName` or `iconName` when its hash had no file, is gone. A hash with no file in the pack
  stays out of the index and is counted in `report.json` (`unresolvedHashes`).

Two files with one hash fail the build. Of `LevelDesign/`, only `LevelDesign/Routes` is
allow-listed: the rest holds 2 named files whose hash-named copies sit beside them, so adding it
needs a rule for that first. The 13 hash-named route files are named in `names/paths.json` by
their path hash (`scene<N>_<x>_<y>_routes`, scenes 1 and 3). The server
only looks hashes up (017); all inference happens here, once, and is visible in the index.

### Name index

`Index/Names/<LANG>.json`, one file per text map language, is what 017's `NameIndex` loads for
034's commands: an array of `{ "kind": "ITEM", "id": <u32>, "name": "<display name>" }` sorted by
kind, then id, then name; an id can carry several names. In the 7.2 dump the names sit in the
`TextMap_Medium<LANG>.json` set, not in `TextMap<LANG>.json`, so the build reads both sets
(split files such as `TextMap_MediumRU_0.json`, `_1.json` merged) and skips empty strings. Where
each kind's names come from, measured on 7.2 English:

| Kind | Source | Resolves |
|---|---|---|
| `ITEM` | `nameTextMapHash` of `MaterialExcelConfigData`, `WeaponExcelConfigData`, `ReliquaryExcelConfigData` | 10,415 of 10,679; 270 of 288; 4,322 of 4,352 |
| `AVATAR` | `AvatarExcelConfigData.nameTextMapHash` | 169 of 169 |
| `MONSTER` | `describeId` to `MonsterDescribeExcelConfigData.nameTextMapHash`; the row's own hash resolves for none | 1,871 of 3,518 |
| `GADGET` | `jsonName`, untranslated, the same in every language: no 7.2 gadget `nameTextMapHash` resolves | 24,074 of 31,682 carry a `jsonName` |
| `QUEST` | `MainQuestExcelConfigData.titleTextMapHash`, under the main quest id | 2,661 of 4,543 |
| `SCENE` | `DungeonExcelConfigData.nameTextMapHash` under its `sceneId`, plus every scene's untranslated `scriptData`; `SceneExcelConfigData` has no name hash | 682 of 2,426 dungeon names |

Rows whose name does not resolve are left out and counted in `report.json` (`namesUnresolved`).
The index is a convenience for operators: a kind's coverage gaps mean a number is typed instead.
Adding a kind is a `format_minor` bump, so a reader drops rows of a kind it does not know. A
lookup by name that fits several entries lists every fitting name rather than picking one (human).

### Build tool

```
open-shen-pack build    --version 7.2.0 --excel-root <dir> --scripts-root <dir> --out packs/7.2.0
                        [--zip packs/7.2.0.zip]
open-shen-pack validate packs/7.2.0 [--strict]
open-shen-pack schema   packs/7.2.0/ExcelBinOutput/MonsterExcelConfigData.json
```

`build` steps, in order, each writing into a fresh temporary directory that replaces `--out` only
when every step passes:

1. Read `sources/<version>.toml`; refuse if the input roots do not exist.
2. Excel: every file in `ExcelBinOutput/` except the deny list (client presentation tables such
   as `DialogExcelConfigData`, 93 MB, and `ManualTextMapConfigData`); merge split tables; apply
   `names/excel/`; convert digit-string hash values to numbers; write sorted.
3. BinOutput: only the allow list of folders the server reads (`Ability`, `AbilityGroup`,
   `Avatar`, `Common`, `Coop` (060), `Gadget`, `GCG` (074, 076), `HomeFurniture/Fishpond` (052,
   format 2.11; `HomeFurniture/Fishtank` stays out, the 7.2 dump decodes it wrong), `HomeworldDefaultSave`,
   `LevelDesign/Routes` (048, format 2.1), `LevelEntity`, `Monster`, `Quest`, `Scene/Point`, `Scene/WorldArea` (039), `Talent`,
   `Widget`, `WidgetNew` (072)); `BinOutput/Talk` (57,643 files) and the other folders are left
   out. The `_unknown/` files a followed excel field names, when no allow-listed file holds the
   hash, are copied to `BinOutput/_unknown/`, and the hash-named main quest files are written
   under their id (path index, below). Rename hashed files from `names/paths.json`; apply
   `names/binout/<version>/`. Adding a folder is a
   `format_minor` bump; the five folders after the first list and `Scene/PointArray` (step 5) are
   format 1.1.
4. Build `Index/PathHash.json`, then `Index/Names/` from the excel root's `TextMap/` folder.
5. Scripts: copy `Scripts/` with CRLF turned into LF (1,733 files in AstaPS-Resource have CR) and
   any BOM stripped; compile every file with Lua 5.4 (`mlua`, same flavour as 019). A file that
   does not compile is left out and listed (two group files in scene 20136 fail with malformed
   numbers). Common modules that are only a TODO stub are counted (189 of 395 in AstaPS-Resource).
   Scene point arrays come out of the same dump: each `Scene/<N>/scene<N>_point_array.json`
   (86 scenes, 1,550 arrays in AstaPS-Resource) is written to
   `BinOutput/Scene/PointArray/scene<N>_point_array.json` under the JSON rules, shape unchanged:
   an array of `{ pointArrayId, platformPointList: [{ pointId, position, rotation, velocity,
   time, isReachEvent, rotAxis, rotSpeed, arriveRange }], configPointMap,
   isMoveToRoutePointOnInit, isSimulateTempRouteByTime }`. These are the files the official
   server reads per scene (`JsonConfigMgr::loadSceneRoute` parses a scene file whose name holds
   `point_array` as `ConfigPointArrayList`; `findScenePointArray` looks arrays up by scene and
   id). The 7.2 dump carries none (its `BinOutput/Scene/Point` holds points only), so they are
   7.1-era like the scripts; `report.json` counts them (`pointArrays`).
6. Overlay: start from `overlay/common/`, then for each table in `overlay/<version>/` replace rows
   with the same key and append new ones; a rule 6 file replaces the common file of its name.
   `report.json` counts each table's rows, or each directory's files, by the layer they came from
   (`overlaySources`); the table's provenance is its `overlay/README.md` row (agent).
7. Write `pack.toml` and `report.json`.
8. With `--zip <file>`: write the staged pack as a zip to `<file>.partial`, every file under one
   top-level folder named after `--out`'s folder (`7.2.0/pack.toml`), so unzipping recreates
   the directory pack and 016 finds it by its one-folder rule. Files only, no directory or link
   entries, sorted by path, Deflate, modification time fixed at 1980-01-01 and mode `0644`, so a
   rebuild from the same pack is byte-identical. `<file>.partial` is renamed to `<file>` after
   the directory swap, so a failed build leaves the last zip as it was (agent).

`report.json`:

```json
{
  "namesUnresolved": { "EN": { "ITEM": 312, "MONSTER": 1647, "QUEST": 1882 } },
  "obfuscatedKeys": { "<Table>": ["<key>", "..."] },
  "overlaySources": { "Server/<Table>": { "7.2.0": 8803, "common": 21885 } },
  "pathHashSources": { "file_name": 1078, "path": 11728 },
  "pointArrays": { "arrays": 1550, "scenes": 86 },
  "resolvedHashes": {
    "<Table>.<field>": { "file_name": 1368, "path": 2150 }
  },
  "rowCounts": { "<Table>": 3518 },
  "scriptStubs": 189,
  "scriptsExcluded": ["Scene/20136/scene20136_group220136003.lua"],
  "unindexedBinout": [],
  "unresolvedHashes": {}
}
```

`validate` prints `danglingReferences` (`{ "<Table>.<field>": 4 }`), `dropCycles` (the ids a
walk reaches again while under them, walked as 017's `drop::cycles`), `scriptsNotCompiling` and
`watcherIdClashes` (`[{ "id": 70001, "kinds": ["Achievement", "Activity"] }]`) as JSON in
`report.json`'s style rather than writing into the pack's `report.json`, which stays the build's
(agent).

`validate`: parse `pack.toml`, run `open_shen_resources::ResourcePack::load` with `Area::ALL`, and
compile every script again; a load error or a script that does not compile fails it. `--strict`
turns dangling references and `DropTable` cycles (which the official loader refuses, 017) into
errors; CI of the pack repository runs `validate` (not strict) on every pull request, once the
pinned Open Shen revision is published. The command sits behind the tool's non-default
`validate` cargo feature, so `build` and `schema` never compile Open Shen; cargo still fetches
the pinned revision to resolve the lockfile (agent).

`validate` also reports every bare watcher row id shared by two client-mode rows of different
watcher tables (061's `WatcherKind`s), a row being client-mode when 061's `handler` for its
trigger type is `TriggerMode::Client`. The reader loads only the global watcher table so far, so
on a real pack the report covers that table alone and stays empty until another kind's table
loads. Watcher ids reach the wire bare and only client-mode
watchers reach it, so that is the one case where a client report would be ambiguous. Ids shared
with server-mode rows are not reported; 061 keys them apart.

`schema`: for one table, every key path seen, its JSON types, and the number of rows carrying it,
so a server plan can declare its row struct (017) in minutes.

### Card game text (`gcg-text`)

Human (2026-11-28): "Design and build gcg-text now (recommended)", with the note "If you’re
referring to pulling textmap strings, it’s best to make this a Bun script that also considers the
wiki and it’s cache."

`gcg-text` writes the card-game text an agent needs to author card behaviour (human, GCG card
text) for `Server/Gcg/Skill/` (076). It is a Bun script in Open Shen, `tools/gcg-text/`, not a
pack tool command: the server never reads its output, no pack carries it, and the TypeScript
rules live in Open Shen (agent). Its output is game text, so it is written where `--out` says
and never committed (Licensing).

```
bun run src/main.ts --dump <dir> --wiki-cache <dir> --out <file> [--lang EN]
```

`--dump` is a raw 7.2 dump root in animegamedata2's layout (`ExcelBinOutput/`,
`BinOutput/GCG/Gcg_DeclaredValueSet/`, `TextMap/`); the pack carries no text maps. A `--lang`
that names no text map file is refused. The keys it
reads are plain in the 7.2 dump. `--wiki-cache` is a folder of Fandom wiki pages, `pages/<slug>.json`
per page (`{ title, wikitext }`, or `{ title, missing: true }`) and `meta/cat_<slug>.json` per
category (a title list), the slug being the title with every run of characters outside
`[A-Za-z0-9._-]` turned into `_`, trimmed of `_` and cut to 180; the script reads it and adds
what it fetches.

Rows, read from the 7.2 tables:

- `GCGCardExcelConfigData`: action cards, statuses and summons. `nameTextMapHash`,
  `descTextMapHash`, `descOnTableTextMapHash` (the table tooltip, which may hold live counters)
  and `skillList`.
- `GCGCharExcelConfigData`: character cards. `nameTextMapHash`, `descTextMapHash`, `skillList`.
- `GCGSkillExcelConfigData`: skills. `nameTextMapHash`, `descTextMapHash`, `skillJson` (the
  declared value set's name).
- A row whose name and texts are all empty is left out (internal skills such as
  `_Global_LifeAsShield`). The card face and card view tables hold skins and prefabs, not
  behaviour, and are not read.

Text maps: every `TextMap<LANG>.json`, `TextMap_Medium<LANG>.json` and their split files
(`TextMapRU_0.json`, `_1`) of the one language, merged. Only hashes these rows reference are
written, so the file holds card-game strings exclusively.

Placeholders, read from the 7.2 rows (every reference of a letter names a row of one table):

| Form | Resolves to |
|------|-------------|
| `$[C<id>]` | the `GCGCardExcelConfigData` row's name |
| `$[A<id>]` | the `GCGCharExcelConfigData` row's name |
| `$[S<id>]` | the `GCGSkillExcelConfigData` row's name |
| `$[K<id>]` | the `GCGKeywordExcelConfigData` row's title, up to its first `\|` |
| `$[K<id>\|s1]` | the title's `s1:` variant (`Prepare Skill\|s1:prepares` gives `prepares`) |
| `$[D<key>]` | the declared value keyed by the signed 131 string hash of `<key>` in the skill's `Gcg_DeclaredValueSet/<skillJson>.json` (`__KEY__DAMAGE` hashes to -2060930438; the `D` is not hashed) |
| `$[G<id>]`, anything else | left as written (`G` is a live counter on the table tooltip) |

A `GCGDeclaredValueDamage` writes its `value`; a `GCGDeclaredValueElement` writes the title of
its element's `GCGElementExcelConfigData` `keywordId`. An element declared with no `value` is
left as written rather than read as the typeless Physical row, since nothing in 7.2 says so (202
skills; the wiki says Physical DMG for each of the 142 it fills). Other declared kinds are left
as written; no 7.2 description uses one. 1,081 of the 1,287 `$[D` placeholders in 7.2 resolve;
the other 206 are 199 valueless elements and 7 keys their set lacks. After resolving, `<color=…>`, `</color>` and
`{SPRITE_PRESET#<n>}` are dropped and the text maps' literal `\n` becomes a newline. Every
placeholder or template still in an entry's text, the player-named `#{REALNAME[..]}` of the
Wanderer included, is listed once under `unresolved`, with no guess.

Wiki: 7.2 text wins and the wiki fills its gaps. Only an English run looks an entry up, only a
card or a skill (a character card's page has no effect; its skills have pages of their own), and
only when its description is empty or still holds a `$[` after resolving. The page title comes
from the cached category listings, `Genius Invokation TCG Cards` for cards and
`Character Card Skills` for skills: the one title equal to the name or starting with
`<name> (`, or, when a skill fits several, the one that is `<name> (<its character's name>)`
(a skill several character cards list takes the lowest card id's name). No single title, no
lookup. An entry another entry of its kind shares a name with is not looked up at all: 7.2's
same-named rows are often variants with other effects (PvE and boss copies), so the page would
be a guess. It carries `sameName`, the other ids, instead. The page's infobox `effect` is written raw (wikitext) under `wiki`,
beside the 7.2 text, never merged into it. A page or listing missing from the cache is fetched
from the wiki's API with a generic user agent, at most one request a second shared with other
users of the cache through `meta/.rate` (the last request's Unix time, read and written under the
exclusive `flock` the other cache users take), with a 30 second timeout and one retry on a 5xx,
and cached by writing a temporary file and renaming it. Only a `missingtitle` reply is cached as
a missing page; any other API error stops the run and caches nothing.

Output: a JSON array sorted by `kind` (`card`, `character`, `skill`), then `id`, empty fields
left out:

```json
[
  { "kind": "card", "id": 331101, "name": "Elemental Resonance: Woven Ice",
    "description": "Create 1 Cryo Die.\n(You must have at least 2 Cryo characters ...)" },
  { "kind": "character", "id": 1101, "name": "Ganyu", "skills": [11011, 11012, 11013, 11014] },
  { "kind": "skill", "id": 11012, "name": "Trail of the Qilin",
    "description": "Deals 1 Cryo DMG, creates 1 Ice Lotus." }
]
```

An entry the wiki filled also carries `"wiki": { "title": "<page>", "effect": "<wikitext>" }`;
one it skipped for a namesake carries `"sameName": [<id>, ..]`, and one whose text kept a
placeholder `"unresolved": ["$[D__KEY__ELEMENT]"]`.

Unit-tested with `bun test` on hand-written rows (no in-game check: the client never sees the
output): `merges the split and medium text maps of one language and no other`,
`refuses a language no text map file has, reading it literally`,
`hashes a declared value key as the 7.2 sets do`,
`resolves card, character, skill and keyword references to their names`,
`picks a keyword title's variant when the reference names it`,
`writes a declared damage value and its element's keyword title`,
`leaves an element the set declares without a value as written`,
`leaves a live counter and an unknown key as written`,
`drops colour tags and sprites and turns literal newlines into newlines`,
`writes only card game rows that carry text, with their skills`,
`lists the placeholders and templates it left as written, once each`,
`sorts entries by kind then id`, `names a cache file as the shared cache does`,
`finds the one fitting title, or the one naming the skill's character`,
`reads the effect from a card game infobox`,
`looks up the wiki only for cards and skills whose 7.2 text leaves a gap`,
`skips the wiki for a gap entry whose name another entry of its kind carries, naming them`,
`titles a skill two character cards list after the first of them`,
`reads a cached page without fetching`,
`fetches a missing page once and caches it as missing`,
`refuses an API error other than a missing page and caches nothing`,
`caches a fetched page under the title asked and the one it redirects to`,
`fetches every batch of a category listing once`,
`retries a request the wiki answered with a 5xx once, a second later`.

### `Server/` overlay format

Open Shen's own data that the client never ships. Rules:

1. One file per table: `Server/<Table>.json`, PascalCase, never ending in `ExcelConfigData`, so
   overlay tables cannot be mistaken for client tables. Rule 6 is the one exception.
2. Top-level array of rows; camelCase fields; ids are numbers; enums are the client's
   SCREAMING_SNAKE names; times are RFC 3339 UTC strings; durations are integer seconds in a
   field ending `Secs`. `LeyLineReliquaryDrop`'s `costType` stays the 7.2 wire number until the
   resin cost type enum is mapped (q330 assumed).
3. Each row has a key field (`id` unless the table says otherwise); keys are unique after the
   common and version merge.
4. The server parses overlay rows with `deny_unknown_fields`: it is our format, so a typo is an
   error, not a silently ignored field (agent).
5. `overlay/README.md` lists every table with its provenance (hand-authored, or seeded from a
   named dump at a named revision), since an overlay row is a claim about official behaviour.
6. `Server/<Area>/<Kind>/` is a directory overlay of one JSON object per file, named
   `<name>.json`, used only for script-like authored content (`Server/Gcg/Skill/`, 076). The
   common and version merge replaces whole files by name. Added in format 1.1.

Seeding from fan-made data is allowed (human: "Seed server overlay from fan-made data"); a seeded
table keeps its provenance line and the note that its rows are not official.

Initial tables:

| Table | Key | Rows from | Status for 7.2 | Consumer |
|---|---|---|---|---|
| `VisionLevel` | `level` | Grasscutter and AstaPS `config/ConfigContainer.java` `visionOptions` (six rows, fan-made) | seed available | 040, M1 |
| `ChestDrop` | `dropTag`, `minLevel` | AstaPS `data/ChestDrop.json` (fan-made; `index` written as `dropTag`, its `type` label left out) | seeded | 017 Drop area, 048, M2 |
| `DropTable` | `id` | AstaPS-Resource `Server/DropTableExcelConfigData.json` (fan-made), 50 of its empty rows filled from AstaPS's drop snapshot | seeded | 017 Drop area, M2 |
| `DropSubTable` | `id` | AstaPS-Resource `Server/DropSubTableExcelConfigData.json` | seeded | 017 Drop area, M2 |
| `DropMaterial` | `itemId` | AstaPS-Resource `Server/DropMaterialExcelConfigData.json` (`id` written as `itemId`, only `autoPick` kept, rows without a 7.2 material row left out) | seeded; read for `autoPick` (row `{"itemId": 305, "autoPick": true}`, the Anemo Sigil), the stand-in for the hidden `autoEnterBag` until the name map locates it | 048, M3 |
| `ChestDropFix` | `sceneId`, `groupId`, `configId` | none: hand-authored, community-collected (human); `chestDropId` or `dropTag` per chest, read by 048 over the script's fields | seeded empty | 017 Drop area, 048 |
| `FishDrop` | `fishId` | none: official `FishExcelConfigData.dropIdList`'s drops for the fish newer than 3.4, `{"fishId", "catches", "dropItems": [{"list", "itemId", "catches", "min", "max"}]}`: each line drops on its `catches` of the row's `catches`, `min` to `max` of the item, `list` kept for the format (`079#fish-catch-drops`); official 3.4 gives no 3.4 fish a drop, so those take no row | optional; read (`server/fish_drop.rs`, absent: a catch pays its reward row and the pool's drop; a fish row listing a drop id keeps it; an unknown, repeated or 3.4 fish, a line outside its row's catches, a count from 0 or reversed, an unknown item, or an item a pool stocking the fish can drop (a catch would pay it twice) fails the load) | 048, 069 |
| `DropMaterial` | `itemId` | AstaPS-Resource `Server/DropMaterialExcelConfigData.json` (`id` written as `itemId`, only `autoPick` kept, rows without a 7.2 material row left out) | seed available; read for `autoPick` (row `{"itemId": 221001, "autoPick": true}`), the stand-in for the hidden `autoEnterBag` until the name map locates it; the 7.2.0 pack does not carry it yet | 048, M3 |
| `MonsterDrop` | `monsterId` | AstaPS-Resource `Server/DropSubfieldMapping.json`, `SubfieldMapping.json` | no table of its own: both files are seeded as `DropSubfield` and `EntityDropSubfield` (pack format 2.4), the official names | 049, M3 |
| `GadgetController` | `gadgetId` | AstaPS-Resource `Server/GadgetMapping.json` (fan-made, rows as they are: `{"gadgetId", "serverController"}`) | seeded (pack format 2.3); official `server_script`, which no 7.2 excel or config carries; it holds no drop tag, so `ChestDrop` carries the chest tags | 048, 053, M2 |
| `MonsterDropTag` | `dropTag`, `minLevel` | AstaPS `src/main/resources/defaults/data/MonsterDrop.json` (fan-made; `index` written as `dropTag`), the official `findMonsterDropConfig` shape; AstaPS-Resource `MonsterMapping.json` holds no tag | seeded | 049, M3 |
| `QuestAccept` | `subId` | AstaPS-Resource `ExcelBinOutput/QuestExcelConfigData.json` and `BinOutput/Quest/` (fan-made accept conds, begin execs and combs, written by `seed-quest-accept`, which 058's Data section details; quest 0 placeholders left out) | seeded | 058, 059, M5 |
| `DailyTaskPool` | `id` | none: server-only 3.4 `DailyTaskExcelConfigData` columns, `{"id", "weight", "tagVec", "relatedTag", "statisfiedCondComb", "statisfiedCond"}` (`079#daily-commission-pools`) | optional; read (absent is empty, the common pool then draws nothing) | 060 |
| `DailyTaskFinishExec` | `id` | none: server-only 3.4 `DailyTaskExcelConfigData` columns, `{"id", "cycleCount", "finishExec": [{"condType", "condParam", "type", "param"}]}` (`079#daily-commission-pools`); a server-only overlay table, source label `Extracted` | optional; read (absent: no finish actions, no cycle limits) | 060 |
| `Gcg/CardLimit` (a rule 1 table in the `Gcg/` folder) | `cardId` | none: 3.4's server-only `GCGDeckCardExcelConfig::limit`, `{"cardId", "limit"}` (`079#card-game-card-count-limits`); a server-only overlay table, source label `Extracted` | optional; read (absent: no copy limit) | 074 |
| `Gcg/PveRule` (a rule 1 table in the `Gcg/` folder) | `deckId` | none: what a monster deck plans its rounds with, `{"deckId", "elementDice", "anyDice", "unalignedPriority", "energyPriority"}`, each dice entry `{"first", "growth", "growthMax"}` (`079#gcg-pve-intentions`); a server-only overlay table, source label `Extracted` | optional; read (absent: the default rule) | 076 |
| `Gcg/CharacterAi` (a rule 1 table in the `Gcg/` folder) | `characterId` | none: how many skills a monster character may plan per round, `{"characterId", "maxIntentions"}`, 0 for no limit (`079#gcg-pve-intentions`); a server-only overlay table, source label `Extracted` | optional; read (absent: 2) | 076 |
| `Gcg/PveIntention` | `gameId`, `round`, `characterIndex` | none: one intention per row, no longer read since the engine plans them (076) | not read | 076 |
| `NewActivityCondExcelConfigData` server columns | `condId` | none: 3.4's server-only cond columns, `{"condId", "defaultState", "isOnlyMeetOnce", "meetExec", "expireExec"}` written onto the client table's rows (`079#activity-schedules-and-conditions`); keeps the official name; a server-only overlay table, source label `Extracted` | optional; read (absent: the `LOGIC_OR` stand-in, no execs) | 017, 062 |
| `CoopPointEnd` | `id` | none: 3.4's server-only `CoopPointExcelConfig` columns, `{"id", "endQuestList", "endMainCoop"}` written onto the client table's point rows (`079#coop-point-ends-and-quest-coop-points`): one row per point 3.4 holds with the same chapter, type, accept quest and post points, a blank column left out; a server-only overlay table, source label `Extracted` | optional; read (`server/coop_point_end.rs`; absent or a point without a row: no ends; a column the excel row carries wins) | 060 |
| `HomeWorldWood` | `woodId` | none: 3.4's server-only `HomeWorldWoodExcelConfig` columns, `{"woodId", "exchangeLimit", "refreshType", "materialList"}` written onto the client table's wood rows (`079#home-wood-exchange-limit`); a server-only overlay table, source label `Extracted` | optional; read (absent or a wood without a row: limit 50, weekly; the client's `materialList` wins) | 075 |
| `TeamCounterAvatars` | `counter` | none: 057 builds the lists from the 7.2 client tables (`FeatureTagGroupExcelConfigData` tag 2001, 10 avatars; `HexenzirkelTopicExcelConfigData` `avatarId`, 12) | not an overlay | 057, M4 |
| `ReliquarySubStatWeight` | `affixId` | AstaPS-Resource `ExcelBinOutput/ReliquaryAffixExcelConfigData.json` `weight`, `upgradeWeight` (older client; `id` written as `affixId`) | seeded | 055, M2 |
| `ReliquaryPowerupWeight` | `multiple` | Grasscutter's 90, 9, 1 per hundred (fan-made) | seeded (pack format 2.3) | 055, M4 |
| `ReliquaryMainStatWeight` | `mainPropId` | AstaPS-Resource `ExcelBinOutput/ReliquaryMainPropExcelConfigData.json` `weight` (older client; `id` written as `mainPropId`) | seeded | 055, M2 |
| `MaterialDelete` | `id` | the official 3.4 server's 98 rows (hk4e-sources), `source` `Extracted`; the 7.2 client holds no general rows, so newer materials are server-only data (`079#expiring-material-delete-rows`) or an operator | seeded (pack format 2.13); read (`server/material_delete.rs`) | 055, M4 |
| `ItemLimit` | `itemLimitType`, `itemType`, `indexValue` | the official 3.4 server's 367 `ItemLimitData` rows (hk4e-sources): the item output caps, `indexValue` an item id or, for a weapon or an artifact, its rank; items newer than 3.4 have none (`079#item-output-limits`) | seeded (pack format 2.20); read (`server/item_limit.rs`) | 055, M2 |
| `OutputControlLimit` | `itemLimitType` | the official 3.4 server's 193 `OutputControlLimitData` rows (hk4e-sources), only `refreshType` kept | seeded (pack format 2.20); read (`server/item_limit.rs`) | 055, M2 |
| `WorldSpawns` | `sceneId`, `groupId` | Grasscutter `Spawns.json` (fan-made); `GadgetSpawns.json` left out, its spawns carrying `gatherItemId` and `gadgetState`, which 017's `WorldSpawn` lacks, and no `blockId` | seeded (pack format 2.5, 3,194 entries); read only behind 049's switch, off by default; an entry may carry `refreshId` (046's refresh policy), which the seed lacks, so seeded kills never come back | 046, 049 |
| `GachaBanner`, `GachaPool`, `GachaProbRule`, `GachaTokenDrop` | `scheduleId`; `poolId` and `itemId`; `id`; `id` | none; Grasscutter's hand-authored banner file is the nearest | blocked, seedable; rows carry no window, banner windows are operator calendar entries (063, 036) | 063 |
| `ShopStock` | `shopId` | only for shops absent from `ShopGoodsExcelConfigData` | not needed yet | 064 |
| `ActivitySchedule` | `scheduleId` | none: official schedule windows, `{"scheduleId", "activityId", "beginTime", "endTime"}` (`079#activity-schedules-and-conditions`) | seeded empty (pack format 2.17); read by multi as pack calendar entries (036) | 062, 036 |
| `OpActivitySchedule` | `scheduleId` | none: official op activity windows, `{"scheduleId", "activityId", "beginTime", "endTime"}` (`079#sign-in-bonus-and-op-activity-schedules`) | seeded empty (pack format 2.18); read by the game (062 "Operation activities") | 062 |
| `SignInSchedule` | `scheduleId` | none: official sign-in windows, `{"scheduleId", "configId", "beginTime", "endTime"}` (`079#sign-in-bonus-and-op-activity-schedules`) | seeded empty (pack format 2.18); read by the game (062 "Operation activities") | 062 |
| `H5ActivitySchedule` | `scheduleId` | none: official web event schedules, `{"scheduleId", "activityId", "beginTime", "endTime"}` with optional `"contentCloseTime"` (absent: the end), `"prefabPath"`, `"urlCn"`, `"urlOs"`, `"isEntranceOpen"` (`079#web-event-schedules`) | optional; read by the game (062 "Web events"), absent: no web event opens | 062 |
| `RedPointConfig` | `id` | none: official ops red points, `{"id", "triggerTime", "expireTime"}` with optional `"redPointType"`, `"contentId"`, `"playerLevel"`, `"isDailyRefresh"`, `"dailyRefreshSecond"` (`079#ops-red-points`) | optional; read by the game (062 "Web events"), absent: no red point changes | 062 |
| `BonusActivitySchedule` | `bonusActivityId` | none: bonus activity windows, `{"bonusActivityId", "beginTime", "endTime"}`, the id a `BonusActivityExcelConfigData` row's (`079#sign-in-bonus-and-op-activity-schedules`); official 3.4 gives bonus activities no window, so a row bounds the span its activity is listed in | optional; read by the game only with `[game.activity] bonus_activity_windows`, off by default (062 "Operation activities"); checked as `OpActivitySchedule`, less the overlap check; a window ending at its begin loads as empty, and a row whose id has no excel row (the stripped 7.2 table) is dropped with a warning | 062 |
| `TowerScheduleOverride` | `id` | operator-written, optional | optional | 070 |
| `RoleCombatLevelFight` | `previewId`, `levelType` | none: server-only opponents, `{"previewId", "levelType", "atOnce", "timeLimit", "killTime", "waves": [[{"monsterId", "pos", "yaw", "affixIds", "poseId", "titleId", "specialNameId"}]], "source"}` (`079#imaginarium-theater-acts-and-scenes`) | optional; read (absent or misshapen: the Theater stays closed) | 082 |
| `RoleCombatRound` | `difficultyId`, `round` (0 for an arcana act), `tarot` | none: server-only stages, `{"difficultyId", "round", "tarot", "sceneId", "dungeonId", "groupId", "affixIds", "source"}` (`079#imaginarium-theater-acts-and-scenes`) | optional; read (absent: no act is entered) | 082 |
| `LeyLineFight` | `scheduleId`, `difficultyId`, `levelConfigId` | none: server-only fights, `{"scheduleId", "difficultyId", "levelId", "levelConfigId", "sceneId", "dungeonId", "monsters": [{"round", "wave", "groupId", "configId", "monsterId", "level", "affixIds"}], "challenges": [{"round", "challengeId", "groupId", "paramIds"}], "galleryIds"}`, `dungeonId` optional, `round` the team (1 the first, optional, 0 when absent) (`079#stygian-onslaught-bosses-and-rewards`) | optional; read (absent: the confirm enters the difficulty row's dungeon, else the season's first) | 083 |
| `LeyLinePopularAvatar` | `scheduleId` | none: the official popular-character list per season, `{"scheduleId", "avatarIds"}` (`079#stygian-onslaught-bosses-and-rewards`) | optional; read (absent: the list is sent empty) | 083 |
| `LeyLineReliquaryDrop` | `reliquaryId`, `costType` | none: server-only artifact claims, `{"reliquaryId", "dungeonId", "costType", "claims", "items": [{"itemId", "count", "weight"}]}`, `costType` the 7.2 resin cost type's wire value (`079#stygian-onslaught-bosses-and-rewards`) | optional; loaded, not read (the claim is not built) | 083 |
| `DailyAttendanceConfig` | none: one object, not rows, an exception to rule 2 (human) | none: hand-authored; the built-in defaults are guesses (`079#encounter-point-amounts`) | optional; an absent file or key keeps its default | 017, 060 |
| `GroupLinksBundleDefault` | `bundleId` | the official 3.4 bundle table's `isDefaultActivate` for the 209 bundles it shares with 7.2, `{"bundleId", "isDefaultActivate"}` (153 `true`, 56 `false`); the 355 post-3.4 bundles have none (`079#group-link-bundle-server-fields`) | seeded (pack format 2.21); read (`server/group_link_default.rs`, absent: every bundle starts deactivated) | 017, 069 |
| `BattlePassRewardPlan` | `scheduleId` | none: hand-authored (`079#battle-pass-reward-plans`) | optional | 017, 064 |
| `ConfigDeathZone` | `id` | none: hand-authored in official `death_zone/ConfigDeathZone.json` shape (`079#death-zone-and-regional-play-configs`); keeps the official name | optional | 017, 053, 069 |
| `HomeworldGroup/` (rule 6 shape, one level) | file name, the furniture row's `jsonName` | none: official `ConfigHomeworldGroup` per group furniture (`079#home-furniture-group-configs`); config, not script-like content, an exception to rule 6 | optional; a piece without a file has no group config | 017, 052 |
| `HomeworldSceneAutoGen/` (rule 6 shape, one level) | file name, the file's `sceneId` | none: official `ConfigHomeSceneAutoGen` per home scene (`079#home-block-auto-gen-configs`); config, not script-like content, an exception to rule 6 | optional; a scene without a file keeps its stored poses | 017, 052 |
| `NewActivityExec` | `activityId`, `openDay`, `type`, `param` (a whole repeated row is refused) | none: official `NewActivityExec` with its activity day (`079#fleur-fair-dungeon-params-and-section-execs`); keeps the official name | optional | 017, 062 |
| `NewActivityItemLimit` | `activityType` | the official 3.4 server's 89 `NewActivityItemLimitData` rows (hk4e-sources; once seeded its `overlay/README.md` provenance line names that dump), `{"activityType", "rewardItemLimitType", "dropItemLimitType", "avatarLimitType"}`, the type written by its excel name, the limit types as 3.4 codes, an empty column left out (`079#activity-schedules-and-conditions`) | seeded (pack format 2.23, 89 rows); read (`server/activity_item_limit.rs`, absent: every activity reward uncapped) | 055, 062 |
| `FleurFairDungeonExcelConfigData` server columns | `id` | none: `galleryWeights` and `abilityGroups` on the client table's rows (`079#fleur-fair-dungeon-params-and-section-execs`), not a `Server/` table | optional; rows without them load with them empty | 017, 051 |
| `Gcg/Skill/` (rule 6) | file name | authored from `gcg-text` output | blocked: authored | 076 |
| `GroupQuestVarWriter` | `groupId`, several rows per group in file order | none: a server resource holding group var writes, `{"groupId", "event", "configId", "param", "varId", "op", "value"}`, `event` one of `gadget_state`, `monster_die`, `gadget_die`, `monster_live`, `gadget_create`, `group_load`, `op` `set` or `add` (080 Design, "Group var writers"; `079#server-group-block-and-scene-lua`) | optional; read (absent: no group writes a global var) | 017, 080 |
| `LevelBank` | `id` | none: inferred from the abilities that fill and spend each bank (100, "Assumptions"), `{"id", "bankId", "stuff", "max", "values": [..], "ability", "emptiedBy": [..]}` | optional; read (`server/world/level_bank.rs`, absent: picked stuff does nothing) | 100 |
| `ArcLight` | `groupId`, `configId` | none: the arc light curves of the client's level data that name a gadget at their start and don't open by themselves (100), `{"id", "sceneId", "groupId", "configId"}`, `id` the curve's | optional; read (`server/world/arc_light.rs`, absent: the client offers no flight but on the lights its own data opens) | 100 |
| `MaglevLine` | `sceneId`, `id` | none: the maglev curves of the client's level data, each open (100), `{"id", "sceneId"}`, `id` the curve's | optional; read (`server/world/maglev_line.rs`, absent: the client offers no ride but on the lines its own data opens) | 100 |
| `SceneAbilityGroup` | none: several rows per `sceneId` | none: the ability groups a scene without world areas lends (045 "Scene ability groups"), `{"sceneId", "teamAbilityGroupList", "avatarAbilityGroupList", "outline": {"bottom", "top", "points": [{"x", "y"}]}}`, either list and the outline optional; no outline is the whole scene (`079#world-area-ability-groups`) | optional; read (`server/world/scene_ability_group.rs`, absent: only world areas lend groups; a row naming no group, a blank name or an outline under three points or with `bottom` above `top` fails the load) | 045 |
| `TeamAbilityZone` | none: several rows per `abilityName` and `sceneId` | none: zones holding a team ability by position (an agent assumption, 045 "Team ability zones"), `{"abilityName", "sceneId", "bottom", "top", "points": [{"x", "y"}]}`, an outline on x and z (`y` the world's z) between `bottom` and `top` (`079#snezhnaya-frigid`) | optional; read (`server/team_ability_zone.rs`, absent: no zone holds anything; a blank name or a `bottom` above `top` fails the load) | 045 |
| `ViewpointOneoff` | `groupId`, `configId` | generated from the pack's own `ExcelBinOutput/ViewCodexExcelConfigData.json` and group scripts (below); not official: a deviation the human chose (048 "Viewpoints") | optional; generated since pack format 2.16, 73 rows on the 7.2.0 pack | 017, 046, 048 |

`ViewpointOneoff` is a plain rule 1 table, `Server/ViewpointOneoff.json`, one row per viewpoint
gadget: `[{"configId": 728001, "groupId": 133403728}]`. Rule 6's directory form is for
script-like content only, and this is rows keyed like `ChestDropFix`, so the single file is the
allowed form. The build generates it rather than hand-writing it: for each
`ViewCodexExcelConfigData` row, read `Scripts/Scene/<sceneId>/scene<sceneId>_group<groupId>.lua`;
keep the row when a block of that scene lists the group, the script has a gadget with that
`config_id`, and that gadget does not carry `isOneoff = true`; write `{groupId, configId}` sorted
by `groupId` then `configId`. On the 7.2.0 pack that is 73 rows (of 279 rows, 156 have their
script and config, 83 of those are one-off, and 3 more groups no block lists). The generator
belongs to the pack repository's build tool, which this workspace does not hold.

`DropTable` row shape, matching the seed so it imports without renaming, plus the official
player level bounds `minLevel` and `maxLevel`, which the seed lacks and which default to 0
(unbounded):

```json
{ "id": 1000000, "randomType": 1, "dropLevel": 0, "nodeType": 1, "fallToGround": true,
  "sourceType": 22, "everydayLimit": 0, "historyLimit": 0, "activityLimit": 0,
  "minLevel": 0, "maxLevel": 0,
  "dropVec": [ { "itemId": 100301, "countRange": "1", "weight": 10000 } ] }
```

`countRange` is `"a"`, `"a;b"` or a decimal such as `"1.4"`, with the meaning 017's `drop::roll`
gives it.

`ChestDrop` is official `ChestDropExcelConfig` (`drop_tag`, `min_level`, `drop_id`,
`drop_count`): `{ "dropTag": "解谜低级蒙德", "minLevel": 21, "dropId": 52010400, "dropCount": 1,
"sourceType": 19 }`. The build keys it by `dropTag` and `minLevel` together. Its seed is AstaPS
`data/ChestDrop.json`, keyed by tag (its `index`) and `minLevel`, since AstaPS-Resource's
`GadgetMapping.json` carries no tags; it stays until a newer 7.x tag table turns up (human), and
none of the sources checked has one. A drop row whose `dropVec` is empty is filled from another
source when one holds a real row for its id (human); the rest stay empty, row `1000100` (the
`chest_drop_id` of 479 chests in 346 of the 7.1-era scripts, 25 of them in `garbages` blocks that
never spawn) among them, since official opens a truly empty row empty, and `overlay/README.md`
lists them as known stubs.

Gacha banner windows and battle pass seasons have no overlay columns or table: their windows exist
only as operator entries in multi's calendar (063, 064, 036), since no data carries them.
`ActivitySchedule` is the only pack calendar source; `SignInSchedule` and `OpActivitySchedule`
are read by the game, not the calendar.

`MaterialDelete` rows carry the 3.4 columns, `{"id": 101001, "expireType": "CountDown",
"expireTimeParam": ["604800"], "returnItemMap": {"202": 1.5}, "roundType": "ROUND_TYPE_FLOOR"}`:
`expireType` is `CountDown` (seconds), `DelayWeekCountDown` (weeks 1 to 54, then seconds) or
`DateTime` (`YYYY-MM-DD HH:MM:SS`, server local time); `returnItemMap` maps an item id to its
per unit ratio and `roundType` defaults to floor; an optional `"source"` (`"Extracted"`,
`"Curated"`) is for curators. 017 reads them into `ItemTables::material_deletes` and fails the
load on a row official `checkMaterialDeleteExcelConfig` refuses.

`DailyAttendanceConfig` is one object of the encounter point amounts 060 reads, every key
optional: `dailyMaxPoint` (1600; the 7.2 client splits it evenly into the stages, so it also sets
one stage's points), `commonChestPoint` and `exquisiteChestPoint` (100, a quarter stage),
`preciousChestPoint` and `luxuriousChestPoint` (200, half a stage), `questPoint` (200) and
`resinPerStage` (30, so 120 resin moves a full day out of the long-term store):
`{ "dailyMaxPoint": 1600, "resinPerStage": 30 }`.

`GachaProbRule` carries an optional `radiance` object, present only on the character event
banners' rules: `{ "chanceByStreak": [<u32 per ten thousand>, ...], "source": "Recovered" }`, the
Capturing Radiance rule 063 defines.

Group scripts spawn the open world's monsters. `WorldSpawns` keeps Grasscutter's `Spawns.json`
shape so the seed imports without renaming: per entry `sceneId`, `groupId`, `blockId`, `pos`
and `spawns` of `{ monsterId or gadgetId, configId, level, poseId, pos, rot }`. It only fills
blocks whose script is missing from the pack: with 049's switch on (off by default), 046 loads
each entry as a script-less `GroupOrigin::Overlay` group.

### Licensing and distribution

The tool, the specification and the name maps are AGPL-3.0-only (human), the licence of Open
Shen and Open-Shen-Protocol, in the pack repository's `LICENSE`. So is the `Server/` overlay's
own authored content (human: "overlay AGPL-3.0"). Values it takes from client data stay outside
that licence like the rest of the game data, and values seeded from an upstream project keep that
project's notice (AstaPS-Resource is MIT and requires its copyright notice; AstaPS is GPL-3.0).
A seeded table records its source and keeps that notice in `overlay/README.md`. The README,
`overlay/README.md` and SPEC.md's `Server/` rules 5 and 7 say so. The game data is not Open Shen's and carries
no licence: no raw dump and no built pack is committed, `sources/<version>.toml` names where each
raw input comes from, and the README says the data belongs to its owner and is outside the
repository's licence. Built packs are published (human: "Publish built packs"): each
`packs/<version>/` build is attached to a tagged release of the pack repository rather than
committed, which keeps the repository small (agent); the release asset is the `--zip` archive,
which the server reads as it is (016). The server itself never ships data:
`resources.path` points at a published pack or one the operator built.

## Persistence

None.

## Events and intents

None.

## Packets

None.

## Data

Produces every table 017 lists. Known gaps for 7.2, recorded in `report.json` and never filled by
invention: no 7.2 Lua (7.1-era scripts used, with 189 stub common modules), obfuscated excel and
binout keys without a map entry, excel hashes with no file in the dump, scene point arrays only
for the scenes the 7.1-era scripts have, no gacha or schedule source.

## Tests

In the pack repository, as unit tests of the tool, on small hand-written inputs:

- `split_tables_merge_in_suffix_order`
- `excel_name_maps_rename_keys_at_every_depth`
- `binout_name_maps_rename_keys_of_the_mapped_files_only`
- `a_name_map_collision_fails_the_build_naming_table_and_key`
- `digit_string_hashes_become_numbers`
- `output_is_byte_identical_across_two_builds_of_the_same_input`
- `hash_named_files_are_indexed_by_their_stem`
- `path_hash_matches_the_hashes_the_7_2_client_references`
- `a_named_file_is_indexed_by_the_hash_of_its_path`
- `a_digit_stem_that_fits_in_u32_is_a_real_name`
- `a_name_map_entry_whose_path_does_not_hash_to_its_key_fails_the_build`
- `a_name_map_entry_for_a_file_the_dump_lacks_is_still_checked`
- `a_hex_placeholder_name_is_written_but_left_out_of_the_index`
- `a_hex_placeholder_is_renamed_by_the_name_map_entry_whose_hash_carries_its_digits`
- `a_hex_placeholder_is_not_renamed_by_a_name_map_entry_in_another_folder`
- `a_hex_placeholder_whose_digits_two_name_map_entries_carry_fails_the_build`
- `a_referenced_unknown_file_is_copied_under_binout_unknown_and_indexed_by_its_stem`
- `an_unknown_file_whose_hash_an_allow_listed_file_holds_is_not_copied`
- `a_hash_with_no_file_stays_unresolved_with_no_convention_stand_in`
- `every_followed_avatar_field_copies_the_unknown_file_it_names`
- `a_copied_unknown_file_takes_the_key_maps_of_the_folder_its_field_implies`
- `an_unknown_file_referenced_from_two_folders_fails_the_build`
- `a_symbolic_link_in_unknown_fails_the_build`
- `a_hash_named_main_quest_file_is_written_under_its_inner_id`
- `a_hash_named_quest_file_beside_the_id_named_file_of_its_quest_fails_the_build`
- `a_hash_named_quest_file_whose_id_does_not_hash_to_its_stem_fails_the_build`
- `a_script_that_does_not_compile_is_excluded_and_reported`
- `crlf_and_bom_are_normalised_in_scripts`
- `scene_point_arrays_are_written_under_binout_with_keys_sorted`
- `version_overlay_rows_replace_common_rows_with_the_same_key`
- `a_failed_step_leaves_the_previous_output_untouched`
- `validate_fails_on_a_pack_the_server_reader_rejects`
- `validate_strict_fails_on_a_drop_table_cycle`
- `validate_fails_on_a_script_that_does_not_compile`
- `a_type_entry_renames_only_the_type_values_it_names`
- `world_spawn_rows_are_keyed_by_scene_and_group`
- `directory_overlay_files_replace_common_files_by_name`
- `names_are_read_from_both_text_map_sets`
- `a_monster_name_comes_through_its_describe_row`
- `an_unresolved_name_is_left_out_and_counted`
- `validate_reports_a_bare_watcher_id_shared_by_two_client_mode_rows_of_different_kinds`
- `validate_ignores_a_watcher_id_shared_with_a_server_mode_row`

The in-game check lives in `docs/CATALOGUE.md` (14.16) under PLT-176: a pack built from
animegamedata2 and AstaPS-Resource loads, and the Mondstadt statue and its waypoint work.

## References

- animegamedata2: `ExcelBinOutput/` (split `TalkExcelConfigData_0.json`, `_1.json`; obfuscated
  keys), `BinOutput/Monster/` (606 hash-named files), `BinOutput/Scene/Point/`.
- AstaPS-Resource: `README.md` (layout under `resources/`), `Server/` (drop seeds, monster
  mapping), `Scripts/` (decompiled Lua, CRLF files, stub common modules),
  `Scripts/Scene/<N>/scene<N>_point_array.json` (the scene point arrays),
  `docs/runtime-7.2-update.md`, `docs/runtime-7.2-manifest.json` (a manifest and validation file
  per update, the idea `report.json` follows).
- hk4e-sources: `hk4e_data/src/json_config_mgr.cpp` (`loadSceneRoute`: point array files per
  scene; `findScenePointArray`, `findScenePointArrayConfig`).
- Genshin-Reverse: `genshinre/assetindex.py` (path hash lookups in the client asset index),
  `docs/methods/binconfig-extraction-validation.md` (evidence standard for name map entries).
- Grasscutter: `src/main/resources/defaults/data/` (hand-authored server data: banners, shop,
  drops, spawns).
- AstaPS: `src/main/java/emu/grasscutter/data/ResourceLoader.java` (files a 7.2 server reads).
- Starlight: `Game/Starlight.Game.Resources/DataLoader.cs` and `GameData.cs`
  (config conventions by `iconName` and `<name>_<id>`), `Game/Starlight.Game.Ability/Handlers/
  Actions/` (7.0 obfuscated fallback names).

## Tasks

- [x] Create the repository with README, LICENSE, SPEC.md for format 1.
- [x] Tool skeleton and `schema` command (useful on raw dumps on day one).
- [x] Excel step with merge, rename, normalisation; tests first.
- [x] BinOutput step and `Index/PathHash.json`; tests first.
- [x] `Index/Names/` from both text map sets, the six kinds in the name index table; tests first
  (034 reads it through 017).
- [x] Scripts step with compile check, and the scene point arrays written to
  `BinOutput/Scene/PointArray/` (041 reads them through 017); tests first.
- [x] Overlay merge, including rule 6 directories; seed `VisionLevel`, `DropTable`,
  `DropSubTable`, `DropMaterial`, `MonsterDrop`, `GadgetDropTag`, `MonsterDropTag`,
  `QuestAccept` and `WorldSpawns` (Grasscutter's `Spawns.json` shape) with provenance in
  `overlay/README.md`.
- [x] Design the extraction of card-game-only text map strings from the 7.2 rows (Design, "Card
  game text"), then `gcg-text` and its tests, a Bun script in Open Shen that also reads the wiki
  and its cache (human, 2026-11-28). Its output is written where `--out` says, never committed.
- [x] Real path hashes in `Index/PathHash.json`: the client's path hash function, proven on the
  7.2 dump, with the conventions kept as the marked fallback; tests first.
- [x] Licensing as the human answered: AGPL-3.0 for the tool, no game data committed, the data's
  provenance and ownership stated in the README.
- [ ] At the build stage, obtain the maintainer-supplied map data set into the workspace and
  record in this plan which overlay tables it seeds.
- [x] `validate` against `open-shen-resources` at a pinned revision, with the client-mode
  watcher id report through `open-shen-player-watcher`, behind the `validate` feature. Repin it
  to an Open Shen `main` commit once the Open Shen branch merges.
- [ ] `validate`'s CI job, once the pack repository and the pinned Open Shen revision are
  published.
- [ ] Build `packs/7.2.0` and run 016's `the_real_pack_loads_without_errors` against it; attach
  it to a release. Built and passing on the live pack (Progress, 11-27 12:24); the release waits
  for the end of the project, with the CI job above.
- [x] `build --zip <file>` (step 8), documented in SPEC.md and the README; tests first. Build
  `packs/7.2.0.zip` beside the directory pack.
- [x] Format 2 (human answer): copy the referenced `_unknown/` files to `BinOutput/_unknown/`,
  drop the convention fallbacks, `FORMAT = 2`, SPEC.md and the README; tests first. Rebuild
  `packs/7.2.0` and its zip, and run 016's `the_real_pack_loads_without_errors` on both.
- [x] Placeholder names (human: "Recover names"): rename each 8-hex placeholder through the
  `names/paths.json` entry whose hash carries its digits; tests first. Name all 26 7.2 files with
  their evidence in `names/SOURCES.md`, rebuild `packs/7.2.0` and its zip.
- [x] Overlay licence (human: "overlay AGPL-3.0") in the README, `overlay/README.md` and SPEC.md.
- [x] Name the obfuscated `RandomQuestEntranceExcelConfigData.filterList` keys in
  `names/excel/` (058 skips filtered entrances until then).
- [x] Seed `ReliquaryMainStatWeight` and `ReliquarySubStatWeight` (055, M2) from AstaPS-Resource,
  keyed by `mainPropId` and `affixId` in the build; tests first. Rebuild `packs/7.2.0` and its zip.
- [x] Seed `TeamCounterAvatars` (057) and `ReliquaryPowerupWeight` (055). `TeamCounterAvatars` needs
  no overlay: 057 builds it from the 7.2 client tables.
- [x] `MaterialDelete` (055) and `GachaProbRule`'s `radiance` (063): take the recovered rows from
  their plans. `MaterialDelete` carries the official 3.4 server's rows, labelled `Extracted`, the
  reader's label for server rows (`Recovered` is no `OverlaySource`); rows for newer materials
  stay server data, `079#expiring-material-delete-rows`. `radiance` (`Recovered`) was seeded on
  the character event rule with 063.
- [x] M3: the 7.2 binout rename table for `ConfigGlobalCombat` (`defaultTeamAbilities`,
  `nonHumanoidMoveAbilities`) and the HP debt keys of `Ability` (and its heal tag `$type`) in
  `names/binout/7.2.0/`, from evidence. Merge order: the pack branch
  `feat/pack-located-names-and-validate` is merged into the pack repository's `main` and
  `packs/7.2.0` rebuilt from it before Open Shen's `feat/resources-located-pack-names` merges,
  which reads those lists by name only (017).
- [x] Generate `Server/ViewpointOneoff.json` in the build (048's every-viewpoint-one-off
  decision; the rule is under the overlay table) and list it in `overlay/README.md`; Open Shen's
  reader is built (017).
- [ ] `names/SOURCES.md`, then the entries server plans have asked for, each with its evidence:
  every row of "Entries server plans need", the `MaterialExcelConfigData` expiry fields (055), the
  picture unlock fields (054), the revive HP constant and the persistent-dungeon field (050), the
  special proud skill field and the hash-named `Talent` files (056), the
  `NewActivityCondExcelConfigData` cond `param` (062) and the battle pass caps and reward lists
  (064). The located ones are added (Progress 11-26-2026 16:24); the rest wait on the 7.2 client.

## Open questions

- Answered (human, 2026-11-28: "Confirm all three (recommended)"): `resolvedHashes` counts, per
  followed field, the rows resolved by each index `source`. Is that the count meant? Yes, as
  built.
- Answered (human, 2026-11-28, the same answer): `namesUnresolved` is now counted per language,
  `{ "<LANG>": { "<KIND>": n } }`, since each `Names/<LANG>.json` leaves different rows out; the
  example above shows one map. Is per language the intended shape? Yes, as built.
- Settled, and confirmed by the same answer: overlay tables are all keyed by `id` until 017's `server/` row structs exist; the tool
  has no per-table key list, so `VisionLevel` (key `level`) fails the build until then. Is that
  the intended stand-in? The row structs exist and the build now keys each table by its row's
  key fields (SPEC.md rule 3), so no stand-in remains.
- Answered (human, in 048: "a pack overlay Server/ChestDropFix.json keyed (scene, group,
  config_id) -> chest_drop_id or drop_tag, read by the loader over the script's fields"):
  `Scripts/` is copied from the 7.1-era scripts with no script overlay, so a fix to a group script
  (the 3,674 bare chests in `docs/data/chest-drops.md` need a `drop_tag` or
  `chest_drop_id`) is lost on the next build. Should the build gain a script overlay, or should
  such fixes live in a `Server/` table keyed by scene, group and config id? The `Server/` table:
  `ChestDropFix`.
- Open: the maintainer-supplied map data set (PLT-180) has not been supplied. Where does it come
  from, and which overlay tables does it seed? Nothing is built for it until it is supplied: the
  tables it seeds are decided when it is obtained (Design, "Version folders"), so Open Shen has no
  reader or test to write ahead of it.

## Progress

- [11-16-2026] (08:14:22) M1 slice built in `Open-Shen-Resources`, a local repository with no
  remote yet: README, AGPL-3.0 LICENSE (the same as Open-Shen-Protocol), SPEC.md for format 1.1,
  `open-shen-pack build` (excel, binout, path index, name index, scripts and point arrays,
  overlay merge with directory overlays, `<out>.partial` swap) and `schema`, `sources/7.2.0.toml`,
  `names/excel/OverflowTransformExcelConfigData.json` with `names/SOURCES.md`. 18 of the 24 listed
  tests plus 11 more; tool gate passes. The first 7.2.0 pack (927 MB, about 30 s to build, byte
  identical on rebuild apart from `built_at`) passes `the_real_pack_loads_without_errors`, which
  loads it in 0.36 s in release. Report: 4 scripts excluded (2 in scene 20136,
  `Gadget/TestGravity.lua`, `Scene/3/scene3_block901102.lua`), 189 stubs, 86 scenes and 1,550
  point arrays, 1,358 monster rows resolving by neither hash nor convention, and rows sharing a
  `combatConfigHash` with different convention files (16 monster, 10 avatar), where the lowest id
  wins. Not built: `validate` (the git revision dependency on Open Shen has no remote to pin, and
  061 is not on main), `gcg-text` (undesigned), the overlay seeds (their consumers are M2 and
  later, and `VisionLevel`'s row shape is undesigned), value-only `$type` entries (their name map
  form is undesigned), the release, the map data set.
- [11-16-2026] (08:33:06) Review fixes in `Open-Shen-Resources`: a row whose hash another row
  resolved by convention now counts as resolved, a hash whose rows' conventions disagree is left
  unresolved instead of the lowest id winning (open question), `resolvedHashes` counts rows per
  source and convention, `namesUnresolved` is per language, floats keep the dump's exact value
  (`float_roundtrip`), a name id outside `u32` and two binout files with one hash stem fail the
  build, directory overlays must be `<Area>/<Kind>/<name>.json` objects, unknown or repeated flags
  are refused, and an interrupted swap no longer loses the last pack. The rebuilt pack supersedes
  the figures above: 1,136 monster and 15 avatar rows unresolved; 1,335 monster rows resolve by
  file name and 1,047 by `ConfigMonster_<monsterName>.json`, none by `_<id>`; English leaves out
  312 items, 1,647 monsters and 1,882 main quests. 18 of the 24 listed tests plus 21 more; tool
  gate passes; `the_real_pack_loads_without_errors` passes on the rebuilt pack (0.33 s).
- [11-16-2026] (08:45:00) Critique fixes in `Open-Shen-Resources`: `pack.toml` is written through
  the `toml` serializer, a symbolic link in any input tree and a `Scripts/` file that is neither Lua
  nor JSON fail the build, and the overlay merge keys every table by `id` instead of a key list of
  its own (open question); SPEC.md describes the scene JSON files under `Scripts/Scene/`. The plan
  body now shows `format_minor = 1`, the built `report.json` shape and the rebuilt counts. 18 of the
  24 listed tests plus 25 more; tool gate passes. The rebuilt pack passes
  `the_real_pack_loads_without_errors` (0.32 s), which covers the excel tables, scene points and the
  name index only: no reader loads `Index/PathHash.json`, `BinOutput/Scene/PointArray/`,
  `Scripts/` or `Server/` from a real pack until `validate` and 017's slots for them exist.
- [11-16-2026] (12:53:30) Human answers applied in `Open-Shen-Resources`: `Index/PathHash.json`
  now holds the client's own path hashes (MD5-based, proven on 2,150 monster, 154 avatar and
  9,222 NPC excel hashes and on the 126 hash-named quest files), with the `path` source and the
  conventions kept as the marked fallback; a `names/paths.json` entry must hash back to its key;
  an all-digit stem that fits in `u32` is a real name. Format 1.2 (`format_minor = 2`). SPEC.md
  states that a new name-index kind is a minor bump and that an ambiguous name lookup lists every
  fitting name. The README licenses the tool, the specification and the name maps under the
  AGPL-3.0 and says no game data or built pack is committed, where the inputs come from and that
  the data is its owner's, outside that licence; `git ls-files` holds no game data. 4 new tool
  tests, 47 in all; tool gate passes. The rebuilt 7.2.0 pack indexes 11,754 hashes by path, 1,055
  by file name and 9 by convention; 19 monster rows stay unresolved (open question), and
  `the_real_pack_loads_without_errors` passes on it (0.38 s). The client's hash routine was not
  located in the 7.2 binary itself (eight MD5 routines, no symbols), so the 512-byte padding case
  rests on the reference formula; no 7.2 path reaches it.
- [11-16-2026] (13:07:59) Review fixes in `Open-Shen-Resources`: every `names/paths.json` entry is
  checked against its key up front, including entries whose file the dump lacks; the 26 files the
  dump named by 8 hex digits leave the index for `report.json`'s `unindexedBinout` instead of
  getting a made-up `path` hash; SPEC.md's 1.2 row lists every index change and says a reader
  keeps an entry whose `source` it does not know; the path hash comments match the code. 2 new
  tool tests, 49 in all; tool gate passes. The rebuilt 7.2.0 pack indexes 11,728 hashes by path,
  1,055 by file name and 9 by convention, and `the_real_pack_loads_without_errors` passes on it
  (0.33 s). Left open: whether 1.2 is a `format` bump, the placeholder files' names, and the
  convention stand-ins whose own file sits in `_unknown/`.
- [11-16-2026] (13:14:23) Cross-branch review: the plan records the human's answer that the
  converted pack format stays and how it differs from the community layout, that the 8-hex
  placeholder rule wins over the `u32` one, and that `LevelDesign/` would trip the one-hash rule.
  SPEC.md states the placeholder precedence. No tool code changed; the convention stand-ins and
  the 1.2 format question stay open.
- [11-16-2026] (13:50:12) `build --zip <file>` in the pack repository: the staged pack is
  zipped under one folder named like `--out`'s, sorted, Deflate, fixed 1980-01-01 times and mode
  `0644`, into `<file>.partial`, renamed after the directory swap. SPEC.md describes the zip form
  and what the reader refuses; the README shows the flag. 3 new tool tests (contents, byte
  identical rebuild, failed build keeps the last zip), seen failing first; 52 in all, tool gate
  passes. `packs/7.2.0.zip` (105 MB, 60,932 files) was built from the same inputs into a scratch
  `--out`, whose files match `packs/7.2.0/` apart from `built_at`, and passes 016's
  `the_real_pack_loads_without_errors`.
- [11-16-2026] (14:06:23) Review fixes in the pack repository: a failed directory swap now
  removes `<file>.partial` as a failed write does; SPEC.md lists the summed size cap and says an
  unsupported compression method fails on read, not at open. 52 tool tests, tool gate passes.
- [11-17-2026] (16:13:46) Format 2 in `Open-Shen-Resources` (human: copy the referenced `_unknown/` files into
  the pack under `BinOutput/_unknown/`, drop the convention fallbacks, raise the reader pin).
  The build copies each `_unknown/` file a monster or avatar `combatConfigHash` names, when no
  allow-listed file holds that hash, and indexes it `file_name`; the `convention` source, its
  `monster_name*` and `avatar_icon_name` counts and the three convention tests are gone, and
  `pack.toml` says `format = 2`, `format_minor = 0`. SPEC.md describes format 2. 3 new tool tests,
  2 of them seen failing first (the third guards the copy against a hash an allow-listed file
  holds, which could not fail before the copy existed); 52 in all, tool gate passes. The rebuilt
  7.2.0 pack and zip differ from the format 1.2 build only by 23 `BinOutput/_unknown/` files,
  `Index/PathHash.json` (1,078 `file_name` and 11,728 `path` entries), `pack.toml` and
  `report.json`, whose `unresolvedHashes` is now empty: all 37 rows that had a stand-in or nothing
  resolve to their own file. Both forms pass 016's `the_real_pack_loads_without_errors`. Open
  questions on the `_unknown/` files and on making 1.2 a `format` bump are settled by the answer,
  and the one on counting kinds per convention went with the conventions.
- [11-17-2026] (19:58:00) Review fixes in `Open-Shen-Resources`, still format 2.0 (no format 2
  pack or reader was released). Every excel field that names a binout file the pack holds is
  followed, not only `combatConfigHash`: the avatar `manekinJsonConfigHash`, `KADLDGKLEPC` and
  `ICPNLLMONLJ` too, each counted in `resolvedHashes`/`unresolvedHashes`, and a copied
  `_unknown/` file takes the key maps of its field's folder. The 126 hash-named main quest files
  are written as `Quest/<id>.json` (human: "Pack tool renames them to <id>.json"), indexed `path`.
  `_unknown/` goes through the shared walk, so a symbolic link there fails the build. SPEC.md
  says what the code does for mapped `_unknown/` files and the 1.0 row; the `resolvedHashes`
  question is back under open questions. 7 new tool tests, 6 seen failing first (the quest
  collision test passed before, on the index's one-hash rule); 59 in all, tool gate passes. The
  rebuilt pack and zip hold 27 `_unknown/` files and no hash-named quest file; the index has
  11,854 `path` and 956 `file_name` entries and `unresolvedHashes` is empty. Both forms pass
  016's `the_real_pack_loads_without_errors`.
- [11-17-2026] (22:01:52) 069 knock-on: the name map entries table lists `APMMIEAGIDA` as
  `tribeId` in the five tribal reputation tables (recovered; values 1 to 6 in each 7.2 table).
- [11-17-2026] (22:09:08) Human answers applied in `Open-Shen-Resources` ("Recover names; overlay
  AGPL-3.0"), still format 2.0 (no format 2 pack or reader was released, and the reader reads no
  renamed file). A placeholder file is renamed by the `names/paths.json` entry whose hash carries
  its 8 hex digits (bits 8 to 39) and indexed `name_map`; one with no entry stays as before. All 26
  7.2 placeholders are named: 22 `GCG/Gcg_DeclaredValueSet/` files by their `name` field, and
  `Monster/` `515be3da` `ConfigAnimal_MantaRay_01`, `5be8f87a` `ConfigAnimal_Aplysia_01`,
  `afdf873a` `ConfigAnimal_Turtle_01` and `84efb9f2`
  `ConfigMonster_Soldier_Male_Standard_Gun_Rifle_Test`, found by hashing candidate names built from
  the 7.2 dump's names, with the evidence in `names/SOURCES.md`. The README, `overlay/README.md`
  and SPEC.md's `Server/` rule 5 license the overlay, seeded tables included, under the AGPL-3.0.
  1 new tool test, seen failing first; 60 in all, tool gate passes. The rebuilt pack and zip
  differ from the last build only by the 26 renamed files (same bytes), `Index/PathHash.json`
  (26 `name_map` entries added: 11,854 `path`, 956 `file_name`, 26 `name_map`), `pack.toml`'s
  `built_at` and `report.json`, whose `unindexedBinout` is now empty. Both forms pass 016's
  `the_real_pack_loads_without_errors`. The two open questions on placeholders and the overlay
  licence are settled by the answer.
- [11-17-2026] (22:33:01) Review fixes in `Open-Shen-Resources`, still format 2.0. A placeholder is
  renamed only by the one `names/paths.json` entry in its own folder whose hash carries its digits;
  an entry elsewhere is ignored and two in its folder fail the build. SPEC.md says the 32 digits are
  a placeholder name's only outside evidence (its 64-bit check is circular) and states the folder
  and uniqueness rule. `names/SOURCES.md` says each placeholder match is 32 bits only, one name
  tried per GCG file, the `Monster/` search's total untracked with one stage alone at about
  3.7e8 names (about 0.34 chance hits), and the Soldier `_Test` name the weakest. The
  licence text in the README, `overlay/README.md` and SPEC.md (rules 5 and new 7) names the
  AGPL-3.0-only for the overlay's own authored content, keeps client data outside it, and keeps
  upstream seeds' notices (AstaPS-Resource MIT, AstaPS GPL-3.0), each seeded table recording its
  source. The 4 hash-named `GCG/Gcg_DeclaredValueSet/` files whose `name` field
  (`Char_Skill_15172` to `15175`) hashes to their stem in all 64 bits are named in
  `names/paths.json`. 2 new tool tests, seen failing first; 62 in all, tool gate passes. The
  rebuilt pack and zip differ from the last build only by those 4 renames (same bytes), their
  index entries (952 `file_name`, 30 `name_map`), `built_at` and `report.json`. Both forms pass
  016's `the_real_pack_loads_without_errors`.
- [11-18-2026] (04:11:55) 017 agent, in `Open-Shen-Resources`: `VisionLevel` is seeded in
  `overlay/common/` with the six `visionOptions` rows of Grasscutter's and AstaPS's
  `ConfigContainer.java` (they agree), its provenance and licence notices in `overlay/README.md`.
  Now that 017's `VisionRow` names its key, the build keys `VisionLevel` rows by `level` and every
  other table by `id`, as SPEC.md rule 3 says; the open question on the `id` stand-in stays open for
  the other tables. 2 tool tests (one replacing the `id`-only one), 63 in all; tool gate passes. The
  7.2.0 pack and zip are rebuilt with `Server/VisionLevel.json`.
- [11-18-2026] (20:36:45) Drop overlays in `Open-Shen-Resources` (branch
  `feat/pack-drop-overlays`, not merged): the build keys `ChestDrop` rows by `dropTag` and
  `minLevel` together (SPEC.md rule 3; 1 new tool test seen failing first, 64 in all, tool gate
  passes). `overlay/common/` seeds `DropTable` (13,823 rows) and `DropSubTable` (1,885) copied
  unchanged from AstaPS-Resource, with its MIT notice in `overlay/README.md`, and `ChestDrop`
  (1,771 rows over 215 tags) from AstaPS `data/ChestDrop.json`, `index` written as `dropTag` and
  the fan-made `type` label left out. Known gaps in `overlay/README.md`: 1,459 drop rows with an
  empty `dropVec`, `1000100` among them, and 625 rows of 25 boss tags naming drop ids the drop
  tables lack, 25 of them with no `dropCount`. `names/excel/AvatarExtraLevelExcelConfigData.json`
  names `DEBJGHMLJKG` `fromLevel` and `IICJAJNFIOC` `toLevel`, evidence in `names/SOURCES.md`.
  The rebuilt 7.2.0 pack and zip carry `Server/DropTable.json`, `Server/DropSubTable.json` and
  `Server/ChestDrop.json` and the renamed level columns; 017's ignored real pack tests pass on
  both. Agent picks, human pending: the AstaPS seed for chest tags, and keeping `1000100` empty.
- [11-18-2026] (21:43:01) From 055 (`feat/player-core-reliquary-furniture-grant`): the server reads
  `Server/ReliquaryMainStatWeight.json` (`[{"mainPropId": 10002, "weight": 1334}]`, key changed
  from `depotId`, agent) and `Server/ReliquarySubStatWeight.json` (`[{"affixId": 101021,
  "weight": 150, "upgradeWeight": 1000}]`), both optional, and needs them at M2, not M4: chests
  that can drop an artifact stay closed without them. AstaPS-Resource at `6cfecfb5` carries a main
  stat `weight` on every row, so `ReliquaryMainStatWeight` can be seeded instead of authored. The
  table above and Tasks still say `depotId`, M4 and authored, for this plan's owner to update.
- [11-18-2026] (22:28:21) Reliquary weights in `Open-Shen-Resources` (branch
  `feat/pack-reliquary-weights` on `feat/pack-drop-overlays`, not merged): the build keys
  `ReliquaryMainStatWeight` by `mainPropId` and `ReliquarySubStatWeight` by `affixId` (SPEC.md
  rule 3; 1 new tool test seen failing first, 65 in all, tool gate passes). `overlay/common/`
  seeds both from AstaPS-Resource at `6cfecfb5`: the `weight` of all 66 rows of
  `ReliquaryMainPropExcelConfigData.json` (16 weigh 0) and the `weight` and `upgradeWeight` of
  all 350 rows of `ReliquaryAffixExcelConfigData.json`, provenance in `overlay/README.md`. Every
  id is in the 7.2.0 excel tables with the same depot and prop type, so none is dropped. The table
  and Tasks above now say M2, seeded and `mainPropId`. The rebuilt 7.2.0 pack and zip carry both
  files, and `report.json` gains only their row counts; 017's ignored real pack tests pass, and
  055's new Mondstadt common chest test passes on both the directory and the zip.
- [11-18-2026] (22:41:49) Review fix: 055's Mondstadt common chest test now walks every `解谜低级蒙德`
  row up to the tag's top `minLevel` (26, drop 52010500, the only band with 3-star artifacts and
  Primogem) instead of stopping at 25. Seen failing on a pack copy with the 3-star sub stat depot
  (301) weighed 0, which the old loop passed; it passes on the 7.2.0 directory and zip.
- [11-18-2026] (22:55:12) Drop fill in `Open-Shen-Resources` (branch `feat/pack-drop-fill` on
  `feat/pack-reliquary-weights`, not merged), as the human answered. Empty rows: of the 1,459 (891
  `DropTable`, 568 `DropSubTable`), 50 `DropTable` rows (`382000000` to `382002400` and
  `383000000` to `383002400` in steps of 100, monster drops of items `100061` and `100064`) are
  filled whole from AstaPS `src/test/resources/native-snapshots/DropTableExcelConfigData.json` at
  `a49f51aa`, a historical snapshot of unverified provenance whose other fields match the seed;
  provenance in `overlay/README.md`. 1,409 stay empty (841 and 568): CustomGCResources' `Server/`
  tables equal the AstaPS-Resource seed row for row, Grasscutter and AGS-GC ship only the older
  per-monster `Drop.json`, and animegamedata2, AnimeGameDataModels, Starlight and hk4e-sources
  hold no drop rows. `1000100` is empty in every source, so of its 388 `chest_drop_id = 1000100`
  entries in 275 scene 3 scripts, 160 are boss or blossom chests, which stay shut, 8 are in
  `garbages` blocks, which never spawn, and 220 are common chests in 107 scripts that open empty.
  Chest tags: AstaPS `data/ChestDrop.json` stays the newest local tag table; Grasscutter's and
  AstaPS's `defaults/data/ChestDrop.json` (1,146 rows) are subsets of it, and no source checked
  has a 7.x table, so nothing is merged. Scene 3 chests name 110 tags (6,829 chests), all 110 in
  `ChestDrop` before and after. The rebuilt 7.2.0 pack and zip carry the 50 filled rows; 017's
  ignored real pack tests (one now pins the 1,409 empty rows and row `382000000`, seen failing on
  the unfilled seed) and 055's Mondstadt chest test pass on both.
- [11-18-2026] (23:07:56) Review fix: the drop fill entry and the `overlay/README.md` provenance
  name the 50 filled ids as their two runs (`382000000` to `382002400`, `383000000` to
  `383002400`, steps of 100), and the `1000100` counts name the `garbages` entries (8 of the 388
  in scene 3, 25 of the 479 in all scenes) that never spawn. Pack README only, no rebuild.
- [11-18-2026] (23:10:54) Review fix: the `overlay/README.md` `DropTable` row now says only the
  common `1000100` chests open with nothing (220 in scene 3) while boss and blossom chests stay
  shut, and the design text and drop fill entry above are rewrapped. Pack README only, no rebuild.
- [11-19-2026] (01:36:40) "Catalogue wins" (human, 2026-11-19): 002's M2 now names a
  `ConfigEnvironmentZone` lookup (zone type 8) from this pack, which 053's
  `CreateMonsterFaceAvatar` reads. Not designed here yet.
- [11-19-2026] (01:01:22) `DropMaterial` seed in `Open-Shen-Resources` (branch
  `feat/pack-drop-material`, merged into its `main`): the build keys the table by `itemId` (SPEC
  rule 3, one overlay test seen failing first), and `overlay/common/DropMaterial.json` holds the
  `autoPick` of every row of AstaPS-Resource `Server/DropMaterialExcelConfigData.json` at
  `6cfecfb5` with its MIT notice. CustomGCResources' table holds the same rows; no local 3.4 dump
  carries the material `autoEnterBag` column (hk4e-sources only reads it). All 3,921 ids are in the
  7.2.0 material table, so none is dropped; 1,929 pick automatically, among them the seven element
  sigils `301` to `307` (the Anemo Sigil is `305`; `110001` is Flour, `221001` an Anemoculus
  resonance stone recipe, both in the seed) and the Radiant Spincrystal `141001`. The 6,758 7.2.0
  materials the seed lacks, `308` (Luna Sigil) among them, never enter the bag on their own. The
  rebuilt 7.2.0 pack and zip carry 3,921 `Server/DropMaterial` rows; 017's real pack item test now
  pins the 1,929 and `305`/`110001` (seen failing on a pack copy without the file) and passes on
  both.
- [11-19-2026] (02:45:27) `QuestAccept` seeded (058, human: "Seed from older sources"): the overlay merge
  keys it by `subId`, and `open-shen-pack seed-quest-accept --pack <built pack> --seed-root
  <AstaPS-Resource> --out overlay/common/QuestAccept.json` writes one row per sub quest of the
  pack that the seed holds under the same main quest, one row per line. Each of `acceptCond`,
  `beginExec`, `acceptCondComb`, `finishCondComb` and `failCondComb` comes from the seed's
  `BinOutput/Quest/` when present and not empty, else from its `QuestExcelConfigData`; an accept
  list made only of state conds on quest 0 (the seed's stand-in for a lost cond) gives no row.
  28,288 rows; 4,926 placeholders and 1,035 sub quests the seed lacks left out. Checked rows go in
  `overlay/7.2.0/QuestAccept.json` as `Curated`, which a rerun leaves alone. Provenance and the
  MIT notice in `overlay/README.md`; the rebuilt 7.2.0 pack and zip pass 017's real pack tests.
- [11-19-2026] (03:05:41) `seed-quest-accept` review fixes (058's Data section has the rules):
  accept conds from the seed's excel unless it lost them or for mains 351 and 363, each comb tied
  to the list it combines, finish and fail combs dropped and counted when their contents differ
  from the pack's. 28,288 rows, 17 accept lists from `BinOutput/Quest/`, no comb dropped; the
  rebuilt 7.2.0 pack and zip pass 017's real pack tests.
- [11-19-2026] (02:41:18) Scene routes and chest drop fixes (pack branch `feat/pack-routes`, human answers): format
  2.1 copies `BinOutput/LevelDesign/Routes` (385 files, 11,636 routes), the 13 hash-named files
  named in `names/paths.json` and the `_name`, `_points` and `_pos` keys renamed by
  `names/binout/7.2.0/LevelDesign/Routes.json`; the overlay `ChestDropFix` is keyed by `sceneId`,
  `groupId` and `configId` and seeded empty, with the contribution steps in `overlay/README.md`
  and the pack README. Tool tests seen failing first; 7.2.0 pack rebuilt.
- [11-19-2026] (04:44:35) `MonsterDropTag` seeded on `feat/world-combat-gadget-hp-drop-tags`: the
  pack tool keys it by `dropTag` and `minLevel`, `overlay/common/MonsterDropTag.json` holds AstaPS's
  1,150 rows over 46 tags (`index` written as `dropTag`), provenance in `overlay/README.md`.
- [11-19-2026] (21:59:49) Server-side-only data this plan meets is recorded in 079 entries
  `079#gadget-and-monster-controllers`, `079#drop-trees`, `079#chest-drop-tags`,
  `079#chest-drop-fields-in-group-scripts`, `079#monster-drop-tags`, `079#artifact-stat-weights`,
  `079#quest-accept-data`, `079#daily-commission-pools`, `079#challenge-settle-and-counting`,
  `079#activity-schedules-and-conditions`, `079#gacha-banners-and-pools`, `079#battle-pass-seasons`.
- [11-19-2026] (22:18:21) Client recovery, kept out of 079 (the 7.2 client holds it): the 7.2 excel
  keys still to locate in the name map table above (`autoEnterBag`,
  `isSettleWhenAllRelatedPlayerExitSightAsChild`, the `CONST_VALUE_SOCIAL_CONFIG` slots and the
  rest), the recovered `MaterialDelete` rows, and the `TeamCounterAvatars` lists,
  which the 7.2 tables give (057's line) in place of the fan-made seed.
- [11-20-2026] (05:40:20) Client recovery on `fix/world-combat-forward-raw-invokes`: the 7.2
  `defaultAbilities.ECKEKIALKKH` is `nonHumanoidMoveAbilities` (row above). 3.4's
  `DefaultAbilities` reads `monterEliteAbilityName`, `nonHumanoidMoveAbilities`,
  `levelDefaultAbilities`, `levelElementAbilities`, `evaluateGlobalValueAbilities`,
  `levelItemAbilities`, `levelSBuffAbilities`, `dungeonAbilities`, `defaultTeamAbilities`,
  `defaultMPLevelAbilities` and `defaultAvatarAbilities` (hk4e-sources
  `json_data_auto/ConfigGlobalCombat.cpp`); 7.2 names 7 of those 11 (six lists and
  `monterEliteAbilityName`), with three obfuscated keys for the four missing names.
  `IJAKKGBINDD` is `defaultTeamAbilities`; of the other two unnamed lists, `ECKEKIALKKH` holds
  only `Unique_AbilityCrash` (crash damage on `onCrash`, which only a non-humanoid mover raises),
  and AstaPS reads the list holding only that ability as `nonHumanoidMoveAbilities`, matched to a
  named 4.0 file by content. 017 reads the key through a
  serde alias until the 7.2 rename table names it; the table entry and its `names/SOURCES.md` row
  are pack-repository work not done here. `DGMMHCBBEJK` (overgrow, activity wave and rogue ball
  abilities) stays the only `dungeonAbilities` candidate, beside `evaluateGlobalValueAbilities`.
- [11-20-2026] (05:45:10) Quest accept sources (pack branch `feat/pack-quest-accept-sources`):
  format 2.2 adds the `QuestAccept` fields `gainItems` (the seed's `BinOutput/Quest/` first, the
  excel's `id` written as `itemId`, zero lines dropped, never over gain items the 7.2 sub quest
  carries) and `seededFrom` (the seed file of each field). 29 rows gain items, all FanSeed hand
  restorations unchecked against official, 35402's Amber card `1021` among them; accept rows stay
  28,288, since no other source in reach holds the 5,961
  missing sub quests (058's Data section). Tool tests seen failing first; built into
  `packs/7.2.0-accept`, which differs from 7.2.0 only in `pack.toml` and
  `Server/QuestAccept.json` and needs a server that reads the two fields.
- [11-20-2026] (13:45:00) Pack branch `feat/pack-weapon-skin-names`: the
  `AvatarWeaponSkinExcelConfigData` name map (`FBONEHOCBGM` to `weaponSkinId`, located by value
  with its evidence in `SOURCES.md`), built into `packs/7.2.0-next`; `packs/7.2.0` is unchanged.
- [11-20-2026] (15:44:36) Pack branch `feat/pack-weapon-skin-names`: `SOURCES.md` now records
  the 7.2 client evidence for `weaponSkinId` (the skin table loader keys its dictionary by that
  field) and why the use time type and `NJOCABMDBMO` stay unnamed (no field names in the client;
  `NJOCABMDBMO` is not the group id); both are listed to locate above. The name map is unchanged,
  so `packs/7.2.0-next` needed no rebuild.
- [11-20-2026] (17:01:21) Pack branch `feat/pack-located-names-and-validate` (not merged): the
  located names whose evidence this plan records are written, each with its `names/SOURCES.md`
  row: `Common/ConfigGlobalCombat` `IJAKKGBINDD` `defaultTeamAbilities` and `ECKEKIALKKH`
  `nonHumanoidMoveAbilities`; `Ability` `LEKFLPFPKLC` `maxHpDebtRatio`, `GLMIOJMEJMA`
  `hpDebtTags` and the `$type` value `EKFEGIIACOL` `ByHealTag`, through a new `"$type:<value>"`
  entry form (agent pick: no form was designed); `GCGRuleExcelConfigData` `initTimeOut` and
  `disconnectTimeOut`, `AranaraCollectionExcelConfigData` `type`, `tribeId` in the five tribal
  reputation tables and `HomeworldLevelExcelConfigData` `furnitureMakeSlotCount` and
  `deployNpcCount`. `LevelEntity` and `DGMMHCBBEJK` stay unnamed. `Server/WorldSpawns` is keyed by
  `sceneId` and `groupId` and seeded from Grasscutter's `Spawns.json` (3,194 entries, 12,936
  monster spawns, every monster id in the 7.2 table), format 2.5; `GadgetSpawns.json` is left
  out, its spawns carrying fields 017's `WorldSpawn` lacks. `open-shen-pack validate <pack>
  [--strict]` loads the pack through `open-shen-resources` and `open-shen-player-watcher` pinned at
  Open Shen `47d02ddc` and prints dangling references, drop cycles, scripts that do not compile
  and client-mode watcher id clashes (agent pick: printed, not written into `report.json`); the
  tool builds from that pin only once it is published, so its CI job waits. Tool tests seen
  failing first, 89 in all; tool gate passes. `packs/7.2.0-next` is rebuilt: against the last
  build only the renamed files, `pack.toml`, `report.json` and `Server/WorldSpawns.json` differ;
  `validate --strict` passes on it in about 4 s, and the Open Shen gate, real pack tests included,
  passes on it.
  `packs/7.2.0` is unchanged.
- [11-20-2026] (17:27:00) Review fixes on pack branch `feat/pack-located-names-and-validate`:
  `validate` and its two Open Shen dependencies sit behind a non-default `validate` cargo feature,
  so `build`, `schema` and `seed-quest-accept` compile without Open Shen (cargo still fetches the
  pinned revision to resolve `Cargo.lock`, so a clean checkout still waits on it being
  published); the README says so. The pin moves to Open Shen `6f88526f`, whose `drop::cycles`
  walks as official (017), and `validate` passes it the material table. The merge order is
  recorded on the M3 binout task. Tool gate passes with and without the feature; the build output
  is unchanged, so `packs/7.2.0-next` needed no rebuild.
- [11-20-2026] (19:20:16) On `feat/multi-coop-listing-match-tables`: an entries row for
  `MatchExcelConfigData`'s two scrambled player counts (candidates by value, AstaPS-Resource's
  opposite naming recorded), read by 037 through aliases. The name map is unchanged.
- [11-20-2026] (19:42:52) On `feat/multi-coop-listing-match-tables`: the `MatchExcelConfigData`
  entries row names the in-game check that settles its naming (general match 103801).
- [11-20-2026] (21:50:02) On `feat/world-group-followups`: `Server/WorldSpawns` has its reader, 049's
  `overlay_groups`, which the game builds into each world with `[game.world] world_spawns` on,
  asking for `Area::WorldSpawns` only then. An entry may name a `refreshId`; the seed names none.
- [11-21-2026] (04:10:00) On `feat/game-dungeon-entry-info`: the entries table lists
  `DailyDungeonConfigData` `CHGDPBMNDEF` as `saturday`, located by shape (050 has the evidence).
  The name map itself is unchanged; 017 reads the key through an alias meanwhile.
- [11-21-2026] (04:27:22) On `feat/feature-match`: the `DraftExcelConfigData` entries row names
  `MMAEHAEJPDE` as the twice confirm flag candidate 071 reads.
- [11-21-2026] (06:51:43) On `feat/gcg-engine`: the entries table lists the card game rule's hand
  sizes (located by value, read through 017 aliases) and its timer keys (candidates by value,
  `turnTime` ambiguous). The name map itself is unchanged.
- [11-21-2026] (07:06:18) On `feat/feature-shop`: the entries table lists the battle pass cycle
  point cap keys (`KJCEFNKLGBO`, `KMGNKDNHNOM`, by value) and the recommend cond param
  (`LEEOGLHOKII`); 017 reads both through aliases meanwhile. The name map itself is unchanged.
- [11-21-2026] (08:59:20) On `feat/feature-exploration-world`: the entries table marks the
  `ReputationLevel` request pair as added (pending its name map merge) and lists `RoutineType`'s
  scrambled pair, read through aliases in an agent-picked order.
- [11-21-2026] (18:29:37) On `fix/world-ability-stormterror-fight`: `LevelEntity` keys located
  against AstaPS-Resource's readable 7.2 `BinOutput/LevelEntity` (41 files shared with the pack):
  `KNNDIKNGIJP` is `avatarAbilities` (all 392 lists equal), `IBCDACLGKLN` `abilities`,
  `GAKBFMMJCNM` `teamAbilities`, `FIJEAJBEDKI` `monsterAbilities`, and in each entry
  `FNKFMMKPGBP` is `abilityName` (all 1,273 entries) and `EJPDMBBCLBC` `abilityID`;
  `GADMKFHCDGB` (`abilityOverride` by position) is empty on every 7.2 entry, so it stays unnamed.
  017 reads `avatarAbilities` and `abilityName` through aliases meanwhile; the `LevelEntity`
  table can now be written from these.
- [11-21-2026] (22:54:35) `TreasureSeelieRegionExcelConfigData` `BCOAHGHJBDM` is 3.4's `chestGroupId`, located
  by value: the row's one group id, and the six it holds (133315072, 133301019, 133304053,
  133304231, 133302232, 133303053) are exactly the scene 3 groups whose scripts require
  `V3_0/Activity_TreasureSeelie`; `FLCEHMHBBLC` holds three config ids of that group
  (`chestConfigIdList`) and `BDFHBDDOOAE` one more (`playRegionConfigId`). Not yet in the map;
  017 reads `chestGroupId` through an alias meanwhile (062, 053).
- [11-21-2026] (23:34:53) For the "Entries server plans need" table, from 017's batch 5 line:
  `CoinCollectSkillExcelConfigData`, `BBMGMBFLGFE`, `rechargeSpeedFaster`, a candidate by value
  only (true on exactly AstaPS-Resource's rows 1, 2, 3 and 6 with the named key). Pending
  verification from the 7.2 client's deserializer; until then 017 reads the field as false;
  consumer 053.
- [11-22-2026] (04:52:10) Gap for 046 (`feat/game-quest-npc-spawn`): step 3's allow list lacks
  `Scene/SceneNpcBorn`, the client's born NPC entries (`scene<N>_npcborn.json`, 41 files in the
  7.2 dump), which 017 now reads into `SceneTables::npc_born` when present. Adding it is a
  `format_minor` bump; until a pack carries it, NPCs of groups no block lists stay hidden.
- [11-22-2026] (21:43:58) `QuestAccept`'s `source` gains `Inferred`, hand-authored rows not yet seen
  in game (058, human); `Curated` keeps rows seen working in game or confirmed by the maintainer.
  The pack repository's `fix/inferred-source-label` refuses any label the server does not read and
  relabels 61 of main 303's statue rows. No `format_minor` bump: a label is not a field, but a pack
  carrying `Inferred` needs a server that reads it.
- [11-23-2026] (07:04:18) Two optional overlay tables listed for 017's readers,
  `BattlePassRewardPlan` and `ConfigDeathZone` (`feat/resources-reward-plan-and-death-zone-overlays`);
  the pack carries neither yet.
- [11-23-2026] (11:40:27) Three optional server-only sources listed for 017's readers: the
  `HomeworldGroup/` directory (a config directory, an exception to rule 6), `NewActivityExec` and
  the two server columns of `FleurFairDungeonExcelConfigData`
  (`feat/resources-home-group-and-fleur-fair-overlays`); the pack carries none yet.
- [11-23-2026] (18:05:15) on `feat/world-ability-special-energy` (045): located by value, read
  through 017 aliases, not in the name map: `AvatarSkillExcelConfigData` `DLHLHKFPKDI`,
  `GCDLBAKIMND`, `KMGPLDMAFNC` are `specialEnergyCostType`, `specialEnergyCostMax` and
  `specialEnergyCostStart` (AstaPS-Resource's rows 11065, 11145 and 11147 match on every value);
  `AvatarSkillStart`'s `NKOFINBNOOK` is a candidate energy cost ratio (1 on 841 sites, 0 on the two
  of Skirk's free `SkirkNew_ElementalBurst_Special`), name not recovered.
- [11-23-2026] (18:24:03) `DailyAttendanceConfig` added to the overlay table for 060's encounter
  points: one optional object with built-in defaults, an exception to rule 2 (human).
- [11-23-2026] (19:20:37) `ViewpointOneoff` added to the overlay table for 048's every-viewpoint-one-off decision
  (human): a rule 1 file keyed by `groupId` and `configId`, rule 6 not applying, generated from
  the pack's viewpoint rows and group scripts (73 rows on 7.2.0). Open Shen reads it (017); the
  generator waits on the pack repository.
- [11-24-2026] (20:40:24) `QuestAccept`'s `source` gains `Extracted`, the label of server-only
  overlay rows the pack ships as extracted data (`feat/resources-extracted-overlays`); the server
  reads them as it reads every other label. No `format_minor` bump (a label is not a field), but a
  pack carrying `Extracted` fails to load on a server without it.
- [11-24-2026] (23:55:52) One more optional server-only source listed for 017's readers: the
  `HomeworldSceneAutoGen/` directory (a config directory, an exception to rule 6), which the
  live pack carries for its nine home scenes (`fix/world-home-furniture-groups`).
- [11-26-2026] (01:40:00) `autoEnterBag` seeded (resource pack repository branch
  `feat/seed-material-auto-enter-bag`, unmerged): the 7.2 material excel has no `autoEnterBag`
  and none of its obfuscated keys matches it (the 3 obfuscated bools sit on 3 rows newer than
  3.4), so the pack tool writes the column on every `MaterialExcelConfigData` row from
  `seeds/MaterialAutoEnterBag.json`, the 1,941 material ids whose official 3.4 row sets it, all in
  the 7.2.0 table; any other row reads false, and a dump field the name maps call `autoEnterBag`
  would win. Pack format 2.12. The `Server/DropMaterial` overlay stays for older servers; 017
  reads it only on a pack without the column. Three tool tests seen failing on a `todo!()` first.
- [11-26-2026] (07:00:00) Forge and combine unlock methods seeded (resource pack repository branch
  `feat/feature-craft-formula-unlock-method`, unmerged): the pack tool writes `unlockMethod` (the
  3.4 `FORGE_UNLOCK_*` or `COMBINE_UNLOCK_*` name) and `unlockParam` (the non-empty 3.4 params)
  on every `ForgeExcelConfigData` and `CombineExcelConfigData` row, from
  `seeds/ForgeUnlockMethod.json` (37 rows) and `seeds/CombineUnlockMethod.json` (391 rows), all in
  the 7.2.0 tables. A newer row reads `FORMULA` when a 7.2 material's `ITEM_USE_UNLOCK_FORGE` or
  `ITEM_USE_UNLOCK_COMBINE` names it (as every 3.4 formula row is named and no other is),
  `NONE` otherwise; a dump field the name maps give either name wins. Pack format 2.13. Four tool
  tests seen failing on a `todo!()` first. 017 reads the columns as `Option`, `None` on an older
  pack.
- [11-26-2026] (08:00:12) Seed leftovers (resource pack repository branch
  `feat/resources-pack-seed-leftovers`, unmerged): `names/excel/` gains
  `RandomQuestEntranceExcelConfigData` (`filterType`, `filterFactor`, `filterParamList`, the 3.4
  `RandomQuestFilterConfig` fields matched by type), `SceneExcelConfigData` `isDeleteMapMarkPoint`
  (matched against the official 3.4 values) and the three special energy keys of
  `AvatarSkillExcelConfigData`, each with its `names/SOURCES.md` row.
  `overlay/common/MaterialDelete.json` carries the official 3.4 server's 98 rows, `Extracted`
  (pack format 2.13). `TeamCounterAvatars` needs no overlay (057's client tables) and `radiance`
  was already seeded with 063. Left for the
  7.2 client: the special proud skill opens and the glider id pair; the exit-sight settle column is
  not in the 7.2 data at all. The M1 and M2 tables' other obfuscated keys stay unnamed, since no
  plan reads them. No Open Shen loader changed: 017 reads the special energy keys by name already,
  and nothing reads the filter or map mark fields yet.
- [11-26-2026] (08:30:00) The exit-sight settle column seeded (resource pack repository branch
  `feat/resources-named-key-readers`, unmerged): the pack tool's seeded bool columns are one list
  (`SeededFlag`), `autoEnterBag` and now `DungeonChallengeConfigData`'s
  `isSettleWhenAllRelatedPlayerExitSightAsChild` from `seeds/DungeonChallengeSettleOnExitSight.json`
  (235 and 236, the official 3.4 rows that set it), every other row false; pack format 2.14, which
  follows the 2.13 `MaterialDelete` overlay of `feat/resources-pack-seed-leftovers`. Open Shen
  reads it already (047). Resources also reads the names that branch gave:
  `RandomQuestEntranceExcelConfigData`'s filter list (058) and `SceneExcelConfigData`'s
  `isDeleteMapMarkPoint` (057), and a real-pack test checks the 98 `Server/MaterialDelete.json`
  rows load.
- [11-26-2026] (09:27:15) `Server/ViewpointOneoff.json` generated on the pack branch
  `feat/resources-viewpoint-oneoff-build` (PLT-286), in its own build step after the overlay, by
  the rule under the overlay table: a block of the scene script's `blocks` list names the group,
  as the server loads blocks. No pack before held the file (no pack repository commit, overlay
  file or script ever wrote it), so there is no live file to match; the 7.2.0 pack's scripts give
  73 rows, the same 73 an independent count over the live pack's scripts gives. An overlay layer
  carrying the table fails the build. Pack format 2.15, since the build adds a file; other pack
  branches hold 2.13 and 2.14, so the number may move at merge. Four tool tests seen failing on a
  `todo!()` first. Not merged, no pack rebuilt with it.
- [11-26-2026] (16:21:03) Overlay merge provenance (PLT-177, resource pack repository branch
  `feat/resources-overlay-merge-step`, unmerged): the merge step, rule 6 directories included,
  was already on the pack repository's `main`; `report.json` now gains `overlaySources`, each
  `Server/` table's rows (or directory's files) counted by the layer that wrote them, `common` or
  the version (agent pick: layer counts, since the dump and revision stay in `overlay/README.md`).
  On the real overlay the step's 1,518 output files are byte-identical to the previous build's.
  No `format_minor` bump: the reader never reads `report.json`. One tool test seen failing first,
  102 in all. The task box stays open for the `MonsterDrop` and `GadgetDropTag` seeds.
- [11-26-2026] (16:24:01) PLT-287 on the resource pack repository branch
  `feat/resources-name-sources` (unmerged): every existing `names/` entry already had its
  `names/SOURCES.md` row; the branch adds the located entries the table above still listed as
  "not yet in the map", each with its row: `handCardLimit`, `saturday`, the capture tag keys,
  `param1Str`, the four `MatchNewRuleExcelConfigData` keys, the weekly guest and tavern seating
  keys the values place, the battle pass reward index and lists, the activity cond `param`, and in
  `names/binout/7.2.0/GCG/Gcg_DeclaredValueSet.json` the three hashed declared value kinds with
  `damageRatio` renamed `type`. Every new key was checked against the 7.2 dump: each is present
  and no renamed object already holds its new name. No Open Shen loader changes, since 017 reads
  each of them by name with the 7.2 key as an alias. Left out, waiting on the 7.2 client: the
  pairs only order tells apart (the two GCG draw counts, `gcgLevel` and `dailyRefreshCount`, the
  two tavern point lists, the battle pass caps, `RoutineTypeExcelConfigData`'s two counts, the
  mcoin base and first-purchase keys), the candidates the plans still mark to confirm
  (`MatchExcelConfigData`, `DraftExcelConfigData`, the GCG timers), the special proud skill opens,
  the glider id pair, the weapon skin use time type, `dungeonAbilities` and the
  `CusmtomGadgetSlotExcelConfigData` list swap, which 017 reads swapped by its 7.2 keys today. The
  task's other items need no entry: the material expiry fields and the exit-sight settle column
  are server data, the revive HP constant and the persistent dungeon subtype are named in 7.2,
  056 reads the Talent files without a name map, and the battle pass level band key
  (`DFNKAOGBKEB`) is post-3.4 with no recovered name.
- [11-26-2026] (18:59:27) `autoEnterBag` seed widened (human answer 2026-11-26), resource pack
  repository branch `feat/resources-apply-human-answers-20261126`, unmerged:
  `seeds/MaterialAutoEnterBag.json` also lists the 8 materials the official 4.0 values mark and
  the 3.4 values lack, all in the 7.2.0 table (quest items 102009 to 102011, spincrystals 141094 to
  141098), 1,949 ids in all; no 3.4 id drops out. No format change: the column and its reader are
  as before. One tool test pins the seed, seen failing on the 1,941-id seed first. WLD-222 gains an
  unticked check, blocked until a spincrystal dropping one of them is located.
- [11-27-2026] (12:24:13) Catalogue audit of the pack items against the resource pack repository's
  `main` and the live 7.2.0 pack (format 2.16): `feat/resources-overlay-merge-step`,
  `feat/resources-viewpoint-oneoff-build` and `feat/resources-name-sources` are merged, and the
  live pack carries `overlaySources` in `report.json`, `Server/ViewpointOneoff.json` (73 rows) and
  the located names. The overlay merge and `ViewpointOneoff` tasks are ticked. The overlay task's
  `MonsterDrop` seed landed as `DropSubfield` and `EntityDropSubfield`, from the same two
  AstaPS-Resource files under their official names (049), and `GadgetDropTag` as
  `GadgetController`, whose rows hold no drop tag; the overlay table's `MonsterDrop` row says so.
  The `validate` CI job and the release wait on the end of the project (the human
  wants CI only then, in a private repository); 016's `the_real_pack_loads_without_errors` passes
  on the live pack. Open questions 3 and 4 are settled; 1 and 2 stay open.
- [11-27-2026] (14:51:05) Client recovery on `fix/proto-v72-excel-keys-and-framing` (PLT-282,
  PLT-287): the special proud skill opens are located by type (the table row above): `LHFOOPMJHBN`
  the list, `FINHFCNILNN` its `SPECIAL_PROUD_SKILL_OPEN_CONDITION_TYPE_*` enum, `HGNPCIHMABD` the
  sub quest ids it waits on. No source names the params, so `names/` gains nothing for them, and
  no Open Shen loader changes, since no plan reads the opens yet (056 has no grant rule for the
  post-3.4 opens). Not settled, and why: the glider id pair and every pair or candidate the
  values cannot place (the 11-26 list above). The 7.2 client's table readers copy fields by
  offset and keep no field names in its code; the names are only in its encrypted metadata, which
  no local dump holds, so tying a key to an offset takes a runtime read of the client's class
  layout. The disassembly session closed partway through this task, so no reader was decompiled.
- [11-27-2026] (21:01:37) Pack format 2.17 on the pack repository's `feat/pack-activity-schedule`:
  the `Server/ActivitySchedule` overlay, keyed by `scheduleId` in the build and SPEC.md's rule 3,
  seeded empty (`overlay/common/ActivitySchedule.json` is `[]`), listed in `overlay/README.md`
  with its gap. 017 reads it as `ActivityTables::schedules`, multi as pack calendar entries (036).
- [11-27-2026] (23:08:33) Pack format 2.18 on the pack repository's
  `feat/pack-op-activity-schedules`: the `Server/SignInSchedule` and `Server/OpActivitySchedule`
  overlays, keyed by `scheduleId` in the build and SPEC.md's rule 3, seeded empty
  (`overlay/common/SignInSchedule.json` and `OpActivitySchedule.json` are `[]`), listed in
  `overlay/README.md` with their gap. 017 reads them as `ActivityTables::op` (062).
- [11-28-2026] (09:32:35) Coverage sweep of the 8 open items against Open Shen's main, the pack
  repository's `main` and the live 7.2.0 pack (`docs/plan-sweep-022-018-065-013-061-030-014-008`).
  No code changed: every GAP is in the pack repository, which this task could not change.
  - STALE, the `**In-game:**` item of the Tests list: a copy of PLT-176's check in
    `docs/CATALOGUE.md`, where its state lives (open; not run in this task). The list now names
    the feature.
  - STALE, removed: "Seed `names/excel/` for the M1 and M2 tables": every key a plan reads is
    named (the 11-26 08:00 and 16:24 entries); the tables' other obfuscated keys have no reader.
  - STALE, removed: the `LevelEntity` and `dungeonAbilities` rename table. 017 reads the three
    hidden `LevelEntity` lists through serde aliases
    (`crates/open-shen-resources/src/binout/level_entity.rs`,
    `ability_lists_read_under_the_7_2_keys`), and 044 found 7.2 ships no dungeon list, so there
    is no key left to name.
  - BLOCKED, kept open: the map data set (the maintainer has not supplied it); the `validate` CI
    job and the release (both wait for the end of the project; the pack build and
    `the_real_pack_loads_without_errors` pass on the live pack); the remaining `names/SOURCES.md`
    entries (client recovery, the 11-26 16:24 and 11-27 14:51 lists).
  - GAP, not built: `gcg-text` (PLT-179), medium: the extraction is still undesigned (which
    description fields, how placeholders resolve) and the command lives in the pack repository.
    The 1,000-odd card scripts 076 authored since were written without it.
- [11-28-2026] (10:05:30) Pack branch `feat/resources-global-value-abilities` (not merged): the
  7.2 `ConfigGlobalCombat` table names `defaultAbilities.DGMMHCBBEJK` `evaluateGlobalValueAbilities`
  (entries table above), with its `names/SOURCES.md` row. No pack is rebuilt: 017 reads the
  obfuscated key by alias, and the next build carries the name.
- [11-28-2026] (09:12:38) The strongbox drop column seeded (resource pack repository branch
  `feat/resources-reliquary-decompose-drop`, unmerged): `ReliquaryDecomposeExcelConfigData` rows
  the new `seeds/ReliquaryDecomposeDropId.json` lists (the official 3.4 recipes 1 to 14, drops
  23100000 to 23100130 in steps of 10) take its `dropId`; the 7.2-only recipes 15 to 40 get no
  column, and a dump's own value wins. Pack format 2.19; other pack branches may take the number
  first, so it may move at merge. Pack `7.2.0-wave55` is `7.2.0-wave54` with that file and
  `pack.toml` regenerated (055, `079#strongbox-output-pools`).
- [11-28-2026] (15:47:11) The item output caps seeded (resource pack repository branch
  `feat/resources-item-limits`, unmerged): `overlay/common/ItemLimit.json` and
  `OutputControlLimit.json` carry the official 3.4 server's 367 and 193 rows, `Extracted`, read
  by `server/item_limit.rs` (055 "Item output caps"). Pack format 2.20; it may move at merge.
- [11-28-2026] (16:50:00) The glider pair in the table of keys to locate is recovered: 7.2's
  `FLEHHGDBLBH` is `flycloakId`, and `FBBOPPGICOK` `materialId` by 3.4's field order (017's entry
  of that date). The `names/excel/` entry is a change in the resources repository, left for its
  owner (PLT-282).
- [11-28-2026] (18:04:53) Pack format 2.21 on the pack repository's
  `feat/resources-glider-names-and-link-defaults` (unmerged): `names/excel/` names the glider
  pair (`flycloakId`, `materialId`), and `overlay/common/GroupLinksBundleDefault.json` seeds
  official 3.4's `isDefaultActivate` for the 209 bundles 3.4 shares with 7.2 (153 `true`, 56
  `false`, entries table above). Pack `7.2.0-wave57` carries both; resources
  `the_real_pack_group_link_bundles_match_the_7_2_data` now expects the 153 and the 56, seen
  failing on `7.2.0-wave56` first (PLT-175, PLT-282).
- [11-28-2026] (18:55:05) The glider key rename stays in pack format 2.21, against the
  compatibility rule above, until the human settles whether `names/excel/` renames bump
  `format`. The pack repository's `SPEC.md` 2.21 row records it: Open Shen reads `flycloakId`
  from "read the glider id as `flycloakId`, aliasing the 7.2 key" on, and an older server reads
  no gliders from a 2.21 pack. The entries table's `ItemLimit`, `OutputControlLimit` and
  `GroupLinksBundleDefault` rows no longer claim a `source` field their rows do not carry.
- [11-28-2026] (17:49:50) Open questions 1 to 3 answered (human, 2026-11-28: "Confirm all three
  (recommended)"): the `resolvedHashes` count per index source, the per-language
  `namesUnresolved` and the per-row key fields stay as built. No code changed; PLT-181 is done.
- [11-28-2026] (18:13:04) `gcg-text` designed and built (human answer 2026-11-28, Design, "Card game text"):
  `tools/gcg-text/` in Open Shen, a Bun script, with the house `.prettierrc.json` at the
  repository root (the first TypeScript to land). 17 `bun test` tests, all seen failing on
  stubs first; prettier, `tsc --noEmit` and the tests pass. Run on the 7.2 dump: 3,641 entries
  (1,985 cards, 354 character cards, 1,302 skills), 21 with wiki text. Checked against 15 random
  skill pages of the wiki: every resolved damage value and element agrees where the wiki has the
  same skill; the misses were wording, a skill the wiki holds at another version, and 7.2 texts
  that carry no number themselves (`Deals $[K150].`). The output is not committed (game text).
  PLT-179 is done.
- [11-28-2026] (18:55:40) `gcg-text` review fixes: an element declared with no value is left as
  written, not read as Physical; placeholders and templates left as written (the Wanderer's
  `#{REALNAME[..]}` included) are listed under `unresolved`; a gap entry with a same-named 7.2
  row of its kind skips the wiki and lists the namesakes under `sameName`; a skill several
  character cards list takes the first card's name; JSON reads go through one documented cast; a
  `--lang` with no text map is refused; requests take the shared cache's `flock` on
  `meta/.rate`, time out after 30 seconds and retry a 5xx once; only a `missingtitle` reply is
  cached as missing, and cache files are written then renamed. 24 `bun test` tests, the new ones
  seen failing first; prettier, `tsc --noEmit` and the tests pass. Run on the 7.2 dump: 3,641
  entries, 142 with wiki text (every one a valueless-element skill the wiki gives as Physical
  DMG), 178 with `sameName` (all 21 earlier wiki matches among them), 205 with `unresolved`.
- [11-29-2026] (00:53:23) The glider pair's `names/excel/` entry is on the pack repository's
  main (`feat/resources-glider-names-and-link-defaults` merged), and the live `7.2.0` pack
  (format 2.21) writes `flycloakId` and `materialId` on all 19 rows. Nothing else of PLT-282 is
  left: it is built.
- [11-29-2026] (01:55:00) On `feat/resources-theater-stygian-overlays`: the server overlays
  `RoleCombatActRoll` (082), `LeyLineFight`, `LeyLinePopularAvatar` and `LeyLineReliquaryDrop`
  (083) added to the table above with their loaders, and a `RoleCombatAct` level listed twice for
  one act now fails the load. `LeyLineReliquaryDrop`'s `costType` is the 7.2 wire value, not an
  enum name (rule 2): the resin cost type enum is not mapped in the protocol (agent).
- [11-29-2026] (02:25:49) Review fixes on `feat/resources-theater-stygian-overlays`:
  `LeyLineFight`'s monsters and challenges carry `round` (optional, 0 when absent), so rows
  carrying it load; two all-zero-key `RoleCombatAct` rows are dropped, not refused as a
  repeated level. `costType` stays the wire number (q330 assumed), noted beside rule 2.
- [11-30-2026] (00:45:35) On `feat/resources-coop-point-end-data`: the `CoopPointEnd` overlay
  added to the table above with its loader (060's entry of the same time holds the design). The
  pack's import of 3.4 data writes it, 301 rows for the 7.2.0 pack; the 114 points newer than 3.4
  have none.
- [11-30-2026] (10:39:21) PLT-180 not built (build-first sprint, `docs/plt-180-blocker`): the
  maintainer-supplied map data set has still not been supplied, and the tables it seeds are
  decided only once it is (new open question). The overlay tables known today load through 017's
  `server/` row structs, so the work left is in the pack repository: the `[map_data]` source, the
  seeded overlay rows and their provenance in `overlay/README.md`.
- [12-01-2026] (01:12:04) PLT-178 (docs, `docs/tick-audit-3`): the pack
  repository's `validate` workflow (branch `ci/pack-validate`, not merged) builds the tool with
  `validate` at the pinned revision and runs its tests, green; it validates no real pack, as CI
  holds no game data. The CI job now waits on PLT-281's released 7.2.0 pack, not on the end of
  the project.
- [12-03-2026] `TreasureHuntV4ExcelCongfigData` `KCIFJKDMCMF` read as `chestGroupId` and
  `NAPIHAHBOPC` as `chestConfigIdList`, by shape (agent): the row repeats the 7.2 seelie row's
  three scrambled slots (one group, a list of one or two config ids, one lone config id,
  `BLKLKAKAKPG`), every config id carries its row's group suffix (713030 in 133403713), and
  group link bundles 51740101 to 51740106 list each row's group alone. The groups have no script
  in the pack, so no chest confirms the list by value. Not yet in the map; 017 reads both through
  aliases (062).
- [12-06-2026] On `docs/client-recovery-12-06-1`, PLT-287's order-only pairs and candidates, client
  recovery by static read of the 7.2 dump (nothing for 079): 7.2 names a member by a per-version
  hash of its original name, so one name gives one key in every class of the client (044 Progress
  12-06 uses it for the ability configs), and a key the name map lacks could be placed by a class
  where the pack tool already names the same member. None of the open keys can be: `MatchExcelConfigData`'s
  `JNFFFEJOJCH` and `KPJOLGGKMLH`, `DraftExcelConfigData`'s `MMAEHAEJPDE`,
  `ReputationLevelExcelConfigData`'s `LBPGCPBMBBK` and `OOHICIKJAHN`,
  `RoutineTypeExcelConfigData`'s `AGOEELJPFGM` and `JBCBBJKPJNC` and
  `AvatarWeaponSkinExcelConfigData`'s `OHIOEHOEJMI` and `NJOCABMDBMO` occur in their own row class
  only, and `BattlePassScheduleExcelConfigData`'s `KJCEFNKLGBO` and `KMGNKDNHNOM` also only in
  `BeyondBattlePassScheduleExcelConfigData`'s, which leaves both obfuscated too. The rows stay as
  the table above says.
