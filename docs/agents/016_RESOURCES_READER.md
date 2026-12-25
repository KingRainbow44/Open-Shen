# Human - Resources Reader

"Own resource pack repo"

"External path, tool in pack repo"

---

# Agent - Resources Reader

## Scope

The reading half of `crates/open-shen-resources`: finding and validating a pack directory or a
`.zip` holding one, pinning the pack format version, reading JSON files with file-level error
context, deciding what loads at startup and what loads later, the startup time and memory
budgets, and the decision on hot reload.

Left to other plans: the row structs, the `Table` lookup type, the path hash index and the
formulas (`017_RESOURCES_TABLES`); the pack layout as produced, the build tool and the overlay
format (`018_RESOURCE_PACK`); Lua script loading and group script extraction (`019_LUA`); the
ECS resource wrapper (`020_ECS_CORE`).

## Depends on

- `018_RESOURCE_PACK`: the on-disk format this reader pins (format 2).
- `017_RESOURCES_TABLES`: `Area`, the per-area table structs (`SceneTables`, `AvatarTables`, ...)
  and their `load` functions, which call the helpers defined here.
- `022_SERVER_FACADE`: embeds `ResourcesConfig` as the `[resources]` config section.
- Consumers: 020_ECS_CORE and 030_GAME_RUNTIME hold `open_shen_resources::ResourcePack` in
  `Arc`, wrapped by 020's `GameData`.
- External crates: `serde`, `serde_json`, `toml` (1.2.1 on crates.io, 2026-11-16), `thiserror`,
  `tracing`, `zip` (below). No `rayon`: `std::thread::scope` covers the parallelism needed
  (agent).
- `zip = { version = "9.6.0", default-features = false, features = ["deflate-flate2-zlib-rs"] }`:
  the zip-rs crate, current on crates.io (9.6.0, released 2026-11-15) and read in its source on
  2026-11-16. Used: `ZipArchive::new`, `has_duplicate_names`, `by_index_data` (`name`, `is_dir`,
  `is_symlink`, `size`, without decompressing) and `by_index`. Stored and Deflate only, the two
  methods the pack tool writes; any other method is the crate's unsupported-method error.

## Design

### Module layout

```
crates/open-shen-resources/src/
  lib.rs          ResourcePack, re-exports
  config.rs       ResourcesConfig
  manifest.rs     PackManifest, PACK_FORMAT
  pack.rs         PackDir and PackSource: path confinement, reads, listings, read_scripts
  archive.rs      ZipPack: entry validation, the name index, capped entry reads
  json.rs         read_json, read_rows, read_dir
  error.rs        PackError, LoadError
  load.rs         ResourcePack::load, area threads, cross-area validation
  table.rs, excel/, binout/, server/, index.rs, formula/   (017)
tests/
  fixtures/pack-minimal/   hand-written pack, a few rows per table
  load.rs
```

### What the reader touches in a pack

Defined in 018; the reader relies on exactly these top-level entries:

```
<resources.path>/
  pack.toml                       manifest, required
  ExcelBinOutput/<Table>.json     normalised excel, arrays of rows
  BinOutput/<Folder>/...          normalised binout configs
  Index/PathHash.json             hash to pack-relative path
  Scripts/                        Lua sources: read_scripts reads the bytes, open-shen-lua
                                  compiles them
  Server/<Table>.json             Open Shen overlay tables
  Server/<Area>/<Kind>/*.json     overlay directories, one object per file (018), read with
                                  read_dir (Server/Gcg/Skill/ for 076)
```

Anything else in a directory pack is ignored; in a zip, the entry validation and the size and
layout rules below cover every entry, read or not. Paths in errors are always relative to the pack
root.

### Configuration

```rust
#[derive(Clone, Debug, Deserialize)]
pub struct ResourcesConfig {
    pub path: PathBuf,          // `resources.path`, a version folder or a `.zip` holding one
}
```

No other knobs (agent). Thread count follows `std::thread::available_parallelism`.

### Manifest and format pin

```toml
# pack.toml, written by the build tool (018)
[pack]
format = 2
format_minor = 0
client_version = "7.2.0"
built_at = "2026-11-16T00:00:00Z"
builder = "open-shen-pack 0.1.0"
```

```rust
/// Pack format major this reader understands; bump together with 018's spec.
pub const PACK_FORMAT: u32 = 2;

#[derive(Clone, Debug, Deserialize)]
pub struct PackManifest {
    pub format: u32,
    pub format_minor: u32,
    pub client_version: String,
    pub built_at: String,
    pub builder: String,
}
```

