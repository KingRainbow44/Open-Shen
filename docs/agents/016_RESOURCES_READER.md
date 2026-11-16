# Human - Resources Reader

"Own resource pack repo"

"External path, tool in pack repo"

---

# Agent - Resources Reader

## Scope

The reading half of `crates/open-shen-resources`: finding and validating a pack directory,
pinning the pack format version, reading JSON files with file-level error context, deciding what
loads at startup and what loads later, the startup time and memory budgets, and the decision on
hot reload.

Left to other plans: the row structs, the `Table` lookup type, the path hash index and the
formulas (`017_RESOURCES_TABLES`); the pack layout as produced, the build tool and the overlay
format (`018_RESOURCE_PACK`); Lua script loading and group script extraction (`019_LUA`); the
ECS resource wrapper (`020_ECS_CORE`).

## Depends on

- `018_RESOURCE_PACK`: the on-disk format this reader pins (format 1).
- `017_RESOURCES_TABLES`: `Area`, the per-area table structs (`SceneTables`, `AvatarTables`, ...)
  and their `load` functions, which call the helpers defined here.
- `022_SERVER_FACADE`: embeds `ResourcesConfig` as the `[resources]` config section.
- Consumers: 020_ECS_CORE and 030_GAME_RUNTIME hold `open_shen_resources::ResourcePack` in
  `Arc`, wrapped by 020's `GameData`.
- External crates: `serde`, `serde_json`, `toml` (1.2.1 on crates.io, 2026-11-16), `thiserror`,
  `tracing`. No `rayon`: `std::thread::scope` covers the parallelism needed (agent).

## Design

### Module layout

```
crates/open-shen-resources/src/
  lib.rs          ResourcePack, re-exports
  config.rs       ResourcesConfig
  manifest.rs     PackManifest, PACK_FORMAT
  pack.rs         PackDir: root path, relative paths, file reads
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
  Scripts/                        Lua sources, read by open-shen-lua, never by this crate
  Server/<Table>.json             Open Shen overlay tables
  Server/<Area>/<Kind>/*.json     overlay directories, one object per file (018), read with
                                  read_dir (Server/Gcg/Skill/ for 076)
```

Anything else in the directory is ignored. Paths in errors are always relative to the pack root.

### Configuration

```rust
#[derive(Clone, Debug, Deserialize)]
pub struct ResourcesConfig {
    pub path: PathBuf,          // `resources.path`, a version folder of the pack repo
}
```

No other knobs (agent). Thread count follows `std::thread::available_parallelism`.

### Manifest and format pin

```toml
# pack.toml, written by the build tool (018)
[pack]
format = 1
format_minor = 0
client_version = "7.2.0"
built_at = "2026-11-16T00:00:00Z"
builder = "open-shen-pack 0.1.0"
```

```rust
/// Pack format major this reader understands; bump together with 018's spec.
pub const PACK_FORMAT: u32 = 1;

#[derive(Clone, Debug, Deserialize)]
pub struct PackManifest {
    pub format: u32,
    pub format_minor: u32,
    pub client_version: String,
    pub built_at: String,
    pub builder: String,
}
```

Rules: `format != PACK_FORMAT` refuses to start (`PackError::Format`). Any `format_minor` is
accepted, because a minor bump only adds files or fields (018's rule), and serde ignores unknown
fields. `client_version` is logged at `info!` and exposed as `ResourcePack::client_version()`; it is
not checked against the protocol versions the gate supports, since several client versions share
one pack (agent).

### Reading JSON

```rust
// pack.rs
pub struct PackDir { root: PathBuf, manifest: PackManifest }

impl PackDir {
    pub fn open(config: &ResourcesConfig) -> Result<Self, PackError>;
    pub fn root(&self) -> &Path;
    pub fn scripts_root(&self) -> PathBuf;              // handed to open-shen-lua
    pub fn exists(&self, relative: &str) -> bool;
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

Files are read whole with `std::fs::read` and parsed with `serde_json::from_slice`. No
memory-mapping: a parsed table is far smaller than its file and the bytes are dropped right after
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


### Loading strategy

```rust
// load.rs
pub struct ResourcePack { /* manifest, scripts_root, path_hashes, an Option<...Tables> per Area */ }

impl ResourcePack {
    /// Blocking; call from `spawn_blocking` in async code.
    pub fn load(config: &ResourcesConfig, areas: &[Area]) -> Result<Self, LoadError>;
    pub fn client_version(&self) -> &str;
    pub fn scripts_root(&self) -> &Path;
    pub fn path_hashes(&self) -> &PathHashIndex; // 017, empty until `load` reads it (017)
    pub fn scene(&self) -> &SceneTables;     // one accessor per Area, defined by 017
}
```

1. `PackDir::open`: directory exists, `pack.toml` parses, format matches.
2. One scoped thread per requested `Area` (`std::thread::scope`); each area loads its files in
   order and builds its tables. Areas never read each other's tables during this step. `load`
   does not read `Index/PathHash.json` into 017's `PathHashIndex` slot yet: which loads need it is
   an open question of 017.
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
| `Index/PathHash.json` | startup | needed to resolve binout references |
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
- `the_real_pack_loads_without_errors` (runs only when `OPEN_SHEN_TEST_PACK` names a pack;
  reported as not run otherwise; prints the elapsed time)

In-game checks (recorded on the `load.rs` entry of `crates/open-shen-resources/src/INDEX.md`):

- [ ] **In-game:** start the game server with `resources.path` at a 7.2 pack, log in; the server
  log shows the load line with an elapsed time under 5 s and the avatar spawns in Mondstadt.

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
- [ ] `the_real_pack_loads_without_errors`, run once against a pack built by 018.
- [x] Create `crates/open-shen-resources/INDEX.md` and `crates/open-shen-resources/src/INDEX.md`,
  the in-game item on the `load.rs` entry.
- [x] Full gate.

## Open questions

None.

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