Rules: `format != PACK_FORMAT` refuses to start (`PackError::Format`), so a format 2 reader
refuses format 1 packs (018's format 2 dropped the path index's `convention` entries); an operator
rebuilds or downloads a format 2 pack. Any `format_minor` is
accepted, because a minor bump only adds files or fields (018's rule), and serde ignores unknown
fields. `client_version` is logged at `info!` and exposed as `ResourcePack::client_version()`; it is
not checked against the protocol versions the gate supports, since several client versions share
one pack (agent).

### Reading JSON

```rust
// pack.rs
pub struct PackDir { root: PathBuf, source: PackSource, manifest: PackManifest }

impl PackDir {
    pub fn open(config: &ResourcesConfig) -> Result<Self, PackError>;
    pub fn root(&self) -> &Path;                        // `resources.path`, directory or zip
    pub fn exists(&self, relative: &str) -> bool;
    /// Every `Scripts/**/*.lua`, keyed by its `/`-separated path under `Scripts/`.
    pub fn read_scripts(&self) -> Result<Vec<(String, Vec<u8>)>, PackError>;
}

// json.rs
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Presence { Required, Optional }

pub fn read_json<T: DeserializeOwned>(pack: &PackDir, relative: &str)
    -> Result<T, PackError>;
/// An Optional file that is absent yields an empty Vec and one warn! naming the file.
pub fn read_rows<R: DeserializeOwned>(pack: &PackDir, relative: &str, presence: Presence)
    -> Result<Vec<R>, PackError>;
/// Every `*.json` directly in `relative`, sorted by file name, each parsed independently.
pub fn read_dir<T: DeserializeOwned>(pack: &PackDir, relative: &str)
    -> Result<Vec<(String, T)>, Vec<PackError>>;
```

Files are read whole (`std::fs::read`, or a zip entry into a `Vec`) and parsed with
`serde_json::from_slice`. No memory-mapping: a parsed table is far smaller than its file and the bytes are dropped right after
parsing (agent).

### Errors

```rust
#[derive(Debug, thiserror::Error)]
pub enum PackError {
    #[error("resource pack not found at {0} (resources.path)")]
    Missing(PathBuf),
    #[error("{path}: {source}")]
    Io { path: String, source: std::io::Error },
    #[error("{path}: {message}")]
    Manifest { path: String, message: String },
    #[error("pack format {found}, this server reads format {expected}")]
    Format { found: u32, expected: u32 },
    #[error("{path}:{line}:{column}: {message}")]
    Json { path: String, line: usize, column: usize, message: String },
    #[error("{path}: row {row}: duplicate key {key}")]
    DuplicateKey { path: String, row: usize, key: String },
    #[error("{path}: row {row}: {message}")]
    Invalid { path: String, row: usize, message: String },
    #[error("{path}: {message}")]
    Zip { path: String, message: String },
}

#[derive(Debug, thiserror::Error)]
pub struct LoadError(pub Vec<PackError>);
// Display: "{n} resource errors; first: {error}", or "0 resource errors" when empty.
```

`Json` is built from `serde_json::Error::line()` and `column()`, so a broken row points at its place
in the file. `LoadError` is only built with at least one error. Loading collects every error from
every area before failing, so one start shows the pack author the whole list (agent).
Cross-references that point at nothing (a monster row naming a missing drop id) are not errors: the
client's own data has them (AstaPS-Resource's 7.2 notes list missing gadgets and passives), so they
are counted and logged at `warn!` with the power-of-two throttle from `rust.md`, the load carries
on, and the lookup at runtime returns `None`. Failing on them is the pack tool's strict mode
(`open-shen-pack validate --strict`, 018), never the server's.

### Zip packs (human: "Ensure that packs can be loaded from a ZIP file.")

`resources.path` names a directory, read in place, or a file whose extension is `zip` in any
case, read as an archive. Any other file stays `Io` with `NotADirectory`. `PackDir` keeps its name
and API, and every read in this crate goes through it, so the manifest, the tables, the binout
configs, the path index, the name index and the scripts read either source unchanged:

```rust
// pack.rs
enum PackSource {
    Dir(PathBuf),
    Zip(ZipPack),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Depth { Top, All }

impl PackDir {
    pub(crate) fn read(&self, relative: &str) -> Result<Vec<u8>, PackError>;
    /// Files under `directory` ending in `extension`, as paths relative to it, unsorted.
    pub(crate) fn list(&self, directory: &str, extension: &str, depth: Depth)
        -> Result<Vec<String>, PackError>;
}

// archive.rs
/// Largest decompressed entry; must stay above the pack's largest file, `TalkExcelConfigData`
/// (90 MB in 7.2.0).
pub(crate) const MAX_ENTRY_BYTES: u64 = 256 << 20;
/// Cap on all declared sizes summed, since `read_scripts` holds every script at once
/// (822 MB of entries in 7.2.0).
pub(crate) const MAX_PACK_BYTES: u64 = 2 << 30;

pub(crate) struct ZipPack {
    archive: Mutex<ZipArchive<File>>,
    entries: BTreeMap<String, usize>,   // pack-relative name to archive index; dirs end in `/`
}
```

Rules:

1. **Confinement.** A relative path is checked before either source sees it, as today: a root,
   prefix or `..` component is `Io` with `InvalidInput`; `.` components are dropped. The
   directory source keeps following symbolic links, as today, since the operator owns the
   directory.
2. **Entry validation**, at open, failing the open with `PackError::Zip` naming the entry (the
   archive, for duplicates the crate's name map already collapsed): a name
   that is empty, starts with `/`, holds a `\`, or has an empty, `.` or `..` component; a symbolic
   link entry (the pack tool never writes one, 018 fails a build on a link); two entries with one
   name, either reported by `has_duplicate_names` (the crate's name map would otherwise keep one
   silently) or two raw names that decode to one.
3. **Size caps.** An entry whose declared size passes `MAX_ENTRY_BYTES` is refused before reading
   (`Io` with `FileTooLarge`), and no read passes the declared size: the crate's reader fails
   there with `InvalidData`, and the read stops one byte past it with `FileTooLarge` should a
   reader not, so an entry that under-declares cannot exhaust memory either. The buffer grows with
   the bytes read, never reserved from the declared size. At open, the declared sizes of every
   entry are summed and a total past `MAX_PACK_BYTES` fails the open with `PackError::Zip`
   naming `resources.path`, so `read_scripts`, which holds every script at once, and any other
   sequence of reads stay under it whatever the entry count. The entry check is a plain function
   over a reader, declared size and cap, so its test uses a small cap. Both caps are constants,
   not config knobs (agent).
4. **Layout.** `pack.toml` at the zip root, or every entry under one top-level folder `<name>/`
   that holds `pack.toml`. Anything else is `Io` with `NotFound` on `pack.toml`. Entry names are
   stored without that folder, so errors carry the same pack-relative paths as a directory pack.
5. **Errors.** `PackError::Zip { path, message }`: `path` is `resources.path` for an archive that
   does not parse, holds a duplicate the crate collapsed or passes `MAX_PACK_BYTES`, and the
   pack-relative entry name otherwise. An entry refused at open is named without the top-level
   folder once the layout is found, and as stored when the zip has no pack layout. A missing entry is `Io` with
   `NotFound`, so `Presence::Optional` works unchanged.
6. **Threads.** One `Mutex<ZipArchive<File>>` per `PackDir`: area threads queue for
   decompression, parsing stays parallel (agent). `ZipArchive::unsafe_new_with_metadata` would
   give each thread its own reader, at the cost of an `unsafe` block; it waits for a measured zip
   start past the 5 s budget.
7. **Scripts.** `read_scripts` lists `Scripts/` with `Depth::All` and `.lua`, then reads each
   file; a pack without `Scripts/` is valid and reads as no scripts, with a `warn!` (human).
   `scene_meta_scripts` finds none without `Scripts/Scene/` in the same way (agent), so the game
   server's start then fails on its own clear error: no scene 3 layout.
   `ScriptCache::preload` takes the result (019), so open-shen-lua does no file I/O and needs no
   dependency on this crate. A non-UTF-8 file name in a directory pack is `Io` with
   `InvalidFilename` naming the listed directory. `ResourcePack::scripts_root()` is removed: a
   path into a zip means nothing outside this crate. A caller that needs tables and scripts opens
   the pack once and calls `ResourcePack::load_from` and `read_scripts` on it (agent), so a zip's
   central directory is parsed and validated once.


### Loading strategy

```rust
// load.rs
pub struct ResourcePack { /* manifest, path_hashes, an Option<...Tables> per Area */ }

impl ResourcePack {
    /// Blocking; call from `spawn_blocking` in async code.
    pub fn load(config: &ResourcesConfig, areas: &[Area]) -> Result<Self, LoadError>;
    /// `load` over a pack already open; the game server then calls `read_scripts` on it.
    pub fn load_from(pack: &PackDir, areas: &[Area]) -> Result<Self, LoadError>;
    pub fn client_version(&self) -> &str;
    pub fn path_hashes(&self) -> &PathHashIndex; // 017, empty until `load` reads it (017)
    pub fn scene(&self) -> &SceneTables;     // one accessor per Area, defined by 017
}
```

1. `PackDir::open`: directory exists, `pack.toml` parses, format matches.
2. One scoped thread per requested `Area` (`std::thread::scope`); each area loads its files in
   order and builds its tables. Areas never read each other's tables during this step. When a
   requested area needs it (017's `Area::reads_path_hashes`), `Index/PathHash.json` loads into
   017's `PathHashIndex` slot on one more thread; otherwise the slot stays empty.
3. Join; concatenate errors; any error returns `LoadError`.
4. Cross-area validation on the joined result: dangling references counted and logged.
5. `info!("resources {client_version} loaded in {elapsed:?}: {tables} tables, {rows} rows")`.

An accessor for an area the caller did not request panics with
`expect("<area> tables requested at startup")`: asking for it is a wiring bug, not bad input.
The game server requests every area; `multi` requests only what the card game engine (076) and
mail (065) need; `sdk`, `dispatch`, `gate`, `node`, `dbgate` and `admin` load nothing.

Eager versus lazy (agent):

| Data | When | Why |
|---|---|---|
| Excel tables the binary requests | startup | small after parsing; every feature needs random access |
| BinOutput configs (avatar, gadget, monster, ability, level entity, scene points, quest) | startup | spawns and ability setup need them synchronously inside a world tick |
| `Server/` overlay | startup | small |
| `Index/PathHash.json` | startup, when a requested area needs it (017) | needed to resolve binout references |
| Scene and block scripts (`sceneN.lua`, `sceneN_blockM.lua`) | game server startup, by 019 | 1,168 block files, 6 MB; AOI needs block rectangles before any player enters |
| Group scripts (`sceneN_groupG.lua`) | read and compiled once at game server startup (019's `preload`); run per world task when a block's groups first load, by 019 and 046 | 37,421 files, 147 MB of source; world tasks never read the disk; holding every group's Lua state costs about 360 MB per VM (measured), so only active blocks are run |

Nothing else is lazy. Lazy tables would need a shared, locked cache read from inside world ticks,
and the measured parse cost does not justify one.

### Startup time budget

The game server's full load must finish within 5 s wall clock on a 4-core machine; a start past
that line is a regression. Inputs
measured against the 7.2 data in animegamedata2:

- typed `serde_json` parse of a struct with a handful of fields: 0.77 to 1.04 GB/s
  (`MonsterExcelConfigData` 5.3 MB in 5 ms, `GadgetExcelConfigData` 10.4 MB in 12 ms);
- all 2,279 excel files (337 MB) as untyped `serde_json::Value`: 1.8 s on one thread, 1.05 s on
  32 threads, bounded by the largest file (`DialogExcelConfigData`, 93 MB, which the server does
  not load);
- the server's eventual set is roughly 150 MB of excel and 330 MB of binout (Ability 146 MB,
  Quest 61 MB, Monster 49 MB, Gadget 35 MB, Scene 18 MB, Avatar 16 MB, LevelEntity 5 MB), so
  about 0.6 s of parsing at typed speed, spread over the area threads.

The elapsed time is logged at every start; a regression past the budget is a bug against the
area that grew.

### Memory budget (agent)

Tables hold only the fields a plan declares, so memory tracks what is used, not the file sizes.
Budget: 1 GiB resident for all tables at M5 (quests and talk loaded). The ability configs are the
largest item; 044 owns their shape and must keep them within the budget.

### Hot reload: none (agent, accepted)

The pack is read once per process. Reasons: every world task holds the same `Arc<ResourcePack>`
(017); spawned entities carry values derived from config at spawn time, so swapping tables
mid-run produces entities that match neither version; and values an operator changes at runtime
(banners, schedules, shop rotations) belong in the database per 001, not in the pack. A new pack
means a rolling restart of the game servers.

One exception (human, 11-24-2026, 063 "Banner rows at runtime"): the game's `gacha reload` reads
the gacha area again. No spawned entity derives from those tables.

## Persistence

None.

## Events and intents

None.

## Packets

None.

## Data

This plan reads `pack.toml` and the directory layout above. Tables are listed in 017.

## Tests

Unit tests in `manifest.rs`, `json.rs`, `load.rs`; integration tests in `tests/load.rs` against
`tests/fixtures/pack-minimal/` (hand-written, a few rows per table, no copied game data).

- `a_missing_pack_directory_names_the_configured_path`
- `a_manifest_with_another_format_major_is_rejected`
- `a_manifest_with_a_newer_format_minor_is_accepted`
- `a_json_syntax_error_reports_the_file_line_and_column`
- `a_duplicate_row_key_reports_the_file_row_and_key`
- `an_absent_optional_table_loads_empty`
- `an_absent_required_table_is_an_error_naming_the_file`
- `errors_from_every_area_are_collected_before_failing`
- `a_dangling_reference_is_counted_and_does_not_fail_the_load`
- `read_dir_returns_files_in_name_order`
- `the_minimal_fixture_pack_loads_every_area`
- `the_real_pack_loads_without_errors` (runs only when `OPEN_SHEN_TEST_PACK` names a pack, a
  directory or a zip; unset, it prints a skip line and passes, never `#[ignore]`, the convention of
  every real pack test (human); prints the elapsed time and the script count)

Zip packs, against zips the tests build from `pack-minimal` or from temporary files, never a
committed binary:

- `the_minimal_fixture_pack_loads_every_area_from_a_zip` (pack at the root and under one folder)
- `a_zip_without_a_manifest_at_its_root_or_in_one_folder_is_refused`
- `a_zip_entry_name_leaving_the_pack_root_is_refused` (root and one-folder layouts)
- `a_path_leaving_the_pack_root_is_refused_in_a_zip`
- `a_zip_with_two_entries_of_one_name_is_refused`
- `two_raw_names_that_decode_to_one_are_refused` (a CP437 name and its UTF-8 twin)
- `a_symbolic_link_entry_is_refused` (root and one-folder layouts, pack-relative path)
- `an_entry_past_the_cap_or_its_declared_size_is_refused`
- `a_zip_entry_past_the_cap_or_its_declared_size_is_refused_on_read` (through `PackDir::read`)
- `a_zip_whose_entries_declare_more_than_the_pack_cap_is_refused`
- `a_corrupt_zip_is_an_error_naming_the_configured_path`
- `read_dir_and_exists_see_the_same_files_in_a_zip`
- `read_scripts_keys_each_lua_file_by_its_path_under_scripts` (directory and zip)
- `a_pack_without_a_scripts_folder_reads_as_no_scripts` (directory and zip)
- `a_pack_without_a_scene_folder_reads_as_no_scene_meta_scripts` (directory and zip)
- `read_scripts_reports_a_file_name_that_is_not_utf8` (moved from 019's preload test)

In-game checks live in `docs/CATALOGUE.md` (14.16 The resource pack) under PLT-165 (a pack read
from a directory and from its `.zip`).

A pack of another format major is server startup behaviour, covered by
`a_manifest_with_another_format_major_is_rejected`, not an in-game check.

## References

- Starlight: `Libraries/Starlight.Game.Resources/Resources.cs` (folder or zip loader chosen by
  path), `DataLoader.cs` (attribute scan into a static holder: the pattern not repeated),
  `GameData.cs`.
- Grasscutter: `src/main/java/emu/grasscutter/data/ResourceLoader.java` (reflection scan, a fixed
  hand-ordered load sequence), `data/GameData.java` (137 static maps).
- AstaPS: `src/main/java/emu/grasscutter/data/ResourceLoader.java` (7.2 file set:
  `ExcelBinOutput`, `BinOutput/Scene/Point`, `BinOutput/Avatar`, `Server/`).
- hk4e-sources: `hk4e_data/src/hk4e_design_config.cpp` (aggregate of config managers),
  `hk4e_data/src/json_config_mgr.cpp` and `txt_config_mgr.cpp` (`loadConfig`, `checkConfig`,
  `finalConfig` phases), `gameserver/src/gameserver_service.cpp` (per-thread config snapshot and
  reload, which this plan declines).
- AstaPS-Resource: `docs/runtime-7.2-update.md` (known missing 7.2 definitions).

## Tasks

- [x] Add `serde`, `serde_json`, `toml`, `thiserror`, `tracing` to `[workspace.dependencies]` in
  sorted position.
- [x] `config.rs`, `manifest.rs` with `PACK_FORMAT`; manifest tests first.
- [x] `error.rs`; `json.rs` helpers; error-context tests against tiny inline fixtures.
- [x] `tests/fixtures/pack-minimal/` with a manifest and one table per area as 017 adds them.
- [x] `load.rs`: `ResourcePack::load` with area threads and error collection; the collection and
  dangling-reference tests.
- [x] `the_real_pack_loads_without_errors`, run once against a pack built by 018.
- [x] Create `crates/open-shen-resources/INDEX.md` and `crates/open-shen-resources/src/INDEX.md`,
  the in-game item on the `load.rs` entry.
- [x] Full gate.
- [x] Zip packs: `zip` in `[workspace.dependencies]`, `archive.rs`, `PackSource` and `list` in
  `pack.rs`, `read_scripts`, `PackError::Zip`, `scripts_root()` removed; tests first.
- [x] 019's `ScriptCache::preload` over `read_scripts`' sources, its directory walk removed.
- [x] Run `the_real_pack_loads_without_errors` against the 7.2.0 directory and its zip, and
  record both load times.
- [x] The zip in-game item on the `load.rs` entry.
- [x] Full gate.
- [x] Format 2 (018, human answer): `PACK_FORMAT = 2`, the fixture's `pack.toml` and the manifest
  tests; run `the_real_pack_loads_without_errors` against the rebuilt directory and zip.

## Open questions

- 001's human data principle says "The server reads a pack directory named in its config"; the
  human's later "Ensure that packs can be loaded from a ZIP file." extends it. Should 001's line
  be reworded to name the zip form too? Answered (human, 11-28-2026): "Yes (recommended)".
  Checked on 11-28-2026: 001's data principle already reads "a pack directory or a `.zip` of one
  (016)" (commit `8c2873d06`), so nothing is left to reword.

## Progress

- [11-16-2026] (06:25:15) Reader built: config, manifest pin, `PackDir`, JSON helpers, errors,
  manifest-only fixture. `load.rs` waits for 017's `Area` and area tables (017's `area.rs` task
  builds it "with 016's `ResourcePack`"), and with it `errors_from_every_area_are_collected_before_failing`,
  `a_dangling_reference_is_counted_and_does_not_fail_the_load`,
  `the_minimal_fixture_pack_loads_every_area` and the in-game item on the `load.rs` entry.
  `a_duplicate_row_key_reports_the_file_row_and_key` needs 017's `Table::from_rows`. The real
  pack test waits for a pack from 018. `read_dir` keys each file by its file name with the
  `.json` extension. `PackDir::manifest()` added so `ResourcePack` can take the manifest.
- [11-16-2026] (06:31:47) Review fixes. `PackDir` refuses relative paths with a root, prefix or
  `..` component (`Io`, `InvalidInput`) in `read`, `exists` and `read_dir`; `read_dir("")` reads
  the pack root instead of the filesystem root. `open` reports a path that is a file or fails
  with another I/O error as `Io`, keeping `Missing` for not-found only. `read_dir` reports a
  `*.json` name that is not UTF-8 instead of skipping it. Manifest errors prefix the message
  with the line and column. `PackDir::manifest()` stays `pub` until `load.rs` calls it, since
  an unused `pub(crate)` fails the dead code lint. Fixture task unticked: the fixture holds only
  the manifest until 017 adds tables. Still open, for the plan owner: whether `read_dir` takes
  `Presence` (018's format 1.0 packs have no `Server/<Area>/<Kind>/` directories), whether
  `LoadError` keeps its public field given its `Display` panics when empty, and where the in-game
  item lives until `load.rs` exists.
- [11-16-2026] (07:10:00) Cross-branch critique. `LoadError`'s `Display` is hand-written so an
  empty list prints `0 resource errors` instead of panicking on `.0[0]`; the public field stays,
  since 030 and the plan name it. `ResourcePack`, `ResourcePack::load` and `scripts_root()` still
  wait for 017's `Area` (016 and 017 depend on each other; the plan owner decides which lands the
  first `Area`). 019's `ScriptCache::preload` takes a `&Path`, so the Lua crate is not blocked;
  only 030's wiring is, and `PackDir::scripts_root()` returns the same path meanwhile.
- [11-16-2026] (07:32:36) `load.rs` built with 017's M1 areas: `ResourcePack::load` with one
  scoped thread per requested area, every area's errors collected into `LoadError`, the dangling
  reference count (skill depot and initial weapon of each avatar, warned with the power-of-two
  throttle, never failing the load), the load line, accessors that panic for an area not
  requested, `for_tests` and the setters. The fixture pack has rows for every M1 table, scene 3's
  points, `Index/PathHash.json` and `Index/Names/EN.json`. Tests added:
  `errors_from_every_area_are_collected_before_failing`,
  `a_dangling_reference_is_counted_and_does_not_fail_the_load` (unit, through `for_tests`),
  `a_duplicate_row_key_reports_the_file_row_and_key`, `the_minimal_fixture_pack_loads_every_area`,
  and `the_real_pack_loads_without_errors`, ignored without `OPEN_SHEN_TEST_PACK` and not yet run
  against a pack from 018. The in-game item sits on the `load.rs` entry. Gate passes.
- [11-16-2026] (07:46:01) Review fixes. `a_dangling_reference_is_counted_and_does_not_fail_the_load`
  is split in two: `a_dangling_reference_is_counted` (unit, `for_tests`) and
  `a_dangling_reference_does_not_fail_the_load` (integration, `ResourcePack::load` of a fixture copy
  whose avatar names a missing skill depot and weapon). The `tests/load.rs` load tests were seen
  failing against a `todo!()` `ResourcePack::load`, and the dangling one against a load that fails
  on a dangling reference. The Names area reports every broken `Index/Names` file, not just the
  first. Requesting an area with no tables yet still loads nothing for it. Gate passes.
- [11-16-2026] (12:45:06) The design text follows 017's `path_hashes` slot: `ResourcePack` holds a
  `PathHashIndex` that `load` reads from `Index/PathHash.json` on its own thread whatever areas are
  asked for, and the load line counts it as one table.
- [11-16-2026] (13:18:28) Review fix. `load` no longer reads `Index/PathHash.json`: 017 lists
  which loads need it as an open question, so the `path_hashes` slot stays empty until
  `set_path_hashes` and the load line counts area tables only. Gate passes.
- [11-16-2026] (13:50:12) Zip packs (human: "Ensure that packs can be loaded from a ZIP file.").
  `resources.path` names a directory or a `.zip`; `PackDir` reads through `PackSource`, so the
  manifest, tables, binout, path index, name index and `read_scripts` work from either. The zip
  side (`archive.rs`) refuses entry names leaving the root, symbolic link entries, duplicate
  names and entries past `MAX_ENTRY_BYTES` (256 MiB, checked declared and streamed), and finds
  the pack at the root or under one top-level folder. `ResourcePack::scripts_root()` is gone;
  019's `preload` takes `read_scripts`' sources. Every new test was seen failing against
  `todo!()` stubs first; the zips are built by the tests. `the_real_pack_loads_without_errors`,
  release build, warm cache, second of two runs: the 7.2.0 directory loads in 0.37 s and reads
  44,504 scripts (175.7 MB) in 0.46 s; its zip (105 MB, built by 018's `build --zip`) loads in
  0.49 s and reads the same 44,504 scripts and bytes in 0.57 s. Gate passes. 030's wiring
  (`ScriptCache::preload(pack.scripts_root())`, `GameError::Scripts(LuaError)`) is stale and
  left to its owner, and so is 001's "reads a pack directory" line.
- [11-16-2026] (14:06:23) Review fixes. A crafted zip could still pin memory: `read_scripts` holds
  every script and only each entry was capped. Open now sums every declared size and refuses a
  total past `MAX_PACK_BYTES` (2 GiB, agent); a read stops one byte past its entry's declared size
  and no longer reserves a buffer from it. Entries refused at open are named without the
  top-level folder. New tests `a_zip_whose_entries_declare_more_than_the_pack_cap_is_refused` and
  `two_raw_names_that_decode_to_one_are_refused`, the cap test renamed to
  `an_entry_past_the_cap_or_its_declared_size_is_refused`, and the name and link tests run under
  a folder too; each new assertion was seen failing first. The `ResourcePack` sketch drops
  `scripts_root`. `the_real_pack_loads_without_errors`, release build, warm cache, second of two
  runs: the directory loads in 0.33 s and reads 44,504 scripts in 0.46 s; the zip loads in 0.51 s
  and reads them in 0.69 s. Gate passes. 030 gets a progress note naming the removed APIs.
- [11-16-2026] (14:19:18) Final critique fixes. `ResourcePack::load_from(&PackDir, &[Area])` lets
  the game server open the pack once for tables and scripts; `load` opens and delegates, so 017,
  018 and 022 keep their wiring, and 030's interface lines now name the current APIs.
  `a_zip_entry_past_the_cap_or_its_declared_size_is_refused_on_read` covers the entry cap through
  `PackDir::read`, seen failing with the cap bypassed; an under-declared entry stops at the
  crate's own size check (`InvalidData`), so rule 3 says so. The pack-wide size, layout and
  validation rules stay as designed and the reader section now says they cover every zip entry.
  Open questions added for 001's "pack directory" line and 019's dev-dependency. Release build,
  second of two runs: the directory loads in 0.38 s and reads 44,504 scripts in 0.51 s; the zip
  loads in 0.49 s and reads them in 0.60 s. Gate passes.
- [11-17-2026] (16:13:46) Format 2 (018). `PACK_FORMAT = 2`, so a format 1 pack is refused; the manifest test
  rejects formats 1 and 3, and the fixture is format 2 with no `convention` index entry. `load`
  reads the path index only for an area that needs it (017). `the_real_pack_loads_without_errors`,
  release build, on the rebuilt 7.2.0 pack: the directory loads in 0.44 s and reads 44,504
  scripts in 2.76 s (cold cache, a heavily loaded machine); the zip loads in 0.52 s and reads them
  in 0.65 s. Gate passes. 019's pack test fails with 1,174 group extraction errors on this pack
  and, identically, on the format 1 pack it replaced; it reads only `Scripts/`, which format 2 did
  not change.
- [11-17-2026] (19:58:00) Review fixes. The fixture holds the two binout files its
  `Index/PathHash.json` names. `the_real_pack_loads_without_errors` also checks a Traveler
  `_unknown/` config and `BinOutput/Quest/7022.json`, fails on the previous pack and passes on the
  rebuilt directory (0.92 s) and zip (0.49 s). 019's pack test still fails with 1,174 group
  extraction errors on both packs. Gate passes.
- [11-19-2026] (00:04:16) Human answers applied (`chore/m2-sweep-small-gaps`): `read_scripts` reads
  a pack without `Scripts/` as no scripts with a `warn!`, and so does `read_scene_meta_scripts` for
  a missing `Scripts/Scene/` (agent pick: the game's start then refuses on the missing scene 3
  layout, which names the problem); both tests were seen failing on the old error first. The real
  pack tests here and in 019, 048, 053 and 055 are gated on `OPEN_SHEN_TEST_PACK` alone, with a skip
  line and no `#[ignore]`; all pass against the 7.2.0 directory. `open-shen-lua` takes this crate as
  a dev-dependency so its pack test reads through `read_scripts`.
- [11-19-2026] (00:41:05) Review fixes: 053's catalogue pack test reads through `read_scripts`
  instead of walking a directory. `cargo test --workspace` with `OPEN_SHEN_TEST_PACK` set to the
  7.2.0 zip: 3,195 passed, 0 failed; the catalogue test counts 328 functions and 246,783 calls
  from the directory and the zip alike.
- [11-19-2026] (00:37:06) Second review fixes: `PackDir::read` stays `pub(crate)`, world-gadget's
  `missing_chest_drops` example reads `Server/DropSubTable.json` through `read_rows` with
  `Presence::Optional`, and 053's catalogue pack test fails when it reads no `Scene/`, `Common/`,
  `Gadget/` or `Quest/` script, since `read_scripts` now returns an empty list for a pack without
  `Scripts/`. The regenerated chest lists are byte-identical from the 7.2.0 directory and zip.
- [11-19-2026] (21:57:00) `PackError::Entry { path, key, message }` added for a bad entry of a keyed JSON file (an
  object with no row index), displayed as `{path}: {key}: {message}`; 044's ability group loader
  is its first user.
- [11-28-2026] (09:57:37) Coverage sweep of the 2 open items against main
  (`docs/plan-sweep-small-plans`). No GAP, so no code changed.
  - STALE, the 2 `**In-game:**` items of the Tests list: copies of the checks `docs/CATALOGUE.md`
    holds under PLT-165, where their state lives (both unticked; none was run in this task). The
    list now names the catalogue feature.
- [12-24-2026] (18:30:00) A faster start on `fix/faster-start`. On hosts with network storage the game spent
  about 50 s between its tables and its first quest script: 57,592 scripts, read one after another.
  - `read_scripts` reads a directory's files on 32 threads, a zip's on one, as it unpacks one entry at a time.
    The game reads them while `ResourcePack::load_from` runs.
  - `list` takes a file's type from the directory listing and asks the file only for a symbolic link.
  - `scene_meta_scripts` picks the scene scripts from what `read_scripts` returned, in place of
    `read_scene_meta_scripts` and its second read.
  - Release build, 4 cores, median of three runs: 6.1 s to 5.2 s with every file cached, 8.4 s to 5.8 s with
    the page cache dropped. With 0.85 ms added per opened file, as network storage has it, 67.6 s to 12.1 s.
    Peak memory rises by about 110 MB, the scripts held beside the tables.
  - Left as it is: the areas read their own small files one at a time, 9 s with that delay.
  Tests `many_scripts_read_side_by_side_keep_their_own_source`,
  `a_script_that_vanishes_after_the_listing_fails_the_read_by_its_name` and
  `a_linked_folder_or_file_is_listed_like_its_target`.
- [12-25-2026] (04:20:00) The areas' own small files side by side too, on `fix/faster-tables`. Each area read and
  parsed its files, about 15,000 in all, one after another, over a minute with cold pages and slow storage simulated.
  - `PackDir::side_by_side` runs a read over many names on up to 32 threads and keeps their order. `read_scripts`,
    `read_dir` and the new `read_each` go through it, so a folder still reports every bad file.
  - The ability, talent, ability group, scene script JSON and card game loaders use it, and so does the second
    read of the ability folders for their `SGV_` keys.
  - Single runs on a busy machine, 4 cores: with 0.85 ms added per opened file and cold pages the tables take
    9.8 s for 75.7 s. With every file cached there is no gain (3.3 s for 2.5 s, load 64 against 34).
  - Open: peak memory in that cached run was 1,650 MB for 1,260 MB, as up to 25 areas start 32 threads each.
    One reader per 256 files should bring most of it back; that and quiet, repeated timings are still to do.
