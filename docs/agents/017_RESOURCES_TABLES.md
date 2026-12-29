# Human - Resources Tables

"Own resource pack repo"

"External path, tool in pack repo"

"World first"

---

# Agent - Resources Tables

## Scope

The typed half of `crates/open-shen-resources`: how excel tables, binout configs and `Server/`
overlay tables become Rust types, the lookup API, how the tables reach game logic without a
global, which crate defines which table, the hand-written versus generated decision, the table
list per milestone, and pure formulas over tables.

Left to other plans: reading files, errors, eager loading (`016_RESOURCES_READER`); scene, block,
group and quest script configs, which come out of a Lua state and are defined in
`open-shen-lua` (`019_LUA`); the field-level shape of ability configs (`044_WORLD_ABILITY_RUNTIME`,
`045_WORLD_ABILITY_ACTIONS`); the ECS resource that wraps `Arc<ResourcePack>` (`020_ECS_CORE`);
pack normalisation (`018_RESOURCE_PACK`).

## Depends on

- `016_RESOURCES_READER`: `PackDir`, `read_rows`, `read_json`, `read_dir`, `Presence`, `PackError`,
  `ResourcePack::load`.
- `032_GAME_SEAM`: calls `drop::roll` (signature reconciled below).
- `003_TYPES`: `ItemCount`, `AvatarId`, `ItemId` (one space for materials, weapons,
  relics), `SceneId`, `MonsterId`, `GadgetId`, `NpcId`, `QuestId`, `MainQuestId`, `TalkId`,
  `DungeonId`, `SkillDepotId`, `SkillId`, `RewardId`, `DropId`, `PointId`; enums `FightProp`,
  `ElementType`, `WeaponType`, `ItemType`, `SceneType`; math `Vec3`. Ids are
  `#[serde(transparent)]`; enums derive `Deserialize` from the excel string names
  (`FIGHT_PROP_BASE_HP`) with a `#[serde(other)] Unknown` variant, behind a `serde` feature of
  `open-shen-types`.
- `020_ECS_CORE`: `GameData(pub Arc<ResourcePack>)`, the `bevy_ecs` `Resource` every world gets.
- `019_LUA`: script config structs.
- `018_RESOURCE_PACK`: the path index (format 2: no convention fallbacks), the name index files
  (`Index/Names/<LANG>.json`), and the 7.2 binout rename table (`LevelEntity`,
  `ConfigGlobalCombat`) applied when the pack is built, and the scene point arrays it writes to
  `BinOutput/Scene/PointArray`.

## Design

### Ownership: resources defines every data table (agent)

Every excel, binout and overlay table struct lives in `open-shen-resources`, and logic crates
only read them:

- a table is parsed once even when four crates read it (`MaterialExcelConfigData` is read by
  items, shop, craft and quests);
- logic crates never see a file path, JSON or serde, so their tests build tables in memory;
- cross-table references are checked in one place (016's validation pass);
- the alternative, each logic crate registering its own tables, needs either an upward dependency
  or a registration trait implemented by every crate, plus a second loading path.

The one exception is script configs (019): they are produced by running Lua, and keeping mlua out
of this crate keeps the card game engine and `multi`, which read tables, free of a C Lua build.

A compose-your-own feature outside this repository reads its own `Server/` files with the public
`PackDir` helpers and inserts its own ECS resource.

### Module layout

```
crates/open-shen-resources/src/
  table.rs              Row, Table, MultiTable
  area.rs               Area, per-area table structs and their load functions
  index.rs              PathHash, PathHashIndex
  names.rs              NameIndex, NameKind, NameMatch, Lang (Index/Names, 018)
  excel/avatar.rs       AvatarRow, AvatarSkillDepotRow, AvatarSkillRow, AvatarCurveRow, ...
  excel/weapon.rs, excel/scene.rs, excel/monster.rs, excel/gadget.rs, excel/item.rs,
  excel/quest.rs, excel/dungeon.rs, ...   one file per family, added by the plan needing it
  excel/item.rs         MaterialRow, ConstValues, SpeedLimits, ...
  binout/avatar.rs      AvatarConfig (BinOutput/Avatar)
  binout/scene_point.rs ScenePoints, ScenePoint (BinOutput/Scene/Point)
  binout/world_area.rs  WorldAreaShapes, AreaPolygon (BinOutput/Scene/WorldArea, 039)
  binout/scene_point_array.rs  ScenePointArrays, PointArray, PlatformPoint
                        (BinOutput/Scene/PointArray, 041)
  binout/scene_route.rs SceneRoutes, SceneRoute, RouteWaypoint (BinOutput/LevelDesign/Routes, 048)
  binout/gadget.rs, binout/monster.rs, binout/level_entity.rs, binout/quest.rs
  binout/ability.rs     container only; config shape owned by 044
  server/drop.rs, server/gacha.rs, ...    overlay tables (018 format)
  formula/prop.rs       base fight props from curves and promotes
```

### Row conventions

```rust
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AvatarRow {
    pub id: AvatarId,
    pub skill_depot_id: SkillDepotId,
    pub weapon_type: WeaponType,
    pub initial_weapon: ItemId,
    pub hp_base: f32,
    pub attack_base: f32,
    pub defense_base: f32,
    pub critical: f32,
    pub critical_hurt: f32,
    pub prop_grow_curves: Vec<PropGrowCurve>,   // [{type, growCurve}]
    pub avatar_promote_id: u32,
    pub combat_config_hash: PathHash,
}
```

1. `default` on every struct: the dump omits fields whose value is the default (verified: row 3,733
   of `MonsterExcelConfigData` has no `defenseBase`), so absence means zero, empty or false.
2. Only fields a plan uses are declared; serde skips the rest, which is also what keeps parsing at
   typed speed (016).
3. Field names are the deobfuscated camelCase names. A field that is still an 11-letter
   obfuscated key in the dump is declared once 018's name map names it; the plan that needs it
   asks 018 for the entry, which is recovered through its 3.4 name and analysis of the 7.2 client,
   and until then the consumer runs on its configured fallback value rather than stopping.
4. A row whose key is the type's default (id 0) is logged at `warn!` and dropped, unless its row
   type sets `Row::ZERO_KEY_VALID` (`AchievementGoalExcelConfigData`, whose first row is goal 0,
   067).
5. Enums from `open-shen-types` deserialize from the string forms; unknown strings become
   `Unknown`, so a new client value never fails a load. Each area's `load` counts the `Unknown`
   values in the enum fields it declares and logs one `warn!` per file and field with the count
   (`AvatarExcelConfigData.json: weaponType: 3 unknown values`); 018's `schema` shows the strings.
6. 64-bit hashes are JSON numbers in the pack (018 normalises AstaPS-Resource's strings).

### Lookup API

```rust
// table.rs
pub trait Row {
    type Key: Copy + Ord + Debug + Default;
    /// True for tables where key 0 is a real row; rule 4 then keeps it.
    const ZERO_KEY_VALID: bool = false;
    fn key(&self) -> Self::Key;
}

/// Rows sorted by key; lookup is a binary search, no hash map, no global.
pub struct Table<R: Row> { rows: Box<[R]> }

impl<R: Row> Table<R> {
    /// Sorts, rejects duplicate keys with the file and row named.
    pub fn from_rows(path: &str, rows: Vec<R>) -> Result<Self, PackError>;
    pub fn get(&self, key: R::Key) -> Option<&R>;
    pub fn contains(&self, key: R::Key) -> bool;
    pub fn iter(&self) -> std::slice::Iter<'_, R>;
    pub fn len(&self) -> usize;
}

/// Several rows per key (promote levels of one promote id), each group kept in file order.
pub struct MultiTable<R: Row> { rows: Box<[R]> }

impl<R: Row> MultiTable<R> {
    /// Drops key-0 rows by rule 4, naming the file.
    pub fn from_rows(path: &str, rows: Vec<R>) -> Self;
    pub fn get(&self, key: R::Key) -> &[R];
}
```

Composite keys are tuples or small structs (`(u32 /* promote id */, u32 /* promote level */)`).
Binary search over a sorted slice is used instead of a `HashMap` (agent): one allocation per
table, deterministic iteration order, and at 31,682 gadget rows a lookup is 15 comparisons.

### Areas and how logic gets the tables

```rust
// area.rs
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Area { Avatar, Weapon, Item, Scene, Monster, Gadget, Npc, Ability, Drop, Quest, Dungeon,
                Tower, Shop, Gacha, Achievement, Activity, Home, Gcg, Names }

impl Area { pub const ALL: [Area; 19] = [/* ... */]; }

pub struct AvatarTables {
    pub avatars: Table<AvatarRow>,
    pub skill_depots: Table<AvatarSkillDepotRow>,
    pub skills: Table<AvatarSkillRow>,
    pub curves: Table<AvatarCurveRow>,          // key: level
    pub promotes: MultiTable<AvatarPromoteRow>, // key: avatar promote id
    pub player_levels: Table<PlayerLevelRow>,
    pub open_states: Table<OpenStateRow>,
    pub costumes: Table<AvatarCostumeRow>,
    pub level_locks: Table<LevelLockRow>,       // key: world level, 0 included
    pub profile_pictures: Table<ProfilePictureRow>,
    pub overflow_transforms: Table<OverflowTransformRow>, // key: the overflowing item
    pub hero_entities: Table<AvatarHeroEntityRow>,
    pub proud_skills: Table<ProudSkillRow>,     // key: proudSkillId
    pub talents: Table<AvatarTalentRow>,        // key: talentId
    pub configs: HashMap<AvatarId, AvatarConfig>, // M3, BinOutput/Avatar
}

impl AvatarTables {
    pub(crate) fn load(pack: &PackDir) -> Result<Self, Vec<PackError>>;
}
```

`ResourcePack` (016) holds one `Option<...Tables>` per area and one accessor per area. Each area
struct has public fields and a public constructor path through `Table::from_rows`, and
`ResourcePack::for_tests(client_version)` plus one `set_<area>(tables)` per area lets logic crates
build exactly the rows a test needs (agent).

The game server builds one `Arc<ResourcePack>` at startup and every world task inserts a clone as
the ECS resource `GameData` (020). Systems read `Res<GameData>`; plain functions take
`&ResourcePack` or the table they need. There is no static, no `OnceLock` and no lazy global: two
servers in one process (the all-in-one binary, tests) can hold different packs.

### Binout configs

- **Entity configs** (`BinOutput/Avatar/ConfigAvatar_*.json`, `BinOutput/Monster/*.json`,
  `BinOutput/Gadget/*.json`): avatar files are one config each; gadget files are maps from config
  name to config. They are resolved from excel rows through `combatConfigHash` or `jsonName`:

  ```rust
  /// 64-bit path hash the client uses for config file names and excel references.
  #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
  #[serde(transparent)]
  pub struct PathHash(pub u64);

  /// One entry of `Index/PathHash.json`; its `source` field is not read.
  #[derive(Debug, Deserialize)]
  pub struct PathHashRow { pub hash: PathHash, pub path: String }

  pub struct PathHashIndex { by_hash: Table<PathHashRow> }
  impl PathHashIndex {
      /// Rejects a duplicate hash, naming `Index/PathHash.json`.
      pub fn from_rows(rows: Vec<PathHashRow>) -> Result<Self, PackError>;
      pub fn path(&self, hash: PathHash) -> Option<&str>;
      pub fn len(&self) -> usize;
      pub fn is_empty(&self) -> bool;
  }
  ```

  The index has its own `ResourcePack` slot, not an area. `load` reads `Index/PathHash.json` into
  it, on a thread of its own, only when a requested area resolves binout through it (human:
  "path-hash index read only when a requested area needs it; missing file is an error only for
  those areas"):

  ```rust
  impl Area {
      /// Its excel rows name binout configs by path hash, so its load reads `Index/PathHash.json`.
      pub(crate) const fn reads_path_hashes(self) -> bool {
          matches!(self, Self::Avatar | Self::Monster)
      }
  }
  ```

  Avatar (its `BinOutput/Avatar` configs, M3) and Monster (`BinOutput/Monster`, M2) are the
  areas whose entity configs this plan resolves by `combatConfigHash`; gadgets go by `jsonName`
  and scene points by their `scene<N>_point.json` file names. A load whose areas all answer
  false (`multi`'s `&[Area::Gcg, Area::Item]`, an empty list) leaves the slot empty and never
  opens the file; a load with such an area fails on a missing or broken file, naming
  `Index/PathHash.json`, with the area errors. `set_path_hashes` replaces the slot with an index
  built by `from_rows`.

  Every 7.2.0 monster and avatar `combatConfigHash`, and every avatar `manekinJsonConfigHash`,
  resolves through 018's format 2 index to the config file of that hash: a named file hashed by
  its path, a hash-named file, or one copied from the dump's `_unknown/`. No loader resolves one
  yet; the two areas read the index already, so a pack without it fails their load (human: "Keep
  Avatar + Monster now"). The reader never guesses a name, and the pack carries no
  convention stand-ins. Two row rules live here: a monster's
  weapon is the equip gadget whose `itemJsonName` is `Default_MonsterWeapon`, and an
  `EquipAffixExcelConfigData` row's level is `affixId - id * 10 + 1` (1 when `affixId < id * 10`).
- **Obfuscated binout keys.** In 7.2 every key of the 66 `BinOutput/LevelEntity` files except
  `$type` is an obfuscated 11-letter name, and `Common/ConfigGlobalCombat.json` `defaultAbilities`
  carries three obfuscated lists (`IJAKKGBINDD` holds the `TeamAbility_*` names). The per-version
  rename table for these keys lives in the resource pack (018, agent) and is applied when the pack
  is built, so serde here reads plain names, with a serde alias only for a key a pack can still
  carry hidden: 018's 7.2 table names `IJAKKGBINDD` `defaultTeamAbilities` and `ECKEKIALKKH`
  `nonHumanoidMoveAbilities`, both read by name with no alias, and `DGMMHCBBEJK`
  `evaluateGlobalValueAbilities`, read by name and by alias for packs built before that row.
  `LevelEntity` has no table; its three ability lists read by alias (`level_entity.rs`).
  Starlight (kitkat-multiverse)'s per-field 7.0 fallback names show the same need; they do not
  occur in 7.2. One plain key is
  misspelt in the client data and is read as spelt: `defaultAbilities.monterEliteAbilityName` (value
  `MonsterEliteAbility`).
- **Scene points** (`BinOutput/Scene/Point/scene<N>_point.json`): `{ points: { "<id>": { "$type":
  ..., pos, rot, tranPos, ... } } }`. `$type` is a field, `kind: ScenePointKind`, with
  `#[serde(other)] Other` as its default, not `#[serde(tag = "$type")]`: a few 7.2 points carry
  no `$type`. Vectors omit zero components, so `Vec3` deserializes with field defaults. The
  `type` key is `point_type: ScenePointType` (`NORMAL`, `TOWER`, `PORTAL`, else `Other`, default
  `NORMAL`) and `unlocked` is the official `SceneJsonConfig::unlocked_point_set` flag;
  `ScenePointKind::is_trans_point` names the official `SceneTransPoint` classes.
- **Scene point arrays** (`BinOutput/Scene/PointArray/scene<N>_point_array.json`, 018 step 5):
  the routes 041's point-array moves follow, the official `JsonConfigMgr::findScenePointArray`
  lookup by scene and array id. The file stem gives the scene.

  ```rust
  pub struct ScenePointArrays { by_scene: BTreeMap<SceneId, Table<PointArray>> }
  impl ScenePointArrays {
      pub fn get(&self, scene: SceneId, point_array_id: u32) -> Option<&PointArray>;
  }

  #[derive(Debug, Default, Deserialize)]
  #[serde(rename_all = "camelCase", default)]
  pub struct PointArray { pub point_array_id: u32, pub platform_point_list: Vec<PlatformPoint> }
  impl PointArray { pub fn point(&self, point_id: u32) -> Option<&PlatformPoint>; }

  #[derive(Debug, Default, Deserialize)]
  #[serde(rename_all = "camelCase", default)]
  pub struct PlatformPoint { pub point_id: u32, pub position: Vec3, pub rotation: Vec3,
                             pub velocity: f32, pub time: f32, pub rot_axis: Vec3,
                             pub rot_speed: f32, pub arrive_range: f32, pub is_reach_event: bool }
  ```

  `PointArray`'s key is `point_array_id`; a duplicate id within one scene fails the load as any
  table does. Points keep file order. `time` to `is_reach_event` are the fields 048's
  `SetPlatformPointArray` route reads (official `PlatformRoute::initByPointArray`).
  `ScenePointArrays::insert(path, scene, arrays)` adds one scene's file, and the folder is
  optional: a pack without it loads the arrays empty (formats before 1.1).
- **Scene routes** (`BinOutput/LevelDesign/Routes/scene<N>[_<x>_<y>]_routes.json`, 018, human:
  "seed the scene route config"): the routes 048's `Config` platforms follow, official
  `JsonConfigMgr::findSceneRouteConfig` by scene and route id. Each block file is `{ sceneId,
  routes }` (official `loadSceneRoute` reads every `routes` file of a scene into one map), so the
  scene comes from `sceneId`, not the file name.

  ```rust
  pub struct SceneRoutes { by_scene: BTreeMap<SceneId, Table<SceneRoute>> }
  impl SceneRoutes { pub fn get(&self, scene: SceneId, route_id: u32) -> Option<&SceneRoute>; }
  pub struct SceneRoute { pub local_id: u32, pub route_type: SceneRouteType, pub is_forward: bool,
                          pub points: Vec<RouteWaypoint>, pub is_simulate_temp_route_by_time: bool }
  pub enum SceneRouteType { OneWay, Reciprocate, Loop }
  pub struct RouteWaypoint { pub pos: Vec3, pub wait_s: f32, pub target_velocity: f32,
                             pub has_reach_event: bool, pub reach_stop: bool }
  ```

  Defaults as official `ConfigRoute`: `OneWay`, `isForward` true. A route id twice in one scene
  fails the load (official logs it as a config error); an unknown `type` fails the file. The
  folder is optional (formats before 2.1); a pack without it loads no routes with a warning, since
  every `Config` platform is then `UnknownRoute` and none moves (agent: warn only, no fallback; the
  question is open in 048).
- **World area shapes** (`BinOutput/Scene/WorldArea/scene<N>_worldArea.json`, 039): `{
  level1Areas: [{ level1Area: { id1, polygonData: { roadPoints: [{x, z}] } }, level2Areas }] }`,
  or `[]` for a scene without areas. Only the level 1 polygons are read, as official
  `loadWorldAreaJsonConfig` does; `level2Areas`, `minArea` and `maxArea` are not.

  ```rust
  /// `SceneTables::world_area_shapes`, by the scene of the file name; read through a private
  /// file shape, and an `id1` twice in one file fails the load as official's does.
  pub struct WorldAreaShapes { pub level1: BTreeMap<u32 /* areaID1 */, AreaPolygon> }
  pub struct AreaPolygon { pub road_points: Vec<Vec3> }
  impl AreaPolygon {
      /// Official `isInSimplePolygon` on x and z, not the 0.001-slack strip test of area checks.
      pub fn contains(&self, pos: Vec3) -> bool;
  }
  ```

  `contains` is the even-odd test of official `isInSimplePolygon`. Official
  `checkPointInLevel1Area` instead runs `InteriorCheckablePolygon::isPointInsidePolygon`, a strip
  search with a 0.001 tolerance, over polygons `initByPointVec` builds at load (a failed build
  fails official's load). The two agree away from edges and vertices; neither the strip test nor
  that load check is ported.

  The directory is optional (agent): a pack without it loads the map empty, since only 039's
  `area_polygon_check`, off by default, reads it. The map is loaded with the rest of the `Scene`
  area; the switch lives in the game's config, which `load` does not see. The 7.2.0 pack has 16
  files, 9 with areas; scene 3 has 49 level 1 shapes, and 18 of its `LEVEL_1` rows (51, 52, 54 to
  61, 70 to 77) have none.
- **Polymorphic configs** (abilities, actions, mixins, predicates): the same `$type` rule. A
  variant the server does not implement deserializes to `Other` and is counted, never an error.
  Ability files are lists of `{ "Default": ConfigAbility }`; `binout/ability.rs` loads them into
  `HashMap<String /* abilityName */, Arc<ConfigAbility>>` and 044 defines `ConfigAbility`.
- **Quest configs** (`BinOutput/Quest/<main quest id>.json`): one main quest with its `subQuests`.
  The 7.2.0 dump names 126 main quests (7022 and up) only by path hash; 018's build writes each
  under its inner `id` (human: "Pack tool renames them to <id>.json"), so every main quest is read
  by id and none through `Index/PathHash.json`.

### Name index (`names.rs`)

034's commands take a name wherever they take an item, monster, gadget, avatar, quest or scene
id. `Area::Names` loads the per-language files 018 builds into `Index/Names/<LANG>.json`; the
server never reads a `TextMap` itself.

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum NameKind { Item, Monster, Gadget, Avatar, Quest, Scene, #[serde(other)] Unknown }

/// The text map languages of the 7.2 client; the file suffix is the upper-case name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Lang { Chs, Cht, De, En, Es, Fr, Id, It, Jp, Kr, Pt, Ru, Th, Tr, Vi }

pub enum NameMatch { One(u32), Many(Vec<(u32, String)>), None }

pub struct NameIndex { by_lang: BTreeMap<Lang, LangNames> }
/// `entries` sorted by normalised name, then id; `by_id` indexes them by kind, id, then name.
struct LangNames { entries: Box<[NameEntry]>, by_id: Box<[usize]> }
pub struct NameEntry { pub kind: NameKind, pub id: u32, pub name: Box<str>, key: Box<str> }

impl NameIndex {
    pub fn lookup(&self, kind: NameKind, lang: Lang, text: &str) -> NameMatch;
    /// The id's least name in `lang` by string order; `None` for an id or language without one.
    pub fn name(&self, kind: NameKind, lang: Lang, id: u32) -> Option<&str>;
    pub fn has(&self, lang: Lang) -> bool;
}
```

`name` is the id-to-name direction 024's wish pages need. Each language also keeps its entries
keyed by kind and id, sorted when the index is built, since neither the file (018 sorts by the kind
string) nor `from_rows`' input follows `NameKind`'s order; an id with several names gives the least
of them in plain string order (agent). The caller picks its fallback language; `name` never tries
another.

`lookup` normalises the text and every name the same way (lower case, runs of whitespace as one
space, trimmed). Entries of `kind` whose name equals the text win: one is `One`, several are
`Many`. With no exact fit, entries whose name starts with the text are tried the same way.
Nothing is `None`, and so is a language the pack lacks. A new kind is a minor pack format bump
(018), so rows of a kind this build does not know are dropped with one `warn!` per file, and a
pack with no language file at all logs one `warn!`. Fits that all name one id are `One`, even
when that id carries several fitting names. Otherwise `Many` lists every fitting name, sorted by
id and then name, so an id with two fitting names appears once per name; 034 decides how many to
show. A name shared by several ids (two material rows named alike) is `Many`, never a guess.

### Code generation versus hand-written structs (agent, accepted)

Hand-written. The 7.2 dump has 2,279 excel files, but only 140 are over 100 KB and the server
needs roughly 60 by M7 and perhaps 250 in total. Generating structs from JSON samples cannot
work well here: default-valued fields are omitted, so optionality cannot be inferred from a
sample; 8.6% of key occurrences are obfuscated; and generated structs with every field would parse
three to four times slower than structs declaring only used fields. Each plan adds the rows it
needs in the same change as the feature. To make that quick, 018's tool has
`schema <table>`, which prints every field seen with its JSON types and how many rows carry it.

### Tables per milestone

Verified present in animegamedata2 at 7.2 unless marked overlay. "Blocked" means no local source.

| M | Table | Source | Area |
|---|---|---|---|
| 1 | `AvatarExcelConfigData`, `AvatarSkillDepotExcelConfigData`, `AvatarSkillExcelConfigData`, `AvatarCurveExcelConfigData`, `AvatarPromoteExcelConfigData` | excel | Avatar |
| 1 | `WeaponExcelConfigData`, `WeaponCurveExcelConfigData`, `WeaponPromoteExcelConfigData` | excel | Weapon |
| 1 | `PlayerLevelExcelConfigData`, `OpenStateConfigData`, `AvatarFlycloakExcelConfigData`, `AvatarCostumeExcelConfigData`, `PlayerLevelLockExcelConfigData`, `ProfilePictureExcelConfigData`, `OverflowTransformExcelConfigData`, `AvatarHeroEntityExcelConfigData` (054) | excel | Avatar |
| 1 | `ProudSkillExcelConfigData`, `AvatarTalentExcelConfigData` (056) | excel | Avatar |
| 1 | `SceneExcelConfigData`; `BinOutput/Scene/Point`; `BinOutput/Scene/WorldArea` (039) | excel, binout | Scene |
| 1 | `WorldAreaConfigData`, `SceneTagConfigData`, `LevelTagExcelConfigData`, `WeatherExcelConfigData` (039) | excel | Scene |
| 1 | `ConstValueExcelConfigData`, as `ConstValues` | excel | Item |
| 1 | `Index/Names/<LANG>.json` (034) | built by 018 from the 7.2 text maps | Names |
| 1 | `Index/PathHash.json` | built by 018 | none: `ResourcePack`'s own slot, read when a requested area's `reads_path_hashes` is true |
| 2 | `GadgetExcelConfigData`, `GatherExcelConfigData`; `BinOutput/Gadget` | excel, binout | Gadget |
| 2 | `MonsterExcelConfigData`, `MonsterCurveExcelConfigData`, `MonsterDescribeExcelConfigData`, `AnimalDescribeExcelConfigData` (061), `MonsterAffixExcelConfigData`, `MonsterRelationshipExcelConfigData` (055's drop tag limit types); `BinOutput/Monster` | excel, binout | Monster |
| 2 | `NpcExcelConfigData`, `WorldLevelExcelConfigData` | excel | Npc, Scene |
| 2 | `DungeonChallengeConfigData` (047) | excel | Dungeon |
| 2 | `BinOutput/Scene/PointArray` as `ScenePointArrays` (048, 041) | binout, built by 018 from the 7.1-era scripts set | Scene |
| 2 | `BinOutput/LevelDesign/Routes` as `SceneRoutes` (048) | binout, 7.2 | Scene |
| 3 | `BinOutput/Ability`, `BinOutput/AbilityGroup`, `BinOutput/Talent`, `BinOutput/Common/ConfigGlobalCombat.json`; `BinOutput/Avatar` | binout | Ability, Avatar |
| 3 | `BinOutput/LevelEntity` | binout, read once 018's 7.2 rename table maps its keys | Ability |
| 3 | `TeamResonanceExcelConfigData`, `EquipAffixExcelConfigData` | excel | Avatar |
| 3 | `RewardExcelConfigData`; `MaterialExcelConfigData`, `ReliquaryExcelConfigData`, `HomeWorldFurnitureExcelConfigData` for `drop::roll`'s item check | excel | Drop, Item |
| 3 | `DropTable`, `DropSubTable`, monster and chest drop mappings | overlay; seed in AstaPS-Resource `Server/` (fan-made) | Drop |
| 4 | `MaterialExcelConfigData`, `ReliquaryExcelConfigData`, `ReliquaryMainPropExcelConfigData`, `ReliquaryAffixExcelConfigData`, `ReliquaryLevelExcelConfigData`, `ReliquarySetExcelConfigData` | excel | Item |
| 4 | `AvatarLevelExcelConfigData`, `WeaponLevelExcelConfigData`, `AvatarFettersLevelExcelConfigData` | excel | Avatar, Weapon |
| 4 | `AvatarExtraLevelExcelConfigData`, `AvatarWeaponSkinExcelConfigData`, `AvatarWeaponSkinGroupExcelConfigData`, `AvatarTraceEffectExcelConfigData` (056) | excel | Avatar |
| 5 | `MainQuestExcelConfigData`, `QuestExcelConfigData`, `ChapterExcelConfigData`, `TalkExcelConfigData` (two split files, merged by 018), `DailyTaskExcelConfigData`; `BinOutput/Quest` | excel, binout | Quest |
| 5 | `TriggerExcelConfigData`, the `TRIGGER_FIRE` ids (059) | excel | Scene |
| 6 | `BinOutput/Coop` (060) | binout | Quest |
| 7 | `DungeonExcelConfigData`, `DungeonEntryExcelConfigData`, `TowerFloorExcelConfigData`, `TowerLevelExcelConfigData`, `TowerScheduleExcelConfigData` | excel | Dungeon, Tower |
| 5 | `Server/DailyAttendanceConfig` (060) | overlay, optional, one object with built-in defaults | Quest |
| 7 | `Server/TowerScheduleOverride` (070) | overlay, optional, operator-written | Tower |
| 8+ | `ShopExcelConfigData`, `ShopGoodsExcelConfigData`; `AchievementExcelConfigData`; `GCG*` tables | excel | Shop, Achievement, Gcg |
| 8+ | `BinOutput/GCG` (074, 076); `BinOutput/Widget`, `BinOutput/WidgetNew` (072) | binout | Gcg (GCG), Item (widgets) |
| 8+ | `GachaBanner`, `GachaPool`, `GachaProbRule`, `GachaTokenDrop` (063) | overlay, seedable, no local source; rows carry no window, banner windows are operator calendar entries in multi (063, 036) | Gacha |
| 8+ | `Server/RoleCombatLevelFight`, `Server/RoleCombatRound` (082) | overlays, optional, server-only fights (079) | RoleCombat |

`DialogExcelConfigData` (93 MB) and `BinOutput/Talk` (57,643 files) are client presentation and
are not loaded.

### Rows and fields other plans declare

Each is added by the plan named, in its change, under the rules above; 018's name map entry is
named where the 7.2 key is obfuscated or absent (rule 3: until then the field reads its default).

- `GadgetChainRow` (`excel/gadget.rs`, 057) from `GadgetChainExcelConfigData` (11 rows in 7.2,
  plain keys): `chain_id` (`chainId`), `init_level`, `max_level` and `is_allow_lua_revise`, each
  0 or false when absent; `buffList` is not read. In `GadgetTables.chains`, keyed by chain id.
- Fish rows (`excel/fish.rs`, 048 and 069), optional, plain 7.2 keys: `FishPoolRow`
  (`FishPoolExcelConfigData`: `id`, `abilityGroup`, `teamAbilityGroup`, `maxNum`,
  `stockLimitList` of `{stockType, minNum, maxNum}`, `stockList`, `stockGuarantee` (stock id to
  count), `dailyLimitNum`, `dropIdList`, `excludeFish`, `cityId`), `FishRow` (`FishExcelConfigData`:
  `id`, `monsterId`, `initPose`, `attractRange`, `fleeRange`, `biteTimeout`, `rewardId`,
  `compoundId`, `fishCateId`, `itemId`), `FishStockRow` (`FishStockExcelConfigData`: `id`, `type`,
  `fishWeight`), `FishBaitRow` (`FishBaitExcelConfigData`: `id`, `featureList` of `{featureTag,
  weight, bonusRange}`, `poolIdList`) and `FishStockType` (`FISH_STOCK_TYPE_ANY`, `_DAY`,
  `_NIGHT`). In `GadgetTables` as `fish_pools`, `fish`, `fish_stocks` and `fish_baits`. The
  gadget config's `fishingZone` (`bornRadius`, `fleeRadius`) through `GadgetConfigs::fishing_zone`.
- `ConstValueExcelConfigData` through `ConstValues`: `CONST_VALUE_MOVE_SPEED_CHECK_PARAM` as
  `SpeedLimits` (039); `CONST_VALUE_RARE_GROWTH_PARAM` (056, 063; all slots);
  `CONST_VALUE_MATERIAL_ITEM_LIMIT`, `CONST_VALUE_WEAPON_ITEM_LIMIT`,
  `CONST_VALUE_RELIQUARY_ITEM_LIMIT` and `CONST_VALUE_FURNITURE_ITEM_LIMIT`, slots 0 and 1 (055);
  `CONST_VALUE_WEEKLY_BOSS_RESIN_DISCOUNT_PARAM`, all three slots (057);
  `CONST_VALUE_GADGET_INTERACT_CHECK_DISTANCE` slot 0 (5 in 7.2) and `CONST_VALUE_DISTANCE_CHECK`
  slots 0 and 1 (`[50, 900]` in 7.2), read through `u32_at` into 048's `InteractDistance`, which
  falls back to 50 m and 900 s when a slot is missing (048).
- `MonsterRow` (046) and `GadgetRow` (048): `vision_level` (`visionLevel`, set on 768 monster and
  6,770 gadget rows in 7.2) as the name string read, empty when absent, which means Normal.
  `VisionLevel` is 040's and sits above this crate, so 046, 048 and 049 (monster spawn) map the
  name with `VisionLevel::from_name`; `VISION_LEVEL_HALF_REMOTE` (64 gadget rows, no monster row)
  is 040's `HalfRemote`, at its inferred range and width.
- `GatherRow.save_type` (`saveType`, 159 of 763 7.2 rows): `GatherSaveType`, `None` when absent
  or unknown; 048 maps it to a refresh policy.
- `GatherRow.extra_item_ids` (`extraItemIdVec`, 6 of 763 7.2 rows): items granted one each with
  the row's item (048), empty when absent.
- `WeaponRow`: `rank_level` (`rankLevel`, 1 to 5 in 7.2), the weapon's star rarity (024; 063
  reads it too). 055's fields: `weapon_base_exp`, `skill_affix` (0 slots kept, as the depot id
  lists below), `awaken_costs`, `awaken_material`, `initial_lock_state`, `destroy_return_material`
  and `destroy_return_material_count` (the two lists pair by position), `destroy_rule`
  (`DestroyRule`); 7.2 has no `initialLevel`.
  `gadget_id` (`gadgetId`, set on every 7.2 row, 50011101 for 11101), the field weapon's
  `SceneWeaponInfo.gadget_id` (055).
- `RefreshPolicyRow` (`RefreshPolicyExcelConfigData`, area `Scene`, in `excel/scene.rs`, 046's
  `refresh_id` step): `id`, `type` (a `RefreshType`, which keeps 7.2's `REFRESH_WEEKlY` spelling;
  an unknown string is `Unknown`), `time` (`"14400;360000"`, parsed into sorted points as official
  `rewriteConfig`), and `RefreshPolicyRow::next_refresh(last, zone)`, official
  `getNextRefreshTimeAndRefreshInterval`. Tests: `refresh_policy_rows_read_their_time_points_sorted`,
  `an_interval_policy_refreshes_its_period_after_the_last_refresh`,
  `a_daily_policy_refreshes_at_the_next_time_point_of_the_local_day`,
  `a_weekly_policy_counts_its_points_from_monday`,
  `a_day_begin_interval_counts_whole_days_from_local_midnight`,
  `a_policy_without_a_known_type_or_points_never_refreshes`.
- `WorldSpawnRow` (`Server/WorldSpawns`, 018's overlay of Grasscutter's `Spawns.json` shape,
  key `(SceneId, GroupId)`): `scene_id`, `group_id`, `block_id`, `pos`, an optional `refresh_id`
  (`refreshId`, 046's policy for the group; none means its kills never come back) and `spawns` of
  `WorldSpawn { monster_id: Option<MonsterId>, gadget_id: Option<GadgetId>, config_id, level,
  pose_id, pos, rot }` (049; 046 reads it). The seed is `Spawns.json` only, `GadgetSpawns.json`
  left out for the fields `WorldSpawn` lacks (018). It is read only with 049's `[game.world]
  world_spawns` switch on (018, 049), so it is an area of its own, `Area::WorldSpawns`, which the
  game asks for only then (agent).
- `MaterialRow` (055, built): `id`, `item_type` (`itemType`, an `ItemType` counted by rule 5;
  7.2 has 10,545 `ITEM_MATERIAL` and 134 `ITEM_VIRTUAL` rows), `stack_limit` (0 on the 141 rows
  that omit it) and `use_on_gain` (3,378 rows). `ReliquaryRow` (4,352 rows): `id`,
  `main_prop_depot_id`, `append_prop_depot_id`, `append_prop_num` (0 when absent) (055).
  `MaterialRow` and `ReliquaryRow` also carry `destroy_rule` and the two `destroyReturnMaterial`
  lists (055's destroy): `DestroyRule::ReturnMaterial` for `DESTROY_RETURN_MATERIAL`, `None` when
  absent or any other string. 7.2 sets it on 526 material rows (none with lists), 38 weapon rows
  and 2,525 artifact rows.
  `FurnitureRow` (`HomeWorldFurnitureExcelConfigData`, 2,541 rows): `id`, `stack_limit`,
  `special_furniture_type` (`SpecialFurnitureType::Virtual` on the 46 `VirtualFurnitrue` rows,
  `Other` for the rest) (055).
  `ReliquaryMainPropRow` (66 rows: `id`, `prop_depot_id`, `prop_type`) and `ReliquaryAffixRow`
  (350 rows: `id`, `depot_id`, `group_id`, `prop_type`) carry the weights of 055's optional
  `Server/ReliquaryMainStatWeight.json` (`weight`) and `Server/ReliquarySubStatWeight.json`
  (`weight`, `upgrade_weight`), 0 without a row; a weight row naming an id the excel lacks, or
  one id twice, fails the load. All live in `ItemTables` beside `ConstValues`.
- `DropTables` (`Area::Drop`, built): `drops: Table<DropRow>` from `Server/DropTable.json` and
  `Server/DropSubTable.json`, both optional, in one id space (a duplicate id across the two fails
  the load). `DropRow { id, random_type, min_level, max_level, entries: Vec<DropEntry { id,
  count: CountRange, weight }> }`; `dropLevel`, `nodeType`, `fallToGround`, `sourceType` and the
  three limits are read, so a typo fails under rule 4 of 018, but not kept. A malformed
  `countRange`, or one whose roll would overflow `u32` (`"0;4294967295"`, `"4294967295.5"`),
  fails the load as `PackError::Invalid` naming file and row. `chest_drops: ChestDrops` from
  `Server/ChestDrop.json` (optional): `ChestDropRow { drop_tag, min_level, drop_id, drop_count,
  source_type }` by tag, then `minLevel`, with `find(tag, level)` answering the row at the highest
  `minLevel` not above `level` (official `findChestDropConfig`). A repeated tag and level, or a
  tag whose lowest `minLevel` is not 1, fails the load, as official `rewriteDropTagExcelConfig`
  does (048). `chest_drop_fixes: ChestDropFixes` from `Server/ChestDropFix.json` (optional, human:
  community chest fixes, 048): `ChestDropFixRow { scene_id, group_id, config_id,
  chest_drop_id: Option<DropId>, drop_tag: Option<String> }` by scene, group and config id, with
  `get`; a chest twice, or a row with neither drop field, fails the load.
- `MaterialRow`: `gadget_id` (`gadgetId`, the drop's model, 0 when absent), `is_split_drop`
  (`isSplitDrop`, 287 rows in 7.2), `material_type` (`MaterialType`: every 3.4 name, with
  `code` giving its 3.4 code for watcher params; a later name is `Other`) and `auto_enter_bag` (`autoEnterBag`, the 3.4 name, an `Option<bool>`: the pack's seeded column from
  format 2.12; on a pack without the column it is `None` unless the optional
  `Server/DropMaterial.json` row's `autoPick` sets it, and `None` reads as false; an overlay item
  without a material row, or listed twice, fails the load)
  (048). `ReliquaryRow`: `gadget_id` (048).
- `GadgetControllerRow` (`server/gadget_controller.rs`) from the optional overlay
  `Server/GadgetController.json`, fan-made with a seed in AstaPS-Resource
  `Server/GadgetMapping.json`: `{ gadget_id, server_controller }` by gadget id, in
  `GadgetTables.controllers`; `controller()` reads a blank name as none. It stands in for official
  `GadgetExcelConfig::server_script`, which no 7.2 excel or `ConfigGadget` field carries (053).
  The `ExecuteGadgetLua` ability action reads `GadgetLuaParams { param1, param2 }`
  (`ActionParams::GadgetLua`); its config `param3` is unread, as official (053).
- `DungeonChallengeRow` (`DungeonChallengeConfigData`, `Dungeon` area): `id`, `challenge_type`,
  `record_type`, `is_success_when_not_settled`, `team_ability_group_list` and
  `is_settle_when_all_related_player_exit_sight_as_child`, the 3.4 name, false until 018's map
  locates the 7.2 key (047).
- 054's player rows in `excel/player.rs`: `PlayerLevelRow` `reward_id`, `unlock_world_level` and
  `expedition_limit_add` (read by 056's expedition slots); `OpenStateRow`
  `default_state`, `allow_client_open` and `cond` of `OpenStateCond { cond_type, param, param2 }`,
  `cond_type` an `OpenStateCondType` enum with `Unknown`, padding entries (no `condType`) dropped
  as the official `rewriteConfig` does; `LevelLockRow` (`PlayerLevelLockExcelConfigData`) keyed by
  `world_level` with key 0 valid, the official map key, holding `player_level_upper_limit`,
  `unlock_player_level` and `unlock_main_quest_id` (the world level 9 row's obfuscated
  `BAGMALDCNHD: true` is not read, rule 3; its meaning is unknown, 054); `ProfilePictureRow` `id`,
  `unlock_type` (`ProfilePictureUnlockType`) and `unlock_param`; the 7.2 dump keeps the unlock type
  under the obfuscated `FBFBNKHLFAO`, read through a serde alias until 018's map names it
  `unlockType` (an exception to rule 3, agent: its values are the self-naming
  `PROFILE_PICTURE_UNLOCK_BY_*`);
  `OverflowTransformRow` keyed by `transform_id` (an `ItemId`) with `transform_base_count` (018's
  `LMHOIAPIKIF`) and `transform_results` as `ItemCount`s, empty entries dropped as the official
  loader does; `AvatarHeroEntityRow` `avatar_id`.
- 039's scene rows in `excel/scene.rs`, area `Scene`: `SceneRow` `scene_type` (`type`, a
  `SceneType`; `SCENE_HALL_WORLD` and `SCENE_BEYOND_EDIT` are `Unknown` until 003 gives them codes)
  and `subtype` (the string, empty when absent); `WorldAreaRow` `id`, `scene_id`, `area_type` (a
  `WorldAreaType` enum, `None` when absent, `Unknown` for an unknown string), `area_id1`,
  `area_id2`; `SceneTagRow` `id`, `scene_id`, `is_default_valid`, `cond` of
  `SceneTagCond { cond_type, param1, param2 }` with `cond_type` a string and padding entries
  dropped (7.2 tag 102 has both `isDefaultValid` and a cond; official `isSceneTagValid` returns
  `isDefaultValid` for a tag with no op and never reads `cond`, so 102 is on by default there,
  against 039's rule that a tag with a cond never is); `LevelTagRow` `id`, `scene_id`,
  `add_scene_tag_id_list`, `remove_scene_tag_id_list`, `load_dynamic_group_list`; `WeatherRow`
  keyed by `area_id` (`areaID`, the official map key and the id scripts' `SetWeatherAreaState`
  passes; 107 `weatherAreaId`s name 224 rows, and 126 rows' `areaID` differs from their
  `weatherAreaId`) with `weather_area_id`, `scene_id`, `gadget_id`, `default_climate` (the
  `CLIMATE_*` string), `is_default_valid`, `is_use_default` and `priority`. Official
  `refreshWeatherArea` keeps a row with `isUseDefault` on `defaultClimate` and forecasts the
  others from their `templateName`; the 685 7.2 rows without it carry one. `templateName` is
  read, and `SceneTables.weather_templates` holds `WeatherTemplateExcelConfigData` as
  `WeatherTemplateRow` (`template_name`, `weather_type`, the seven `*_prob` odds, several rows
  per template), found by `weather_template(name, weather_type)`, for 039's forecast refresh. The 7.2 columns `sceneID`, `areaID1`, `areaID2`,
  `areaID` and `gadgetID` are upper case and read as spelt.
- 056's avatar rows in `excel/avatar.rs`, area `Avatar`: `AvatarRow` `quality_type`
  (`qualityType`, a `QualityType` enum with `Unknown`; `QUALITY_ORANGE` and `QUALITY_ORANGE_SP`
  are five-star), `cand_skill_depot_ids`, `charge_efficiency`, `avatar_promote_reward_level_list`
  and `avatar_promote_reward_id_list`; `AvatarSkillDepotRow` `skills`, `sub_skills`,
  `energy_skill`, `talents`, `inherent_proud_skill_opens` of `InherentProudSkillOpen {
  proud_skill_group_id, need_avatar_promote_level }` (padding entries dropped), `extra_abilities`
  (empty names dropped), `leader_talent` and `skill_depot_ability_group` (7.2's
  `skillDepotAbilityGroup`, 056's `abilityGroup`). The id lists keep the dump's 0 slots, since a
  slot's position is its meaning (7.2 depot 10501's `skills` is `[30501, 30502, 0, 30506]`). The
  special proud skill list (`LHFOOPMJHBN`) reads as `special_proud_skill_opens`, a proud skill
  group and the quests it waits on. `AvatarSkillRow`
  `proud_skill_group_id`, `ability_name`, `cost_elem_type` (an `ElementType`), `cost_elem_val`
  (the energy skill's max energy, official `getMaxElemEnergy`) and `max_charge_num` (the
  `skill_map` charge count); `AvatarCostumeRow` `character_id`, `item_id` and `is_default`;
  `ProudSkillRow` (`ProudSkillExcelConfigData`, keyed by `proudSkillId` as the official map is)
  with `proud_skill_group_id`, `level`, `break_level`, `cost_items` (`ItemCount`s, padding
  dropped), `coin_cost`, `open_config`, `add_props` (padding dropped) and `param_list`;
  `AvatarTalentRow` (`AvatarTalentExcelConfigData`, keyed by `talentId`) with
  `main_cost_item_id`, `main_cost_item_count`, `prev_talent`, `open_config` and `param_list` (056).
- `AvatarExtraLevelExcelConfigData` (2 rows): `costItems`, and `fromLevel` and `toLevel` through
  018's map (`DEBJGHMLJKG`, `IICJAJNFIOC`) (056).
- `AvatarWeaponSkinExcelConfigData` (`AvatarWeaponSkinRow`: `weaponSkinId` through 018's map
  (`FBONEHOCBGM`), the key, `itemId`, `weaponType`; 26 7.2 rows; `FBONEHOCBGM` is also read
  through a serde alias, a third rule 3 exception, since `packs/7.2.0` has no name map for it;
  the alias goes once `packs/7.2.0` is rebuilt from a pack repository main that carries the
  weapon skin name map) and
  `AvatarTraceEffectExcelConfigData` (`avatarId`, `itemId`) in the `Avatar` area (056). The group
  table is not read: the unlock item's `ITEM_USE_ADD_WEAPON_SKIN` param lists the skins, and 017's
  `ItemUseOp` gains `AddWeaponSkin` and, for the trace effect items, `UnlockAvatarTrace`.
- `DungeonEntryExcelConfigData`: `type` (a `DungeonEntryType` enum with `Unknown`;
  `DUNGEON_ENTRY_TYPE_TRIAL` names the weekly boss dungeons) (057);
  `is_show_in_adv_handbook` (`isShowInAdvHandbook`, 51 7.2 rows, all in scene 3), the entrances
  official `onGetDailyDungeonEntryInfoReq` lists for 050's `daily_entrances`.
- `DungeonRosterConfigData` (`DungeonRosterRow`, 1 7.2 row, required) in `excel/dungeon.rs`,
  `DungeonTables.rosters`, keyed by `id`: `cycle_time` (`cycleTime`, minutes), `open_time`
  (`openTimeStr` as a `LocalTime`) and `roster_pool` (`rosterPool[].dungeonList`), for 057's
  `roster_dungeons`; `cycleType` is not read, as official.
- `EnvAnimalGatherRow` (`EnvAnimalGatherExcelConfigData`, 64 7.2 rows) in `excel/monster.rs`,
  `MonsterTables::env_animal_gathers`, keyed by (`entity_type`, `animal_id`) as official
  `findEnvAnimalGatherConfig` keys it: `animal_id`, `entity_type` (`entityType`, an
  `AnimalEntity` enum `Monster`, `Gadget` or `Unknown`) and `gather_items` (`gatherItemList`,
  padding dropped), `alive_time_s` (`aliveTime`, 0 lives forever), `escape_radius_m`
  (`escapeRadius`) and `escape_time_s` (`escapeTime`) for 048's gadget env animals.
  `exclude_weathers` (`excludeWeathers`, kept raw, also on `MonsterRow`) is read only by 049's
  scene env animals. `EnvAnimalWeightRow` (`EnvAnimalWeightExcelConfigData`, 15 7.2 rows,
  required) is `MonsterTables::env_animal_weights` in file order: `env_type` and `weights`
  (`EnvAnimalWeight`: `animal_id`, `entity_type`, `weight`, `alive_hours` from `aliveHourMap`).
- `LevelTagGroupsRow` (`LevelTagGroupsExcelConfigData`, 31 7.2 rows, required) in
  `excel/scene.rs`, `SceneTables::level_tag_groups` keyed by `id` (the series id), for 053's
  `ChangeToTargetLevelTag`: `level_tag_group_list` (`Vec<LevelTagGroup { level_tag_id_list }>`),
  `initial_level_tag_id_list` and `change_cd` (seconds), official 3.4 `LevelTagGroupsExcelConfig`.
  7.2 keeps all four keys obfuscated, read through serde aliases as rule 3's exceptions:
  `GNJAIJCHFDP`, `AFGLIONNJNN`, `DDHPDJNLNJC`, `ADBJBMOGBHJ`. Located by shape on every 7.2 row:
  `ADBJBMOGBHJ` is the one scalar beside `ID` (5, 3 or 2), `GNJAIJCHFDP` the one list of objects,
  each holding only the uint list `AFGLIONNJNN`, and `DDHPDJNLNJC` the uint list whose `i`th
  entry is a member of subgroup `i` on all 31 rows (official's initial tag per subgroup); the 238
  member tags are distinct and all have a `LevelTagExcelConfigData` row. The 7.2 client keeps
  the 563 `LEVEL_TAG_SWITCH_IN_CD` retcode; its excel reader carries no key names, so shape is
  all the client can confirm. `SceneTables::level_tag_series(tag)` is the row whose subgroups
  list `tag` (official `getLevelTagSeriesId`), a scan of 31 rows, and
  `SceneTables::level_tag_subgroup(tag)` that row's id with the index of the subgroup listing
  `tag` (official `getLevelTagSeriesGroupPair`, which numbers the non-empty subgroups from 1; only
  equality is ever read, so the raw index serves).
- `EnvironmentZones` (`Scripts/Scene/<N>/scene<N>_environment.json`, optional like the weather
  areas; 7.1-era files for scenes 3, 4 and 9, `079#scene-environment-zones`) in
  `environment_zone.rs`, `SceneTables::environment_zones` by scene: each zone's `area_id`
  (`areaId`), `polygon` (`pointVec`, `{x, y}` read as x and z, an `AreaPolygon`), `bottom`, `top`,
  `is_use_height_range` and `zone_bits`, for 053's `CreateMonsterFaceAvatar`. Official reads a
  `zoneBitType` the files lack; `zone_bits` is the OR of `eventTypeList`'s `EnvZoneEventType`
  values (`ZONE_ANIMAL` 1, `ZONE_RAND_TASK` 2, `ZONE_RAND_QUEST` 4, `ZONE_AMBUSH_MONSTER` 8,
  unknown names 0). The 7.2 client holds the same enum with those single-bit values and its zone
  config holds only the event type list, no bit field, so the OR is the one reading it supports
  (human: "recover via client"). `EnvironmentZones::find(area_id, pos, bits)` is official
  `findConfigEnvironmentZone`: the first zone of that area sharing a bit, `pos.y` within
  `bottom..=top` when `is_use_height_range`, and `pos` inside the polygon on x and z;
  `position` is that zone's file index, official's zone `index`. 049's scene env animals also
  read `env_type` (`envType`), `animal_max_num` (`animalMaxNum`) and `refresh_time_s`
  (`refreshTime`) with `ZONE_ANIMAL`. After both load, each `ZONE_ANIMAL` zone's `area_id` is
  the scene's `world_area_shapes` level-1 polygon holding the mean of its points, the file's
  `areaId` only when none does (`retag_animal_areas`; 049 has why). Other zones keep the file's.
- `VisionRows` (`Server/VisionLevel.json`, 018's overlay, key `level`, in `server/vision.rs`),
  `SceneTables::vision`: rows `{ level, gridWidth, range }` read as `VisionRow { level,
  grid_width_m, range_m }` with `deny_unknown_fields`, looked up by the level name string since
  `VisionLevel` is 040's; optional, so a pack without it loads it empty and 040 refuses the world
  (040).
- `ViewpointOneoffs` (`Server/ViewpointOneoff.json`, 018's overlay, key `groupId` and
  `configId`, in `server/viewpoint_oneoff.rs`), `SceneTables::viewpoint_oneoffs`: rows
  `{ groupId, configId }` with `deny_unknown_fields`, `contains(group, config)` for 046's one-off
  check (048 "Viewpoints"); optional, a viewpoint listed twice fails the load naming file and row.
- `WidgetRow` (072): `capture_tag_array` (`captureTagArray`, named in 7.2 on 220043, 220050
  and 220073, `[1001, 1002, 1003]`) and `is_enter_codex` (`isEnterCodex`, named in 7.2, set on
  220043 only; 067's capture unlock). `CaptureRow` (`CaptureExcelConfigData`, 151 7.2 rows,
  required) in `MonsterTables::captures` keyed by `monster_id` (`monsterID`), each with
  `tags: Vec<CaptureTag>` and the tag's `capture_type`: 7.2 spells those two fields `OHMCGGDDLFI`
  and `EHFBCOGJBMG`, read through serde aliases of AstaPS-Resource's `captureTagConfig` and
  `captureType` as rule 3 exceptions (evidence in 018's row: its 150 monsters match 7.2 on every
  tag's type, `dropID` and `itemID`; 7.2 adds 28021603). The tag's `itemID` and
  `dropID` wait for 072's capture. `MonsterTables::capture_tags(monster)` is official
  `getMonsterTagsSet`: the row's non-zero capture types (053's
  `IsInWidgetCaptureMonsterMatchTags`).

### Formulas

Pure functions over tables, in `formula/`, with no ECS and no state:

```rust
pub struct BaseProps { pub hp: f32, pub attack: f32, pub defense: f32 }

pub fn avatar_base_props(t: &AvatarTables, avatar: AvatarId, level: u32, promote_level: u32)
    -> Option<BaseProps>;
pub fn weapon_base_props(t: &WeaponTables, weapon: ItemId, level: u32, promote_level: u32)
    -> Option<Vec<(FightProp, f32)>>;
pub fn monster_base_props(t: &MonsterTables, monster: MonsterId, level: u32) -> Option<BaseProps>;

// excel/item.rs: the client's named constants, looked up by name
pub struct ConstValues { by_name: BTreeMap<String, Vec<String>> }   // `value`, six slots
impl ConstValues {
    pub fn get(&self, name: &str) -> Option<&[String]>;
    /// First slot parsed; `None` when missing or not a number.
    pub fn u32(&self, name: &str) -> Option<u32>;
    /// Slot `slot` parsed; `None` when missing or not a number.
    pub fn u32_at(&self, name: &str, slot: usize) -> Option<u32>;
    /// `CONST_VALUE_MOVE_SPEED_CHECK_PARAM`; `None` unless all six slots parse.
    pub fn speed_limits(&self) -> Option<SpeedLimits>;
}

/// Slot 0 the minimum sample window in ms, slots 1 to 5 the limits of move types 0 to 4 (039).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpeedLimits { pub min_window_ms: u32, pub limits: [f32; 5] }

// formula/reward.rs, re-exported as `open_shen_resources::reward`
pub fn items(pack: &ResourcePack, reward: RewardId) -> Vec<ItemCount>;

// formula/drop.rs, re-exported as `open_shen_resources::drop`
/// `below(n)` must return a uniform value in `0..n`; callers pass `|n| rng.below(n)`.
pub fn roll(pack: &ResourcePack, drop: DropId, count: u32, player_level: u32,
    below: &mut dyn FnMut(u32) -> u32) -> Result<Vec<ItemCount>, DropError>;
/// Every item id under `drop`, whatever the weights and levels; ids with no row are skipped.
pub fn reachable_items(pack: &ResourcePack, drop: DropId) -> BTreeSet<ItemId>;
/// Ids a depth-first walk reaches again while still under them; empty when the tree has no loop.
pub fn cycles(drops: &Table<DropRow>, materials: &Table<MaterialRow>) -> BTreeSet<u32>;
pub enum DropError { RootCount { .. }, Unknown { .. }, NodeCount { .. }, RandomType { .. } }

/// `countRange` of a drop entry, parsed when the table loads; a malformed string is a load error.
pub enum CountRange { Fixed(u32), Uniform(u32, u32), Fractional { floor: u32, up_weight: u32 } }
```

`drop::roll` over the `DropTable` overlay (018) is the official 3.4 `DropUtils::processDropNode`:

1. `count` outside 1 to 100 ends the roll with `DropError::RootCount`.
2. A queue of `(id, count)` starts with `(drop, count)` and is worked first in, first out. An id
   with an item row (material, weapon or relic) adds its count to the result, merged per item id;
   the result comes out in item id order.
3. Any other id is a drop row. An id with no row ends the whole roll with `DropError::Unknown`,
   and a count outside 1 to 99 with `DropError::NodeCount`; nothing rolled so far is kept, as
   official `processDropNode` answers -1 and its callers drop nothing. A row whose `minLevel` or
   `maxLevel` (0 is unbounded) excludes `player_level` is skipped. A count above 1 queues the row
   again with one less, so a drop of count n is rolled n times.
4. `randomType` 0 picks one entry by weight among the entries that pass the child check (an item
   id, or a drop row that has entries and whose level range holds `player_level`): draw
   `below(total) + 1` and walk those entries in order, subtracting weights; a total of 0 drops
   nothing from that row. `randomType` 1 keeps each entry on its own when `below(10000) + 1 <=
   weight`, with no child check. Any other type ends the roll with `DropError::RandomType`.
5. A kept entry's count comes from `countRange`: `"a"` is exactly a, `"a;b"` uniform in `a..=b`,
   and a decimal such as `"1.4"` is the floor or the floor plus one, the latter with the fraction
   in ten-thousandths, truncated (`up_weight` 4000: 1 at 6000, 2 at 4000). A count of 0 queues
   nothing.
6. More than 999 queue pops, or a queue longer than 999, stops the roll and keeps what was
   gathered (`warn!`); this is also what ends a cycle at runtime. A cycle in the table is counted
   by 016's validation (`drop::cycles`, logged at `warn!` when both the Drop and Item areas
   load) and fails `validate --strict` (018), since the official loader refuses one
   (`checkIsDropTreeHasLoop`). The walk is official's: an
   id with a material row is followed only through each `ITEM_USE_OPEN_RANDOM_CHEST` use's first
   param, checked before the drop rows, and a drop row only through entries with a nonzero weight
   and maximum count (a decimal count's maximum is its floor plus one). `dangling_references`
   returns its counts by `<Table>.<field>` for the same strict mode.

`dropLevel` is not read. `everydayLimit`, `historyLimit` and `activityLimit` are read into
`DropRow::count_limits` (`DropCountLimits`, 0 as none, since the pack writes official's empty
column as 0) but not applied here; limits are player state, applied by the drop owner after the
roll as the official `checkAndRecordBeforeDrop` and `checkOutputLimitAndModifyItemParamsOnDrop`
do (043, 055). The randomness source is a closure
because `WorldRng` (020) sits above this crate. Callers pass the dropping player's level and the
count their source names (a gadget's `drop_count`, the number of crafted items), so the item check needs
the Item and Weapon areas loaded beside Drop.

The player level walk is not here: 054's `apply_exp` walks `Table<PlayerLevelRow>` (the
`player_levels` field of `AvatarTables`) with its level cap and spill rules.

`avatar_base_props`: for each of HP, ATK, DEF, `base * curve(level, grow_curve).value`
(`ARITH_MULTI`), plus the `addProps` value of the promote row for
`(avatar_promote_id, promote_level)`. Golden from 7.2 data: Kamisato Ayaka (`10000002`), level 90,
promote 6: `hpBase` 1000.986 times `GROW_CURVE_HP_S5` 8.739, plus promote `FIGHT_PROP_BASE_HP`
4110.59, gives 12,858.2, the 12,858 shown in game. Totals with equipment, talents and buffs are
042's, not here.

## Persistence

None.

## Events and intents

None.

## Packets

None.

## Data

All of the milestone table above, and the name index 018 builds from the 7.2 text maps
(`Index/Names/<LANG>.json`, 15 languages). Server-only data with no 7.2 source, which the official
server kept in database tables: gacha banner definitions and pools (overlay rows, 018), activity
schedules (the `Server/ActivitySchedule` overlay, the only pack calendar source, 036), gacha banner
and battle pass season windows (operator calendar entries in multi only, 063, 064, 036), and the
shop rotation anchor (a configured date, 064). The 7.2 Lua scene scripts are not available either (see 019), and neither are 7.2
scene point arrays: `ScenePointArrays` holds the 7.1-era set 018 takes from the scripts dump.
`BinOutput/LevelEntity` and three `ConfigGlobalCombat` lists are present but obfuscated; they are
read once 018's 7.2 binout rename table maps them.

## Tests

Unit tests next to each module; row parsing tests use small inline JSON in the real shape.

- `table_lookup_finds_every_row_by_key`
- `table_from_rows_rejects_a_duplicate_key_naming_file_and_row`
- `a_row_with_key_zero_is_dropped_with_a_warning`
- `a_table_that_allows_key_zero_keeps_its_first_row`
- `const_values_look_up_by_name_and_parse_the_first_slot` (`CONST_VALUE_GAME_TIME_PER_DAY` is 24)
- `const_values_parse_a_later_slot` (`CONST_VALUE_WEEKLY_BOSS_RESIN_DISCOUNT_PARAM` slot 2)
- `speed_limits_read_the_window_then_five_limits` (7.2: `1000, 40, 40, 40, 40, 40`)
- `name_lookup_ignores_case_and_runs_of_whitespace`
- `an_exact_name_wins_over_a_prefix`
- `a_prefix_that_fits_one_entry_is_that_entry`
- `a_name_shared_by_two_ids_is_many_in_id_order`
- `a_many_lists_every_fitting_name_of_each_id`
- `name_lookup_in_a_language_the_pack_lacks_finds_nothing`
- `name_lookup_only_matches_the_asked_kind`
- `name_gives_an_ids_first_name_and_none_for_an_unknown_id_or_language`
- `name_gives_the_least_of_an_ids_names_in_plain_string_order`
- `name_does_not_depend_on_the_order_of_the_rows`
- `multi_table_returns_rows_of_one_key_in_file_order`
- `a_row_with_omitted_fields_takes_their_defaults`
- `an_unknown_enum_string_deserializes_to_unknown`
- `an_unimplemented_dollar_type_deserializes_to_other`
- `vectors_with_omitted_components_default_them_to_zero`
- `world_area_shapes_read_each_level_one_polygon_by_id`
- `an_empty_list_file_holds_no_shapes`
- `a_level_one_id_twice_in_one_file_fails_its_read`
- `a_polygon_contains_a_point_inside_it_and_not_one_outside`
- `a_concave_polygon_leaves_out_the_points_in_its_notch`
- `the_scene_of_a_world_area_file_comes_from_its_name`
- `a_pack_without_world_area_shapes_loads_them_empty`
- `scene_point_arrays_are_found_by_scene_and_id_with_points_in_file_order`
- `path_hash_index_resolves_a_hash_to_its_pack_path`
- `path_hash_index_from_rows_rejects_a_duplicate_hash`
- `the_pack_load_reads_the_path_hash_index_only_for_an_area_that_needs_it`
- `a_missing_path_hash_index_fails_only_a_load_whose_areas_need_it`
- `avatar_base_hp_at_level_90_promote_6_matches_the_7_2_value` (Ayaka, 12,858.2, tolerance 0.01)
- `avatar_base_props_return_none_for_an_unknown_avatar`
- `monster_base_props_at_level_90_scale_each_base_by_its_curve`
- `a_weighted_drop_picks_exactly_one_entry_by_weight`
- `a_weighted_drop_leaves_out_entries_outside_the_player_level`
- `an_independent_drop_keeps_each_entry_at_its_weight_out_of_ten_thousand`
- `a_drop_entry_naming_another_drop_queues_it_with_the_rolled_count`
- `a_drop_count_above_one_rolls_the_drop_that_many_times`
- `an_unknown_drop_id_ends_the_roll_with_an_error`
- `a_count_outside_one_to_one_hundred_ends_the_roll_with_an_error`
- `a_node_count_outside_one_to_ninety_nine_ends_the_roll_with_an_error`
- `an_unknown_random_type_ends_the_roll_with_an_error`
- `reachable_items_walks_every_entry_whatever_the_weight_level_or_cycle`
- `a_fractional_count_range_rounds_up_with_its_fraction_out_of_ten_thousand`
- `a_semicolon_count_range_is_uniform_and_inclusive`
- `a_malformed_count_range_fails_the_load_naming_file_and_row`
- `a_drop_cycle_stops_at_the_node_budget`
- `a_tag_finds_its_row_at_the_highest_min_level_not_above_the_level`
- `a_tag_and_level_twice_names_file_and_row`
- `a_tag_whose_lowest_min_level_is_not_one_fails_the_load`
- `an_unknown_enum_string_is_counted_and_warned_once_per_field`
- `reward_items_returns_the_rows_items_in_order`
- `resources_for_tests_builds_only_the_areas_set`
- `equip_affix_level_is_affix_id_minus_id_times_ten_plus_one`
- `monster_weapon_is_the_equip_gadget_named_default_monster_weapon`

In-game checks live in `docs/CATALOGUE.md` (14.16 The resource pack) under PLT-170 (the main
character's stats at level 1 and after a level and ascension).

## References

- hk4e-sources: `gameserver/src/item/drop_utils.cpp` (`DropUtils::dropItems`, `processDropNode`,
  `processRandomByWeight`, `randChildNodeDropCount`, `checkChildDropNode`: the roll above),
  `hk4e_data/src/txt_data_manual/DropExcelConfig.cpp` (`rewriteDropExcelConfig`: count range
  parsing; `checkIsDropTreeHasLoop`).
- Grasscutter: `src/main/java/emu/grasscutter/game/drop/DropSystem.java` (`processDrop`: the same
  two random types without the level check, node budget or fractional counts).
- Grasscutter: `src/main/java/emu/grasscutter/data/GameData.java` (static global registry, the
  mistake replaced by `Arc<ResourcePack>`), `data/ResourceLoader.java`, `data/excels/` (per-table
  classes), `data/common/CurveInfo.java`.
- AstaPS: `src/main/java/emu/grasscutter/data/excels/` (7.2 table set and field names),
  `data/ResourceLoader.java`.
- Starlight: `Libraries/Starlight.Game.Resources/Excel/Avatars.cs`, `Binary/Scene.cs`
  (`ScenePointConfig`), `Definitions.cs`.
- Starlight (kitkat-multiverse): `Game/Starlight.Game.Resources/DataLoader.cs` (avatar configs by
  `iconName`, equip affix level), `GameData.cs` (monster config and weapon lookup),
  `Excel/Avatars.cs` (`AvatarName`), `Binary/Abilities.cs` (`monterEliteAbilityName`),
  `Game/Starlight.Game.Ability/Handlers/Actions/` (7.0 obfuscated fallback names).
- hk4e-sources: `hk4e_data/src/txt_data_auto/` (generated row loaders),
  `hk4e_data/src/txt_data_manual/` (hand-written managers with indexes and checks),
  `hk4e_data/src/json_data_auto/` (generated `Config*` classes for binout).
- animegamedata2: `ExcelBinOutput/`, `BinOutput/Avatar`, `BinOutput/Monster`,
  `BinOutput/Scene/Point` (7.2 shapes, omitted defaults, hashed file names).
- AstaPS-Resource: `Server/DropTableExcelConfigData.json`, `Server/MonsterMapping.json` (overlay
  seeds), `Scripts/Scene/<N>/scene<N>_point_array.json` (point array shape).
- hk4e-sources: `hk4e_data/src/json_config_mgr.cpp` (`findScenePointArray`,
  `findScenePointArrayConfig`).

## Tasks

- [x] `table.rs`: `Row`, `Table`, `MultiTable` with tests first.
- [x] `index.rs`: `PathHash`, `PathHashIndex` against a fixture `Index/PathHash.json`.
- [x] `names.rs`: `NameIndex` and `Area::Names` against a fixture `Index/Names/EN.json`, tests
  first (with 034).
- [x] `ConstValues::u32_at` and `speed_limits`, tests first (039).
- [x] `area.rs`: `Area`, `ResourcePack::for_tests` and setters (with 016's `ResourcePack`).
- [x] M1 rows: avatar, weapon, scene, player level, open state; fixture rows in
  `tests/fixtures/pack-minimal`.
- [x] `formula/prop.rs` with the Ayaka golden test red, then green.
- [x] Scene points binout with the `$type` enum.
- [x] `ScenePointArrays` from `BinOutput/Scene/PointArray`, tests first (041; pulled into M2 by
  048's point array platforms).
- [x] M2 rows: monster (`MonsterTables`: monster, curve, describe, affix, multi player), npc and
  world level (`SceneTables::world_levels`), with parse tests and an ignored real pack test (049).
- [x] M2 binout gadget and monster configs (`BinOutput/Gadget`, `BinOutput/Monster`): no M2
  reader needs them yet; 044 and 048's gadget configs bring them. Built:
  `crates/open-shen-resources/src/binout/gadget.rs` and the monster and gadget config reads in
  `binout/ability.rs`.
- [x] `monster_base_props` and its test, with 042. Built:
  `crates/open-shen-resources/src/formula/prop.rs`.
- [x] M8 `CoinCollectLevelRow` (`CoinCollectExcelConfigData`: `id`, `galleryId`,
  `totalBalloonsNum`; 5 7.2 rows, optional) in `ActivityTables::coin_collect_levels`, for 051's
  "Coin collect result"; tests first.
- [x] M3: read `ConfigGlobalCombat` `defaultAbilities` by the names 018's 7.2 binout rename table
  gives them, the `ECKEKIALKKH` alias dropped. Merge order: `feat/resources-located-pack-names`
  merges only after the pack branch `feat/pack-located-names-and-validate` is merged into the
  pack repository's `main` and `packs/7.2.0` is rebuilt from it; on the current `packs/7.2.0`
  monsters lose `Unique_AbilityCrash` and the team entity gets no `TeamAbility_*` list.
- [x] M3: read `BinOutput/LevelEntity` once 018's 7.2 binout rename table maps its keys; blocked
  until then (its keys need 7.2 client evidence). Built:
  `crates/open-shen-resources/src/binout/level_entity.rs`.
- [x] M1 (human answers): `PathHashIndex::from_rows` and the `ResourcePack` slot that
  `load` fills, tests first.
- [x] M1 (human answers): drop `player_level_for_exp`; 054's `apply_exp` over
  `Table<PlayerLevelRow>` replaces it.
- [x] M1 (human answers): pin that `Many` lists every fitting name with a test.
- [x] `Area::reads_path_hashes` and `load` reading `Index/PathHash.json` only for an area that
  needs it (human answer), tests first.
- [x] Update `crates/open-shen-resources/INDEX.md` for every new file.
- [x] Full gate.
- [x] `NameIndex::name`, tests first (024 waits on it).
- [x] `WorldAreaShapes` and `AreaPolygon::contains` from `BinOutput/Scene/WorldArea`, tests first
  (039).
- [x] M2 (for 048 and 055): `MaterialRow`, `ReliquaryRow`, `DropTables` and `drop::roll` with
  `CountRange`, tests first, and the 7.2 material golden.
- [x] Chest drop mapping by `drop_tag`: `ChestDrops` from 018's `Server/ChestDrop.json`, seeded
  from AstaPS `data/ChestDrop.json` (AstaPS-Resource's `GadgetMapping.json` holds no drop tag),
  tests first.
- [x] Count drop table cycles in 016's validation for `validate --strict`.
- [x] Recovery (069's owner): confirm from the 7.2 client binary which `GroupLinksBundle` column
  is `isDefaultShowMark`. Settled by official 3.4 data instead (Progress, 11-28-2026). The 7.2
  export names four flags `isDefaultShowMark` (469 rows), `trackShowMarkOnly` (49),
  `showAreaOnMap` (18) and `alwaysShowArea` (18); AstaPS-Resource names the same columns, row for
  row, `showAreaOnMap`, `isDefaultShowMark`, `alwaysShowArea` and an obfuscated key. Official 3.4
  code reads by column position, so only its own bundle table, which names them, settles it. The
  7.2 names are kept: the 7.2 `isDefaultShowMark` rows are the ones with a mark `icon` (466 of
  469), and official 3.4 code shows a hidden mark only for Lantern Rite and Graven Innocence
  (the one 7.2 script call is commented out), so the AstaPS-Resource reading would leave about
  410 icon bundles never marked. Switch the serde name if the binary disagrees.
- [x] Server-only overlays for 059 and 069, tests first, both optional: `Server/QuestVideoKey.json`
  (`parentQuestId`, `videoKey` as a decimal string, since a u64 outgrows a JSON number, and an
  optional `aesKey` string) written onto `MainQuestRow::video_key` and `aes_key`
  (`079#parent-quest-video-keys`), and
  `Server/GroupLinksBundleDefault.json` (`bundleId`, `isDefaultActivate`) written onto
  `GroupLinksBundleRow::is_default_activate` (`079#group-link-bundle-server-fields`). A main or
  bundle the excel lacks, or one listed twice, fails the load.
- [x] Server-only overlays for 064, 053 and 069, tests first, both optional:
  `Server/BattlePassRewardPlan.json` (`scheduleId`, `plan`, `options` of `optionValue`,
  `optionFlag` and `battlePassPlan`, the base proto's `BattlePassRewardPlanOption` names) written
  onto `BattlePassScheduleRow::reward_plan` (`server/reward_plan.rs`,
  `079#battle-pass-reward-plans`); a schedule the excel lacks, one listed twice, or a row without
  options fails the load. `Server/ConfigDeathZone.json`, official `death_zone/ConfigDeathZone.json`
  row for row (`id`, `isDefaultOpen`, optional `level`, `groupList`, `polygonList`), as
  `ExplorationTables::death_zones` (`server/death_zone.rs`,
  `079#death-zone-and-regional-play-configs`); a zone listed twice, or a group two zones list
  (official `rewriteDeathZoneConfig`), fails the load. The file keeps official's name under
  `Server/`, as 018's overlay rule 1 wants every overlay there (agent pick).
- [x] Fish rows and the gadget `fishingZone` for 048 and 069, as listed under "Rows and fields
  other plans declare"; tests first.
- [x] Server-only overlays for 052, 051 and 062, tests first, all optional:
  `Server/HomeworldGroup/<jsonName>.json`, official `ConfigHomeworldGroup` for each
  `GroupFurnitrue` row (`radius` and `height` optional, `sceneGroupMap`, `groupUnits`), as
  `HomeTables::furniture_groups` (`server/home_group.rs`, `079#home-furniture-group-configs`; a
  size of 0 or below, a unit that is not `VirtualFurnitrue` or listed twice, or a group two
  pieces name fails the load); `Server/NewActivityExec.json` (`activityId`, `openDay`, `type`,
  `param`) as `ActivityTables::day_execs` (`server/activity_exec.rs`); and
  `FleurFairDungeonExcelConfigData` as `ActivityTables::fleur_fair_dungeons` with the server
  columns `galleryWeights` and `abilityGroups` (`excel/fleur_fair.rs`,
  `079#fleur-fair-dungeon-params-and-section-execs`). The furniture row gains `jsonName`.
- [x] For 052's home groups, tests first: the optional `Server/HomeworldSceneAutoGen/<scene>.json`,
  official `ConfigHomeSceneAutoGen` (`sceneId`, `blockList` of `blockId`, `centerPos`,
  `centerRot`; unknown keys refused), as `HomeTables::block_centers` by scene and block
  (`server/home_auto_gen.rs`, `HomeBlockCenter`, `079#home-block-auto-gen-configs`); the
  furniture row gains `groupRecordType`.
- [x] 064's battle pass follow-ups, tests first: `BattlePassLevelRow::band` (the scrambled
  `DFNKAOGBKEB`), a `Server/BattlePassRewardPlan.json` option value outside the bands failing the
  load, and `ProductPlayDetailConfigData` as `ShopTables::play_products`.
- [x] Server-only overlay for 060, tests first, optional: `Server/DailyAttendanceConfig.json`, one
  object (018's shape), as `DailyTaskTables::attendance` (`server/daily_attendance.rs`,
  `079#encounter-point-amounts`); an absent file or key keeps the built-in default, an unknown key
  fails the load.
- [x] Server overlay for 048's every-viewpoint-one-off decision, tests first, optional:
  `Server/ViewpointOneoff.json` as `SceneTables::viewpoint_oneoffs`
  (`server/viewpoint_oneoff.rs`).
- [x] Server resource for 080's group var writers, tests first, optional:
  `Server/GroupQuestVarWriter.json` (`groupId`, `event`, `configId`, `param`, `varId`, `op`,
  `value`; unknown keys refused) as `QuestTables::group_var_writers`, by group in file order
  (`server/group_var_writer.rs`, `GroupVarWriterRow`, `079#server-group-block-and-scene-lua`); a
  `param` on any event but `gadget_state`, or a `configId` on `group_load`, fails the load.

## Progress

- [11-16-2026] (07:32:36) M1 slice built with 016's `ResourcePack`. `Row`, `Table`, `MultiTable`;
  `PathHash`, `PathHashIndex` (with a public `load`; which `ResourcePack` slot holds it is not
  decided, so nothing loads it yet); `NameIndex` with `Lang::ALL` and `Lang::suffix`; `ConstValues`
  with `from_rows`; `Area` with all 19 variants, of which `Avatar`, `Weapon`, `Item`, `Scene` and
  `Names` load tables and the rest load nothing until their rows land; `AvatarTables`,
  `WeaponTables`, `ItemTables`, `SceneTables`; `ScenePoints`; `avatar_base_props`,
  `weapon_base_props`, `player_level_for_exp`; the unknown enum count (`warn_unknown`). Gate
  passes. Deviations: `Row::Key` also needs `Default` for rule 4; `DuplicateKey.row` is the 0-based
  array index; `ScenePoint` keeps `$type` as a `kind` field with `Other` as default instead of
  `#[serde(tag)]`, since three 7.2 points have no `$type`; weapon curves reuse `AvatarCurveRow`
  as `WeaponCurveRow`; a `Many` name match lists entries, so one id with two fitting names appears
  twice. Rows declare their key, the fields this plan states and what the formulas read; the
  fields 039 (`SceneRow` `type`, `subtype`), 054 (player level and open state) and 056 (skill
  depot, skill, costume, `AvatarRow` extras) list are theirs to add. Not built:
  `AvatarFlycloakExcelConfigData` (its id is under the obfuscated `FBBOPPGICOK`),
  `AvatarTables::configs` (`BinOutput/Avatar`, M3), `monster_base_props` and its test (M2
  monster tables), `drop`, `reward`, `CountRange` and their tests (M3 overlay), the equip affix
  and monster weapon rules (M2, M3), `ScenePointArrays` (M5). A loader run over the raw 7.2
  excel in animegamedata2 parsed every M1 table without errors; 52 hash-named point files and
  `scene-1_point.json` are skipped with a warning until 018 renames them.
- [11-16-2026] (07:46:01) Review fixes. A lookup whose fits all name one id is `One` (an id can
  carry several names, 018), so `Many` always lists at least two ids. `player_level_for_exp` stops
  at the last row even when that row carries `exp`. `scene_of_file` takes only a canonical decimal
  scene id, so `scene03_point.json` is skipped with the not-a-scene-file warning instead of
  replacing `scene3_point.json`'s points. Rule 4 now holds in `MultiTable` too; deviation:
  `MultiTable::from_rows` takes the file path, like `Table::from_rows`, to name the dropped row.
  `formula` is a public module exporting `avatar_base_props`, `weapon_base_props`,
  `player_level_for_exp` and `BaseProps`, as 042 and 056 name them (the crate root keeps its
  re-exports). The rule 5 field lists are constants the loaders and their test share.
  `PathHashIndex::load` and `NameIndex::load` are crate-private; `NameIndex::load` returns every
  broken language file. Left for the plan owner: which display name a `Many` carries when one of
  several fitting ids has two fitting names (today each fitting name is listed), and which
  `ResourcePack` slot holds `PathHashIndex`. Gate passes.
- [11-16-2026] (07:53:06) Cross-branch critique fixes. `NameKind` gains `#[serde(other)] Unknown`;
  such rows are dropped with one warning per language file, and an `Area::Names` load that finds no
  language file warns once. Point files not named `scene<N>_point.json` log at `debug!` each and
  one `warn!` with their count. `the_real_pack_loads_without_errors` also asserts every loaded M1
  table holds rows and that English names exist. The Design section now shows the shipped shapes
  (`Row::Key: Default`, `MultiTable::from_rows(path, rows)`, the `ScenePoint` `kind` field, the
  extra `AvatarTables` fields). Left for the plan owners: `player_level_for_exp` (cumulative exp,
  no cap) and 054's `apply_exp` over a `PlayerLevelTable` describe the same walk two ways; and
  `PathHashIndex` still has no public constructor or `ResourcePack` slot. Gate passes.
- [11-16-2026] (12:38:36) Human answers applied. `PathHashIndex` gains the public `PathHashRow`
  and `from_rows`, and `ResourcePack` a `path_hashes` slot that `load` fills from
  `Index/PathHash.json` (required) on its own thread whatever areas are asked for; `for_tests`
  starts it empty and `set_path_hashes` replaces it. `player_level_for_exp` and its tests are
  gone; 054's `apply_exp` now takes `&Table<PlayerLevelRow>`. A test pins that `Many` lists every
  fitting name. The built 7.2.0 pack (6,067 path entries, no duplicate hash) passes
  `the_real_pack_loads_without_errors` in 0.46 s. Gate passes.
- [11-16-2026] (12:45:06) Review fixes. `PathHashIndex` gains `len` and `is_empty`; the load line
  counts the path index as one table, so `areas = []` logs `1 tables` and the index's rows; and
  `the_real_pack_loads_without_errors` asserts the index holds entries. The design text cites
  016's startup load of `Index/PathHash.json` instead of binout areas, none of which reads it yet,
  and the milestone table lists the file at M1 as the slot it is. Whether the file is required on
  every load is now an open question. Gate passes.
- [11-16-2026] (13:18:28) Review fix. `ResourcePack::load` no longer reads
  `Index/PathHash.json`, since when it is read is still an open question: the slot starts empty,
  `set_path_hashes` fills it, and the load line counts area tables only. Removed with it:
  `the_pack_load_fills_the_path_hash_index_whatever_areas_are_asked`,
  `a_pack_without_the_path_hash_index_fails_the_load` and the real pack test's index assertion.
  `PathHashIndex::load` stays, crate-private and tested against the fixture. Gate passes.
- [11-17-2026] (16:13:46) Human answer applied: `load` reads `Index/PathHash.json` on its own thread only when
  a requested area's `Area::reads_path_hashes` is true (Avatar, Monster), and a missing or broken
  file fails only those loads. New tests
  `the_pack_load_reads_the_path_hash_index_only_for_an_area_that_needs_it` and
  `a_missing_path_hash_index_fails_only_a_load_whose_areas_need_it`, both seen failing against a
  `reads_path_hashes` that answered false; the fixture tests assert the index loads from the
  directory and the zip, and the real pack test that Ayaka's `combatConfigHash` names
  `BinOutput/Avatar/ConfigAvatar_Ayaka.json`. The convention text is gone with 018's format 2.
  The open question is settled. Gate passes.
- [11-17-2026] (19:58:00) Human answers applied: `reads_path_hashes` stays Avatar + Monster, its
  comment no longer claims a loader resolves configs, and the hash-named main quest files are
  renamed to `<id>.json` by 018's build, so quest configs stay `BinOutput/Quest/<id>.json`.
- [11-17-2026] (22:01:52) Knock-on edits from later plans: the interaction distance constants
  (048), `MonsterRow` and `GadgetRow` `vision_level` with the `VISION_LEVEL_HALF_REMOTE` fallback
  (046, 048), `WeaponRow.rank_level` (024, 063) and `WorldSpawnRow` (049, 046) join the rows
  other plans declare; `NameIndex::name` is the id-to-name lookup 024 asked for. Which load reads
  `Server/WorldSpawns` is open question 1.
- [11-17-2026] (22:14:11) Review fixes: each declared row now has one owner under the rule above
  (`MonsterRow.vision_level` 046, `GadgetRow.vision_level` 048, `WeaponRow.rank_level` 024,
  `WorldSpawnRow` 049), so the open task is `NameIndex::name` alone and the plain-field rank level
  test is dropped; 049 joins the `VisionLevel::from_name` users. `name` no longer relies on file
  order. The `Server/WorldSpawns` open question is withdrawn: 018 and 049 already read the file
  only behind the switch, so it gets `Area::WorldSpawns` (agent); the seed is about 25 MB.
- [11-18-2026] (02:43:40) 054's player rows added to the `Avatar` area: `PlayerLevelRow.reward_id`,
  `OpenStateRow` `default_state`, `allow_client_open` and `cond` (padding entries dropped,
  `cond.condType` counted by rule 5), `LevelLockRow`, `ProfilePictureRow`, `OverflowTransformRow`
  and `AvatarHeroEntityRow`, with fixture rows and `the_real_pack_player_rows_match_the_7_2_data`
  (passes against the 7.2.0 directory and zip). The row names follow 054 (`LevelLockRow`,
  `OverflowTransformRow`). The pack already carried every table and 018's `transformBaseCount`
  rename, so the pack is unchanged. Not read: `transformType` and `transformItemLimitType` (no
  054 step reads them), and the obfuscated `FBFBNKHLFAO` (picture unlock type), `GEMAPGHIKKG`,
  `BAGMALDCNHD`, `KEOKMMKAPGD` and `PJMEJBDLCNL`. Gate passes.
- [11-18-2026] (02:47:22) 039's scene rows added to the `Scene` area: `SceneRow` `scene_type` and
  `subtype`, `WorldAreaRow`, `SceneTagRow` (padding conds dropped), `LevelTagRow` and `WeatherRow`, with
  rule 5 counts for `type` (the 37 `SCENE_HALL_WORLD` and `SCENE_BEYOND_EDIT` rows warn) and
  `areaType`, fixture rows and `the_real_pack_scene_rows_match_the_7_2_data` (passes against the
  7.2.0 directory and zip). `WorldAreaConfigData` moves to M1 with them. Deviation:
  `WeatherRow` is keyed by `areaID` as the official map is, since 107 `weatherAreaId`s name 224
  rows. Scripts' `SetWeatherAreaState` passes an `areaID` (all 61 ids in the 7.2 scripts are
  `areaID`s, and 10017 and 10068 to 10071 are no `weatherAreaId`), so 039 looks a weather area
  up by `areaID`, the table key. The pack
  already carries `BinOutput/Scene/WorldArea` (`scene<N>_worldArea.json`); no loader reads it yet.
  Not read: obfuscated `HOMCCJFMNDG` and others on `SceneExcelConfigData`, `OOCGHJKMLAJ` on
  `WorldAreaConfigData`, `OEPIEMHJPID` on `SceneTagConfigData`, `FFGEAGDMABC` on
  `WeatherExcelConfigData`; none is in 039's list. Gate passes.
- [11-18-2026] (02:57:53) Rows review fixes: `PlayerLevelRow` reads `unlock_world_level` and
  `expedition_limit_add`, `WeatherRow` reads `is_use_default`, both in their fixture and 7.2
  golden tests; a row without `areaType` reads `WorldAreaType::None` and no longer counts as
  unknown. Fixture scene tag 102 now has a cond with `isDefaultValid`, as 7.2's does, and the
  overflow, weather and world area fixture rows are made up instead of copied from 7.2. The weather
  lookup is by `areaID`, and its counts are corrected above. `FBFBNKHLFAO` and `BAGMALDCNHD` stay
  unread: rule 3 declares an obfuscated key only once 018's map names it, and neither has an entry;
  `ProfilePictureRow` says on its doc that `unlock_param` is not read alone. `templateName` is not
  read. Every row and table type derives `Default`.
- [11-18-2026] (04:11:55) 056's avatar rows and 055's weapon fields added. `AvatarRow`
  `quality_type`, `cand_skill_depot_ids`, `charge_efficiency` and the promote reward lists;
  `AvatarSkillDepotRow` skills, talents, inherent proud skill opens, extra abilities, leader talent
  and ability group; `AvatarSkillRow` proud skill group, ability name and `cost_elem_type`;
  `AvatarCostumeRow` `character_id`, `item_id` and `is_default`; new `ProudSkillRow` and
  `AvatarTalentRow` tables in the `Avatar` area (listed at M3 above, loaded from now on); `WeaponRow`
  `rank_level` and 055's fields. Rule 5 counts `qualityType`, `costElemType` and proud skill
  `addProps.propType`. The `{id, count}` column reader is shared as `excel::item_counts`. Fixture
  rows are made up; `the_real_pack_avatar_rows_match_the_7_2_data` and
  `the_real_pack_weapon_rows_match_the_7_2_data` pass against the 7.2.0 directory. Deviations:
  the depot's ability group is read as 7.2's `skillDepotAbilityGroup` (056 says `abilityGroup`),
  and `ProudSkillRow` is keyed by `proudSkillId`, so a lookup by group and level scans the table.
  Not added: 055's material, reliquary, relic main prop and affix and furniture rows, since
  `ItemTables` gains fields and world-scene's test pack builds it without `..ItemTables::default()`;
  the special proud skill list `LHFOOPMJHBN`, still unnamed by 018's map (rule 3); 056's level,
  promote, fetter, expedition, trial, set and affix rows, which this change was not asked for.
- [11-18-2026] (11:57:27) Review fixes: `AvatarSkillRow` reads `cost_elem_val` and
  `max_charge_num`, which 056's design needs for the max energy prop and `skill_map` but its Data
  section left out (7.2 skill 10019: 80 and 1); `VisionRows::iter` walks every row, so 040 can map
  each name through `VisionLevel::from_name` and refuse an unknown one. `AvatarTables` above lists
  `proud_skills` and `talents`, and the milestone table moves both tables to M1 (056).
- [11-18-2026] (13:11:45) From 032 (`feat/game-seam-login`): the game reads `VisionRows` through `iter` into
  `VisionTable`; 016's `PackDir::read_scene_meta_scripts` (new, with `SceneMetaScript`) reads only
  `Scripts/Scene/<id>/scene<id>.lua` for the scene layouts.
- [11-18-2026] (13:45:52) `WeaponRow.gadget_id` (`gadgetId`) added for 055's field weapon, with a made-up
  fixture value and the 7.2 golden (11101 -> 50011101, 11509 -> 50011509); the golden passes
  against the 7.2.0 directory and zip. Gate passes.
- [11-18-2026] (19:27:56) 049 build: the M2 monster rows are in. `MonsterRow` declares 049's fields
  (`type` as the name string, `equips` and `affix` with their 0 slots, `kill_drop_id`, `hp_drops`
  with the `{}` padding dropped, `describe_id`, `is_invisible_reset`, `vision_level`);
  `MonsterCurveRow` is `AvatarCurveRow`, as the weapon curves are; `MonsterMultiPlayerRow` reads
  the PascalCase `Id` and `PropPer`. `NpcRow` is the id alone, in `NpcTables` (`Area::Npc`).
  `WorldLevelRow` sits in `SceneTables`, the area the table above names. `monster_base_props`
  waits for 042, its first reader. The real pack test passes against the 7.2.0 directory.
- [11-18-2026] (19:32:41) M2 drop slice (`feat/game-gadget-interact`), written into "Rows and fields
  other plans declare": `MaterialRow` and `ReliquaryRow` in `ItemTables`, `DropTables` in the new
  `Drop` area, and `drop::roll` as designed above, its tests scripting each draw.
  `the_real_pack_item_rows_match_the_7_2_data` passes against the 7.2.0 directory; that pack has no
  drop overlay yet, so `drops` loads empty and no chest drops anything until 018 seeds
  `Server/DropTable.json`. Deviation: the two drop overlays share one table, since drop rows name
  sub-table ids. Not built: the chest `drop_tag` mapping (no seed carries the tags, see Tasks),
  `reward::items`, the cycle count in 016's validation, and `RefreshPolicyExcelConfigData`, which
  gather respawn needs only once 048's save type task is settled (the flat 48 h `respawn_after`
  stands until then).
- [11-18-2026] (19:48:10) The `Drop` area's accessor is `ResourcePack::drops` and its setter
  `set_drops`: a method named `drop` called through `GameData`'s `Arc` resolves to `Drop::drop` and
  fails to compile.
- [11-18-2026] (20:01:17) Review fixes: `drop::roll` returns `Result`, with `DropError` on the four
  official -1 cases (root count, unknown id, node count, random type) instead of an empty roll;
  an empty row or a level skip still rolls `Ok` and empty, as official opens such a chest empty.
  `drop::reachable_items` lists every item under a drop for the seam's pre-roll check.
  `CountRange::parse` refuses a range whose roll would overflow `u32`. The 7.2 `useOnGain` key is
  read as is: its rows include phlogiston (`ITEM_USE_ADD_PHLOGISTON`), codex book pages and
  `ITEM_USE_OPEN_RANDOM_CHEST` chests, which are used on gain; AstaPS-Resource names the same
  column `isForceGetHint`. The 7.2 golden pins 120961 and 100178 as used on gain, 104013 not.
- [11-18-2026] (20:17:08) `FurnitureRow` (id only, `ItemTables.furniture`) loaded from
  `HomeWorldFurnitureExcelConfigData`, so `drop::roll` and `reachable_items` count furniture as an
  item, as official `processDropNode` does; before, a weighted row dropped a furniture entry and an
  independent row failed the roll on it. The fixture row is made up; the 7.2 golden is 2,541 rows.
- [11-18-2026] (20:36:45) Chest drop tags (`feat/resources-drop-tags`): `DropTables.chest_drops`
  is `ChestDrops` from the optional `Server/ChestDrop.json`, by tag then `minLevel`, with `find`
  at the highest `minLevel` not above a level (official `findChestDropConfig`); a repeated tag and
  level, or a tag whose lowest `minLevel` is not 1, fails the load (official
  `rewriteDropTagExcelConfig`). `sourceType` is kept on the row. 3 unit tests seen failing on a
  `todo!()` stub (the unknown-field one passed on serde alone); the fixture rows and the ignored
  `the_real_pack_drop_overlays_match_the_seed` were written after. Against the rebuilt 7.2.0
  directory and zip every ignored real pack test passes (10): 15,708 drop rows (13,823 plus
  1,885), `1000100` empty, 1,771 chest drop rows, and `解谜低级蒙德` at level 25 naming
  `52010400`, which the drop table holds.
- [11-18-2026] (20:36:09) M1 audit gaps on `feat/resources-name-lookup-area-polygon`.
  `NameIndex::name`: each language keeps `by_id`, its entries' indexes sorted by kind, id and name,
  built in `from_rows`, so an id with several names gives the least in plain string order
  whatever the input order, and an unknown id, kind or language gives `None`; tests seen failing
  against a `todo!()` first.
  `WorldAreaShapes` (level 1 polygons by `areaID1`) and `AreaPolygon::contains` (official
  `isInSimplePolygon` on x and z) from `BinOutput/Scene/WorldArea`, read into
  `SceneTables::world_area_shapes` with the `Scene` area; an `id1` twice in one file fails the
  load. Deviation: the directory is optional and always read when present, since `load` does not
  see 039's switch; the 7.2.0 pack's 16 files load (golden: scene 3's 49 shapes, area 1 holds
  `(2500, -1500)` and not `(2400, -2550)`, inside its bounding box). `scene_of_file` moves to
  `binout/mod.rs` with the suffix as a parameter. Gate passes.
- [11-18-2026] (20:51:58) Review fixes on `feat/resources-name-lookup-area-polygon`.
  `AreaPolygon::contains` is documented as official `isInSimplePolygon`, not the 0.001-tolerant
  `InteriorCheckablePolygon` strip test official's level 1 area check runs, whose load-time build
  is not ported either. `the_scene_of_a_world_area_file_comes_from_its_name` tests the
  `_worldArea.json` suffix the loader uses (seen failing with `_WorldArea.json`); the test list
  now names `a_level_one_id_twice_in_one_file_fails_its_read`.
- [11-18-2026] (21:04:33) `GatherRow.point_location` (`pointLocation`, `POINT_AIR` on 329 of the
  763 7.2 rows, empty otherwise) for 048's in-air born type.
- [11-18-2026] (21:40:00) `EnvAnimalGatherRow` and `MonsterTables::env_animal_gathers` (049),
  keyed by (`AnimalEntity`, `animal_id`), with a parse test, a fixture row and the 7.2 counts in
  the ignored real pack test (64 rows; lizard 28010201 gives one 100083).
- [11-18-2026] (21:43:01) 055's artifact and furniture grant
  (`feat/player-core-reliquary-furniture-grant`), written into "Rows and fields other plans
  declare": `ReliquaryRow` depots and `append_prop_num`, `FurnitureRow.stack_limit`, the new
  `ReliquaryMainPropRow` and `ReliquaryAffixRow` in the `Item` area with the two optional weight
  overlays (`server/reliquary_weight.rs`). Parse and overlay tests seen failing first (the overlay
  merge on a `todo!()` stub); made-up fixture rows; `the_real_pack_item_rows_match_the_7_2_data`
  pins 81543 and 81544 (depots 4000 and 501, 3 and 4 sub stats), 66 main prop and 350 affix rows
  and passes against the 7.2.0 directory. The pack has no weight overlay yet (018). Not added:
  `ReliquaryLevelExcelConfigData` and `ReliquarySetExcelConfigData`, which only upgrade and set
  bonuses read.
- [11-18-2026] (22:01:17) `FurnitureRow.special_furniture_type` for 055's virtual furniture
  refusal; the parse test and the real-pack test (46 virtual rows, 376102 with no `stackLimit`)
  pass against the 7.2.0 directory.
- [11-18-2026] (23:55:58) `ScenePointArrays` pulled into M2 for 048's point array platforms
  (`SetPlatformPointArray`): `PlatformPoint` also reads `time`, `rotAxis`, `rotSpeed`,
  `arriveRange` and `isReachEvent`; the folder is optional. Three parse tests (two seen failing on
  a `todo!()` stub; the duplicate one tests `Table`), an empty-pack test, and the real-pack scene
  test now pins 1,550 arrays.
- [11-19-2026] (01:03:18) 056 agent: `AvatarLevelExcelConfigData`, `ReliquaryLevelExcelConfigData`,
  `ReliquarySetExcelConfigData` and `EquipAffixExcelConfigData` loaded; promote cost and caps,
  material type and item use, weapon type, artifact equip type, set and rank, and affix prop value
  read; fixture and 7.2.0 real-pack tests pass.
- [11-19-2026] (02:16:25) Scene routes and chest drop fixes (`feat/world-gadget-platform-routes`,
  human): `SceneTables.routes` is `SceneRoutes` from the 7.2 `BinOutput/LevelDesign/Routes` (pack
  format 2.1), and `DropTables.chest_drop_fixes` is `ChestDropFixes` from the optional
  `Server/ChestDropFix.json`. Parse tests seen failing on `todo!()` stubs; the real-pack scene test
  pins 11,636 routes and seelie route 310600152.
- [11-19-2026] (03:01:09) 039 and 046 agent (`feat/world-group-weather-gate`): `SceneTables`
  reads `weather_areas` from every `Scripts/Scene/<N>/scene<N>_weather_areas.json`
  (`WeatherAreaShapes` by `area_id`, an `area_id` twice fails the file; none without
  `Scripts/Scene`), and `WeatherRow` reads `maxHeightStr` as `max_height` (empty is none, anything
  else not a number fails the load). Fixture and 7.2.0 real-pack tests: 85 scenes, 348 areas in
  scene 3, 151 of them `isAccurateBorder`.
- [11-19-2026] (04:44:35) On `feat/world-combat-gadget-hp-drop-tags`: `GadgetTables` gains `props`
  (`GadgetPropRow`), `curves` (`GadgetCurveRow` by level) and `configs` (`GadgetConfigs`,
  `BinOutput/Gadget` property blocks), `GadgetRow` gains `json_name`, and `DropTables` gains
  `monster_drop_tags` from the optional `Server/MonsterDropTag.json` (`ChestDrops` rows). Real-pack
  test: 327 prop rows, 200 curve levels, 12,396 configs, 1,150 tag rows. Parse tests seen failing on
  `todo!()` stubs.
- [11-19-2026] (05:59:57) Scene point fields for the team revive (`feat/world-combat-revive`):
  `ScenePoint` reads `type` as `point_type: ScenePointType` (`Normal`, `Tower`, `Portal`,
  `Other`) and `unlocked`, and `ScenePointKind::is_trans_point` is true for `SceneTransPoint`,
  `VirtualTransPoint` and `DungeonEntry`, for 041's official `getNearestUnlockedSceneTransPoint`.
- [11-19-2026] (09:46:23) From 058_QUEST_CORE: `RewardRow` (`RewardExcelConfigData`, in the `Drop`
  area as `DropTables.rewards`) and `reward::items` are built on 058's branch with a different
  contract than designed above: `reward::items(&ResourcePack, RewardId) -> Result<Vec<ItemCount>,
  RewardError>`, `RewardError` being an unknown id or a `u32` overflow, with equal items merged
  and sorted by item id (official `getItemParamsByRewardIds`), so
  `reward_items_returns_the_rows_items_in_order` no longer applies. The exp and currency columns
  (`avatarExp`, `playerExp`, `fetterExp`, `resin`, `hcoin`, `scoin`) become items 101, 102, 105,
  106, 201 and 202 at load (official `rewriteConfig`). Rows with `level` or `promote_level` are not
  split out: 7.2 rows carry neither.
- [11-19-2026] (15:05:17) On `feat/script-m5-scene-calls`: `LevelTagRow::level_tag_name` (`levelTagName`, every 7.2
  row has one) for 053's `GetLevelTagNameById`; fixture and real pack tests assert it.
  `LevelTagGroupsExcelConfigData` is still not loaded, which keeps 053's level tag series and
  cooldown calls unbound.
- [11-19-2026] (15:31:01) On `feat/script-m5-scene-calls`, review fixes: `SceneTagRow::is_skip_loading`
  (`isSkipLoading`, true on 905 of the 1236 7.2 rows) for the terrain reload 039 has not built,
  and `SceneRow::is_transient_dungeon` (a `SCENE_DUNGEON` row without
  `SCENE_SUB_TYPE_PERSISTENT_DUNGEON`) for 039's tags and 057's points. Fixture, unit and real
  pack tests assert both.
- [11-19-2026] (21:48:50) From 054 (`fix/player-core-profile-pictures`): `ProfilePictureRow`
  gains `unlock_type` (`ProfilePictureUnlockType`), read from the obfuscated `FBFBNKHLFAO` through
  a serde alias as the rule 3 exception written above, and `ItemUseOp` gains `GainNameCard` and
  `UnlockProfilePicture`. Tests: `a_7_2_profile_picture_row_reads_its_obfuscated_unlock_type`, and
  the real pack player and material tests (the 7.2 counts by unlock type, 210001 and 320001).
- [11-19-2026] (21:57:00) 056 now names the depot's group field `skillDepotAbilityGroup`, as 7.2 spells it; the
  "056's `abilityGroup`" above predates that.
- [11-19-2026] (21:59:49) Server-side-only data this plan meets is recorded in 079 entries
  `079#gadget-and-monster-controllers`, `079#vision-level-grid-widths-and-ranges`, `079#drop-trees`,
  `079#chest-drop-tags`, `079#chest-drop-fields-in-group-scripts`, `079#scene-point-arrays`,
  `079#activity-schedules-and-conditions`, `079#gacha-banners-and-pools`.
- [11-20-2026] (06:12:00) `fix/world-combat-forward-raw-invokes`:
  `DefaultAbilities.non_humanoid_move_abilities` reads 7.2's `ECKEKIALKKH` through a serde alias,
  a second rule 3 exception beside `FBFBNKHLFAO` (evidence in 018's row). The alias goes once the
  7.2 rename table names the key.
- [11-20-2026] (06:47:38) On `feat/player-core-gain-avatar-on-use`: `MaterialType` gains `Avatar`
  (`MATERIAL_AVATAR`, all 133 7.2 avatar cards), read by 055's avatar card use count. The real
  pack test `the_act_one_avatar_cards_classify_and_name_their_avatars` asserts it for 1021, 1015
  and 1006.
- [11-20-2026] (13:45:00) On `feat/player-core-weapon-awaken-skins`: `AvatarWeaponSkinRow` (26
  7.2 rows, keyed by `weaponSkinId` with the scrambled key as an alias for older packs) and
  `ItemUseOp::AddWeaponSkin`. Fixture and real pack tests in `tests/load.rs`, seen failing first.
- [11-20-2026] (15:44:36) Review fix on `feat/player-core-weapon-awaken-skins`: the
  `AvatarWeaponSkinRow` alias for `FBONEHOCBGM` is recorded as the third rule 3 exception, beside
  `FBFBNKHLFAO` and `ECKEKIALKKH`; it goes once `packs/7.2.0` is rebuilt from a pack repository
  main with the weapon skin name map.
- [11-20-2026] (13:44:26) On `feat/script-level-tag-and-reminders`: `LevelTagGroupsExcelConfigData` loads as
  `LevelTagGroupsRow` (keys verified by shape against the 7.2 client, aliases as rule 3
  exceptions) with `SceneTables::level_tag_series`, and `scene<N>_environment.json` as
  `EnvironmentZones` (`079#scene-environment-zones`), both for 053's follow-up batch. Unit tests in
  `environment_zone.rs` were seen failing on a `todo!()` stub first; the fixture and real pack
  assertions in `tests/load.rs` were written with the loaders and not seen failing apart from them.
- [11-20-2026] (15:55:01) Review fixes on `feat/script-level-tag-and-reminders`:
  `SceneTables::level_tag_subgroup` (official `getLevelTagSeriesGroupPair`) for 039's narrowed
  `change_level_tag`, its fixture and real pack assertions seen failing on a `todo!()` stub
  first. The earlier entry's loader
  assertions were then seen failing too: with `level_tag_series` returning `None` the fixture and
  real pack tests fail at its asserts, and with the environment zones loaded empty both fail at
  the zone asserts; each passes again restored.
- [11-20-2026] (17:01:21) On `feat/resources-located-pack-names`: `DefaultAbilities` reads
  `defaultTeamAbilities` and `nonHumanoidMoveAbilities` by name only, the `ECKEKIALKKH` alias
  dropped, now that 018's 7.2 binout table names both; the unit test reading an obfuscated key as
  absent was seen failing with the alias in place, and the real pack ability test (six
  `TeamAbility_*` lists, Arlecchino's `LimitHpDebtsByTagMixin` ratio and tags) failed on the old
  pack and passes on the rebuilt one. `drop::cycles` counts the rows that close a drop loop, logged
  by the load and failed by the pack tool's `validate --strict`, and `dangling_references` is
  public and counts by `<Table>.<field>`; their tests were seen failing on `todo!()` stubs first.
  The rebuilt 7.2 pack has no drop cycle and no dangling reference. `LevelEntity` stays blocked on
  client evidence.
- [11-20-2026] (17:27:00) Review fixes on `feat/resources-located-pack-names`: `drop::cycles` now
  walks as official `checkIsDropTreeHasLoop` does, taking the material table: a material is
  followed only through its `ITEM_USE_OPEN_RANDOM_CHEST` drop, before any drop row of the same id,
  and a drop row only through entries with a nonzero weight and maximum count (a decimal count's
  maximum is its floor plus one, as official, so `"0.0"` still counts); it returns ids, since a
  loop can close on a material. Tests for a chest material loop, a material shadowing a drop row
  and entries that cannot roll were seen failing on a `todo!()` stub first. The heal tag
  predicate's `type_name` is `ByHealTag`, `EKFEGIIACOL` parsing as the exception, its test seen
  failing first. The `WorldSpawnRow` note matches 018's `Spawns.json`-only seed. The merge order
  is recorded on the M3 task: this branch waits for the pack branch to merge and `packs/7.2.0` to
  be rebuilt.
- [11-20-2026] (21:50:02) On `feat/world-group-followups` (review fixes): "Rows and fields other plans declare"
  names 046's `RefreshPolicyRow` and its tests, and `WorldSpawnRow`'s optional `refreshId`, test
  extended in `world_spawn_rows_are_keyed_by_scene_and_group` and seen failing first.
- [11-20-2026] (23:24:10) From 072's `feat/feature-widget-quick-use`: `Area::Widget` (in `ALL`)
  with `WidgetTables` in `binout/widget.rs`: `BinOutput/WidgetNew/ConfigWidgetNew.json`'s
  `widgetConfigMap` as `WidgetRow`s by material and `cdGroupConfigMap` as `CdGroupRow`s, each row
  carrying the legacy `BinOutput/Widget/ConfigWidget.json` `$type` of the same material (072's
  fallback kind map), and the lunch box revive and heal sets. Either file absent loads empty; the
  7.2 pack holds 104 widgets and 44 cooldown groups. `$type` stays as the pack spells it until
  018's name map renames the hashes.
- [11-21-2026] (02:44:33) From 068's `feat/feature-craft-social-leftovers`: `ItemUseOp` gains
  `UnlockCookRecipe`, `UnlockForge` and `UnlockCombine` (`ITEM_USE_UNLOCK_COOK_RECIPE`,
  `ITEM_USE_UNLOCK_FORGE`, `ITEM_USE_UNLOCK_COMBINE`, param 0 the row id), pinned by
  `recipe_and_formula_items_read_their_unlock_ops`.
- [11-21-2026] (03:05:43) For 050 and 057's `DungeonEntryInfoReq`: `ScenePoint.dungeon_ids`
  (an entrance's `dungeonIds`), `DungeonRow.serial_id` with `DungeonRow::BOSS`, and
  `DungeonSerialRow` (`maxTakeNum`, `takeCost`) in `DungeonTables.serials`; the minimal pack
  carries one serial row.
- [11-21-2026] (03:45:28) For 050's daily domains: `DailyDungeonRow` (`DailyDungeonConfigData`,
  64 7.2 rows, required) in `DungeonTables.dailies`, keyed by `id`, with the seven weekday lists
  and `DailyDungeonRow::on(week_day)` (Monday 1 to Sunday 7), and `ScenePoint.dungeon_random_list`
  (`dungeonRandomList`). 7.2 keeps Saturday under the obfuscated `CHGDPBMNDEF`, read as
  `saturday` through a serde alias, a rule 3 exception beside `FBFBNKHLFAO`: it is the one key
  equal to `wednesday` on all 64 rows, where the other three obfuscated keys equal `sunday`
  (evidence in 018's row and 050). The minimal pack carries one row. Tests: the alias on a 7.2
  row, the weekday mapping, the scene point's random list and the fixture row.
- [11-21-2026] (05:11:17) From 069's `feat/feature-exploration-handbook`: `Area::Exploration` (in
  `ALL`) with `ExplorationTables` in `excel/exploration.rs`, nine excel tables:
  `ExploreAreaTotalExp`, `ReputationCity`, `ReputationLevel`, `ReputationExplore`,
  `ReputationQuest` and `ReputationEntrance` (`*ExcelConfigData`), `InvestigationConfigData`,
  `InvestigationTargetConfigData` and `InvestigationMonsterConfigData`. A missing
  `mapMarkCreateType` reads `AfterUnlock`. The design listing is the owner's to update.
- [11-21-2026] (05:37:33) For 050's `daily_entrances`: `DungeonEntryRow.is_show_in_adv_handbook`
  (`isShowInAdvHandbook`, 51 7.2 rows), official's handbook column, with a row test and the 7.2
  pack count.
- [11-21-2026] (05:31:07) 064 built `Area::Shop` (`excel/shop.rs`): `ShopTables` with the shop, goods, mall
  entrance, rotate, battle pass schedule, level, mission and reward, and product id, mcoin and card
  tables. Shop types and open states are read by name into official codes (an unknown shop type
  drops its row). The 7.2 battle pass reward lists are read through serde aliases of their
  scrambled keys, matched value for value against AstaPS-Resource; the cycle point cap and the
  mcoin base and first-purchase keys stay unmapped. The minimal pack carries the shop tables
  empty. Tests: shop type and open state codes, goods row fields, the reward aliases.
- [11-21-2026] (07:06:18) 064 review fixes in `excel/shop.rs`: `BattlePassScheduleRow` reads the
  cycle point cap through the `KJCEFNKLGBO` alias (both scrambled keys are 10000 on every row),
  and `ShopmallRecommendConfigData` loads as `ShopmallRecommendRow` with its `RecommendCond`s
  (the scrambled `LEEOGLHOKII` param by alias, the empty padding cond as `None`); the minimal
  pack carries it empty.
- [11-21-2026] (07:11:03) 051 added `GalleryRow` (`excel/gallery.rs`, `GalleryExcelConfigData`)
  to `DungeonTables::galleries`, named fields only: the 7.2 pack's `isEnableMpPrepare` holds 3.4's
  `isPermitInputInPrepare`, and the real mp prepare switch and `galleryMpType` stay scrambled.
- [11-21-2026] (18:58:05) `monster_base_props` keeps a base flat when no grow entry with a curve
  names its prop, as official `Creature::calcLevelPropByLevel` skips a `grow_curve` of 0, and
  needs the level curve row only for a prop that has one. Story Dvalin 29010101 and 29010103 carry
  only empty `propGrowCurves` entries in the 7.2 pack, so they spawn with HP 200, ATK 100, DEF 0.
  Tests: `monster_base_props_keep_a_base_without_a_grow_curve_flat` (empty, `GROW_CURVE_NONE` and
  untyped entries) and `the_real_pack_story_dvalin_keeps_its_flat_bases_at_any_level`.
- [11-21-2026] (18:29:37) 044 added `SceneRow.level_entity_config` (`levelEntityConfig`, named in
  7.2) and `AbilityTables.level_entities`, every `BinOutput/LevelEntity` config by name (the first
  in path order kept) as `LevelEntity { avatar_abilities }`. 7.2's `KNNDIKNGIJP`
  (`avatarAbilities`) and the entry's `FNKFMMKPGBP` (`abilityName`, an alias on `EntityAbility`)
  are read through serde aliases, rule 3 exceptions with their evidence in 018, until 018's
  `LevelEntity` table names them. Tests: both keys on a 7.2 shaped config, the folder load, and
  the real pack's scene 20020 naming `Level_Dvalin_S00` with `Dvalin_S01_AirGun`.
- [11-21-2026] (23:55:55) `LevelEntity` gains `abilities` (7.2's `IBCDACLGKLN` through an alias,
  018's evidence), the scene entity's list; tests on both key shapes and the real pack's
  `Level_Dvalin_S00` (`Dvalin_S00_ResetSkyBox`).
- [11-21-2026] (21:58:07) On `feat/script-dungeon-tower-bindings`, for 057's `roster_dungeons`:
  `DungeonRosterRow` (`DungeonRosterConfigData`, 1 7.2 row, required) in `DungeonTables.rosters`,
  `openTimeStr` through the tower's `local_time`; the minimal pack carries one row. Tests: a 7.2
  row and the fixture and real pack loads.
- [11-21-2026] (22:21:58) `SceneTables::climate_areas` (`feat/script-scene-tips-level-tags`, for
  053's climate area bindings): `ClimateAreaTypes` from each
  `Scripts/Scene/<N>/scene<N>_climate_areas.json`, the area's official `JsonClimateType` code
  (`Normal` 0 to `TsurumiRegionalMist` 13, the 3.4 `enumStrToVal` order) by `area_id`; an
  unknown name or an id twice fails the file. Only the type is read, as official
  `findClimateAreaConfig`'s callers in the script lib need nothing else; the polygons, heights
  and trans points wait for a climate meter. The 7.2 pack holds 23 such files. Tests
  `climate_areas_read_each_type_name_as_its_code`,
  `an_unknown_type_or_an_area_twice_fails_the_read` (both seen failing first), the fixture's
  scene 3 area and the real pack's scene 20114 `ColdMonster`.
- [11-21-2026] (23:13:00) The climate area files are server data; the pack's 7.1-era set and how to
  record the newer scenes' areas are in `079#scene-climate-areas`.
- [11-21-2026] (22:54:35) Design, for 062's push tips and 053's activity bindings
  (`feat/script-activity-schedule-reads`): `ActivityTables` gains `push_tips`
  (`ActivityPushTipsRow`, `NewActivityPushTipsConfigData`: `pushTipsId`, `activityId`) and
  `treasure_seelie_regions` (`TreasureSeelieRegionRow`, `TreasureSeelieRegionExcelConfigData`:
  `id`, `openDay` and `chestGroupId`, the last read through the `BCOAHGHJBDM` alias, 018's
  evidence), both files optional. Tests: both row shapes, and the real pack's 226 and 6 rows.
- [11-21-2026] (23:16:38) On `feat/script-widget-bindings`, for 072 and 053: `WidgetRow::capture_tag_array`
  and `CaptureRow` (`CaptureExcelConfigData`, 151 7.2 rows, required) in `MonsterTables::captures`
  with `capture_tags`; the minimal pack carries one row. Tests: both spellings of a capture row,
  a capture widget row, and the fixture and real pack loads.
- [11-21-2026] (23:35:46) Widget review fix: the two `CaptureRow` aliases are named as rule 3
  exceptions, with their evidence in 018.
- [11-21-2026] (23:34:53) On `feat/script-gallery-world-kinds`, for 053's gallery kind calls:
  `CoinCollectSkillRow` (`CoinCollectSkillExcelConfigData`, 6 7.2 rows) and
  `InstableSprayBuffRow` (`InstableSprayBuffExcelConfigData`, 23 rows, `sgv`) in
  `ActivityTables`, both optional. 7.2 scrambles `rechargeSpeedFaster` and 018's map does not
  name it yet, so by rule 3 `recharge_speed_faster` reads false on a 7.2 pack until the client
  confirms the key (018's pending line). Tests: the 7.2 key shape, the buff row, and the real
  pack's six skills and buff 22.
- [11-21-2026] (23:19:22) `HuntingClueMonsterExcelConfigData` and
  `HuntingClueGatherExcelConfigData` load into `ExplorationTables` (14 and 4 rows on the real
  pack); `HuntingMonsterRow` gains `level`, `revise_level_id`, `affix`, `suite_id` and
  `initial_pose`, and `BlossomChestRow` its `refreshType`.
- [11-21-2026] (23:31:17) On `feat/script-world-records-bindings`: `GadgetChainRow` (`GadgetChainExcelConfigData`,
  11 7.2 rows, required) in `GadgetTables.chains`; the minimal pack carries two rows. Tests: the
  row, the fixture and the real pack loads.
- [11-22-2026] (00:22:00) Design, for 069's `group_link` and 053's group link bindings
  (`feat/script-group-link-bindings`): `ExplorationTables` gains `group_link_bundles`
  (`GroupLinksBundleRow`, `GroupLinksBundleExcelConfigData`: `id`, `groupList`, `hintGroup`,
  `hintRadius`, `reviseLevel`, `rewardId`, `rewardType` (`NONE` or `FINISH`),
  `isDefaultShowMark` and the server-only `isDefaultActivate`, false when absent as on every 7.2
  row, `079#group-link-bundle-server-fields`) and `group_link_rewards`
  (`GroupLinksBundleRewardRow`, `GroupLinksBundleRewardExcelConfigData`: `rewardId`, `dropID`),
  both required; the minimal pack carries one row of each. Tests: a 7.2 bundle row and a bare
  one, a reward row with and without `dropID`, the real pack's 564 and 43 rows and bundle
  20160112 on group 133001184.
- [11-22-2026] (02:30:00) Group link review: `GroupLinksBundleRow::is_default_show_mark` keeps the
  7.2 `isDefaultShowMark`; the AstaPS-Resource naming conflict is a recovery task (Tasks).
- [11-21-2026] (23:55:14) Design, for 062's effigy and slab dungeons and 053's effigy and slab bindings
  (`feat/script-effigy-channeller-bindings`): `ActivityTables` gains `effigy` (`EffigyTables`:
  `EffigyChallengeExcelConfigData` `id`, `dayIndex`, `dungeonId`, `limitingConditionVec`;
  `EffigyDifficultyExcelConfigData` `id`, `challengeId`, `monsterDifficulty`, `monsterLevel`;
  `EffigyLimitingConditionExcelConfigData` `id`, `conditionType`, `conditionParam1`,
  `conditionParam2`, `exclusiveId`; `EffigyChallengeV2ExcelConfigData` `id`, `dayIndex`,
  `normalDungeonId`, `challengeDungeonId`, `challengeSkillIdList`;
  `EffigyChallengeV2DifficultyExcelConfigData` `id`, its largest id the highest difficulty, as
  the overall row's scrambled `OMJKCLDNLGK` holds the same 4) and `slab` (`SlabTables`:
  `ChannellerSlabLoopDungeonExcelConfigData` `id`, `openDay`, `limitingConditionVec`;
  `ChannellerSlabLoopDungeonDifficultyExcelConfigData` `id`, `stageId`, `difficulty`,
  `dungeonId`; `ChannellerSlabLoopDungeonConditionExcelConfigData` `id`, `conditionType`,
  `conditionParam1`, `exclusiveId`; `ChannellerSlabLevelExcelConfigData` `id`, `groupID`,
  `rewardID`; `ChannellerSlabDungeonExcelConfigData` `dungeonID`, `rewardID`), every file
  optional. Difficulties read as the 3.4 codes (`NONE` 0 to `EXPERT` 4) from either prefix;
  condition types as enums with an `Other` for the rest. Lookups `EffigyTables::difficulty`,
  `v2_highest_difficulty`, `v2_level_of_challenge_dungeon`, `SlabTables::loop_difficulty` and
  `camp_of_group`. Tests: each row shape, and the real pack's row counts (7, 28, 134, 4, 4, 7,
  12, 85, 9, 3).
- [11-22-2026] (00:35:02) On `feat/script-effigy-channeller-bindings`: the effigy and slab tables as designed
  above; the V2 difficulty table reads 4 rows, as its key-0 row is dropped. Tests seen failing
  first.
- [11-22-2026] (01:40:00) Design, for 062's expedition kind and 053's expedition bindings
  (`feat/script-activity-world-event-bindings`): `ActivityTables` gains `expedition_challenges`
  (`ExpeditionChallengeRow`, `ExpeditionChallengeExcelConfigData`: `id`, `groupId`, `unlockTime`
  in hours and `rewardId`, all named in 7.2), optional like the rest of the area. Tests: the row
  shape, and the real pack's 7 rows (challenge 1 on group 133209058 at hour 0, challenge 7 at hour
  144).
- [11-22-2026] (02:45:00) Built as designed: `ExpeditionChallengeRow` in
  `ActivityTables::expedition_challenges`; the real pack test seen failing before the file was read.
- [11-22-2026] (01:13:24) Design, on `feat/script-gallery-ability-bindings`, for 051's gallery
  ability groups and 053's mist trial bindings: `GalleryRow` gains `ability_group_list`,
  `team_ability_group_list`, `selectable_ability_groups` and
  `selectable_team_ability_group_list` (string lists, all four named in 7.2, empty when absent);
  `ActivityTables` gains `mist_trial_levels` (`ActivityMistTrialLevelRow`,
  `ActivityMistTrialLevelDataExcelConfigData`, optional: `id`, `scheduleId`, `dungeonId`,
  `serverGlobalValueKey`, all named in 7.2, 27 rows). Tests: a 7.2 gallery row with the lists, a
  7.2 level row, and the real pack's gallery 7007 selectable list and level 16's key.
- [11-22-2026] (03:36:49) Design, for 062's vintage and luminance kinds and 069's region search
  lookup (`feat/script-activity-bundle-play-bindings`): `ActivityTables` gains
  `vintage_presents` (`VintagePresentRow`, `ActivityVintagePresentExcelConfigData`: `presentId`,
  `openOrder`, `openDay`, `groupIdList`, `rewardId`) and `luminance_stages`
  (`LuminanceStageRow`, `LuminanceStoneChallengeStageExcelConfigData`: `stageId`, `bundleID`,
  `dayIndex`), optional like the rest of the area; `ExplorationTables` gains `region_searches`
  (`RegionSearchRow`, `RegionSearchExcelConfigData`: `id`, `searchGroupId`) and
  `region_search_conds` (`RegionSearchCondRow`, `RegionSearchCondExcelConfigData`: `id`,
  `groupId`, `regionList`), both optional. All named in 7.2. Tests: each row's shape, and the real
  pack's 24 presents (present 1 on group 133002168, stage 1, day 3), 5 stages (stage 1 on bundle
  50790101) and the region search rows (play 1001 on group 100101, 5 conds).
- [11-22-2026] (03:56:00) Built on `feat/script-activity-bundle-play-bindings`, tests seen failing
  first: `VintagePresentRow`, `LuminanceStageRow`, `RegionSearchRow` and `RegionSearchCondRow`,
  `AreaLoad::optional_table` for the two exploration files, and both real-pack tests.
- [11-22-2026] (03:18:45) Design, for 053's multistage and char amusement bindings
  (`feat/script-multistage-char-amusement-bindings`): `ActivityTables` gains `char_amusement`
  (`CharAmusementTables`, `excel/char_amusement.rs`): `ActivityCharAmusementLevelExcelConfigData`
  `levelId`, `galleryId`, `singleTarget`, `mpTarget`, `trialAvatarList`;
  `ActivityCharAmusementStageExcelConfigData` `stageId`, `dayIndex`, `levelList`;
  `ActivityCharAmusementOverallExcelConfigData` `scheduleId` (its `randomLevelCount` only serves
  the random stages, which need the server-only pool). Lookup
  `CharAmusementTables::level_of_gallery` (official `findLevelConfigByGalleryId`). The overall
  row's `dungeon_id` and level pool are server-only (079#char-amusement-overall-server-fields).
  Tests: the row shapes, and the real pack's counts (52, 14, 3).
- [11-22-2026] (04:43:07) On `feat/game-quest-npc-spawn`, for 046: `NpcBornGroups` from
  `BinOutput/Scene/SceneNpcBorn/scene<N>_npcborn.json` into `SceneTables::npc_born`, empty when
  the pack has no folder (the 7.2.0-next pack has none). Tests
  `a_scene_npc_born_file_keeps_each_groups_suites` and
  `a_file_with_only_its_scene_id_has_no_groups`, seen failing on `todo!()` first.
- [11-22-2026] (03:56:48) Design, on `feat/script-fungus-fighter-bindings`, for 062's fungus fighter
  kind and 053's fungus fighter bindings: `ActivityTables` gains `fungus` (`FungusTables`, every
  file optional, all fields named in 7.2: `FungusExcelConfigData` `id`, `campId`,
  `captureMonsterId`, `configId`; `FungusCampExcelConfigData` `campId`, `unlockDay`;
  `FungusBaseExcelConfigData` `activityId`, `fungusFighterTeamNum`;
  `FungusTrainingDungeonExcelConfigData` `dungeonId`, `unlockDay`, `validFungusIdList`;
  `FungusPlotDungeonExcelConfigData` `dungeonId`, `plotStageId`, `unlockDay`, `validFungusIdList`,
  `lockedFungusIdList`) with `FungusTables::by_capture_monster`. Tests: the row shapes, and the
  real pack's 10, 5, 1, 10 and 6 rows (fungus 4 captured as 26090491 in camp 5, dungeon 8101 open
  on day 1 with fungus 1, 5, 9 and 10, plot 8116 locking 1, 3 and 4).
- [11-22-2026] (04:16:06) Built as designed: `FungusTables` in `ActivityTables::fungus`
  (`excel/fungus_fighter.rs`); the row and real pack tests seen failing on `todo!()` first.
- [11-22-2026] (04:52:39) `FungusCampRow` gains `group_link_id` (`groupLinkId`, named in 7.2) for 062's camp
  groups; the row test and the real pack's camp 5 (bundle 20170105, group 133301512) written
  first, seen failing to compile on the missing field.
- [11-22-2026] (04:50:12) Batch 17 (053, 062) loads no rogue table: the roguelike and rogue diary
  runtimes are not built, so `RogueDungeonCellExcelConfigData`, `RogueStageExcelConfigData`,
  `RoguelikeCardExcelConfigData` and the `RogueDiary*` tables stay unread. Scrambled in 7.2 and
  needing client recovery before a runtime can use them: `RogueSequenceExcelConfigData`'s cell
  type ranges, `RogueMonsterPoolExcelConfigData`'s pools and
  `RogueDiaryRoundRoomExcelConfigData`'s room pools.
- [11-22-2026] (06:07:08) Design, on `feat/script-hide-and-seek-bindings`, for 051's hide and seek kind and
  062's `hide_and_seek.rs`: `ActivityTables` gains `hide_and_seek` (`HideAndSeekTables`,
  every file optional): `HideAndSeekMatchExcelConfigData` as `HideAndSeekMapRow` (`id`,
  `galleryID`, `groupId`, `sceneId`, `durationList`, `transportPointList`),
  `HideAndSeekSkillExcelConfigData` as `HideAndSeekSkillRow` (`id`, `skillCategory` as
  `HideAndSeekCamp`, `skillSubCategory` as `HideAndSeekSlot`, `isDefault`, and the server-only
  `galleryAbilityGroupIndex`, absent in 7.2, 079#hide-and-seek-skill-gallery-indexes) and
  `ActivityHideAndSeekBasicConfigData` as `HideAndSeekBasicRow` (`id`, `activityID`,
  `skillList`), with `basic_of_activity` and `default_skill` (official
  `getDefaultSkillConfigId`). Tests: the row shapes; the real pack's 27, 14 and 2 rows, map
  1001039 on group 133002118 with gallery 7055, and 5111's defaults.
- [11-22-2026] (10:50:48) Built on `feat/script-hide-and-seek-bindings` as designed: `excel/hide_and_seek.rs` with its
  unit tests and the real pack test, all passing.
- [11-22-2026] (11:12:43) Task boxes synced with main: the M2 gadget and monster binout configs
  (`crates/open-shen-resources/src/binout/{gadget,ability}.rs`), `monster_base_props`
  (`crates/open-shen-resources/src/formula/prop.rs`) and the M3 `LevelEntity` read
  (`crates/open-shen-resources/src/binout/level_entity.rs`) ticked. Left open: the standing
  later-milestone rows task and the `isDefaultShowMark` client recovery (069). Docs only.
- [11-22-2026] (12:06:56) `feat/player-core-destroy-material`, for 055's `DestroyMaterialReq`:
  `DestroyRule` on `MaterialRow`, `WeaponRow` and `ReliquaryRow`, and the two return lists on
  `MaterialRow` and `ReliquaryRow`. Test `the_real_pack_destroy_rules_match_the_7_2_data`, seen
  failing first.
- [11-22-2026] (17:00:36) For 062's treasure seelie, slab and summer time kinds
  (`feat/feature-activity-world-group-kinds`): `TreasureSeelieRegionRow` gains `scheduleId`,
  `SlabCampRow` its `stageID` and `waveID`, `SlabTables` gains `chapters` (`SlabChapterRow`,
  `ChannellerSlabChapterExcelConfigData`: `chapterId` as the key, `openDay`) and
  `ActivityTables` gains `summer_time_float_signals` (`SummerTimeFloatSignalRow`,
  `ActivitySummerTimeFloatSignalExcelConfigData`: `Id`, `groupId`), every file optional and
  every field named in 7.2. Tests: the new row shapes and the real pack's 4 chapters, 60 signals
  and region 1's schedule.
- [11-22-2026] (17:40:39) `HuntingMonsterRow` reads `refreshCond` (`HuntingRefreshCond`),
  `abilityGroup`, and the 3.4-only `huntingFinishType` and `associatedMonsterGroupId`;
  `HuntingRegionRow` reads `safeClueGroup` and `safeDestinationGroup` (069,
  `feat/feature-exploration-hunting-rest`).
- [11-22-2026] (17:47:19) `AvatarExtraLevelExcelConfigData` loaded for 056 as
  `AvatarTables.extra_levels` (`AvatarExtraLevelRow`: `fromLevel` the key, `toLevel`,
  `costItems`), with a fixture file and the real pack's two rows pinned in `tests/load.rs`.
- [11-22-2026] (19:14:28) For 052's custom furniture on `feat/world-home-rest`: `HomeTables` gains
  `custom_slots` (`CustomSlotRow`, `CusmtomGadgetSlotExcelConfigData` with the 7.2 names of its
  two part lists swapped back, 018) and `custom_configs` (`CustomConfigRow`,
  `CusmtomGadgetConfigIdExcelConfigData`), `HomeFurnitureRow.furniture_gadget_ids`, and
  `GadgetConfigs::custom_slots` reads `misc.customGadgetNode.slotMap`. Tests
  `a_custom_slot_row_reads_the_part_lists_7_2_names_the_other_way_round`,
  `a_furniture_row_reads_its_gadget_ids_and_a_config_row_its_gadget_and_item`,
  `a_custom_gadget_node_reads_its_slot_config_ids`.
- [11-22-2026] (12:28:31) Batch 21 (053, 062) on `feat/script-dormant-activity-bindings`:
  `excel/treasure_map.rs` (`TreasureMapExcelConfigData`, its region, bonus region and bonus
  solution tables; the solution column is scrambled in 7.2 and named by AstaPS-Resource),
  `excel/winter_camp.rs` (explore and battle stages) and `activity.rs`'s find hilichurl rows.
  Real-pack test `the_real_pack_treasure_map_winter_camp_and_find_hilichurl_rows_match_the_7_2_data`.
- [11-22-2026] (23:27:22) For 050's roster entrances: `ScenePoint.dungeon_roster_list`
  (`dungeonRosterList`, `DungeonRosterConfigData` ids; in 7.2 only scene 3 point 271, roster 1),
  with a fixture point in `binout/scene_point.rs`.
- [11-22-2026] (23:46:20) For 066's `ShowAvatarInfo.excel_info`: `AvatarRow` gains
  `prefab_path_hash`, `prefab_path_remote_hash`, `controller_path_hash` and
  `controller_path_remote_hash` (`PathHash`, named in 7.2), Ayaka's pinned in
  `the_real_pack_avatar_rows_match_the_7_2_data`, seen failing first.
- [11-22-2026] (19:08:34) Design and build, for 062's vintage camps
  (`feat/feature-activity-kind-bundles`): `ActivityTables` gains `vintage_camps`
  (`VintageCampRow`, `ActivityVintageCampChallengeExcelConfigData`: `id`, `groupBundleId`,
  `openDay`, `openOrder`, `openStageId`, all named in 7.2), optional like the rest of the area.
  Test: the real pack's 15 camps (camp 6 on bundle 20160112, stage 2, order 1, day 4).
- [11-22-2026] (12:08:28) Design, on `feat/script-scene-play-battle`, for 053's
  `CreateAsterMidGeneralRewardGadget`: `ActivityTables` gains `aster_mid_difficulties`
  (`AsterMidDifficultyRow` from the optional `AsterMidDifficultyExcelConfigData`, plain keys in
  7.2: `id`, `dropId`, `rewardId`, `resin`; `monsterLevel`, `recommendLevel` and `worldLevelVec`
  not read), keyed by id. Tests: the row shape, and the real pack's 9 rows (difficulty 1 drops
  210010000 with reward 9101 for 20 resin).
- [11-23-2026] (02:43:00) Built on `feat/script-scene-play-battle`: `AsterMidDifficultyRow` and
  `ActivityTables.aster_mid_difficulties`, as designed; both tests pass, with the touched crates'
  gate, after merging main.
- [11-23-2026] (04:20:07) For 062's slab camp rotation (`feat/world-gadget-general-reward-take`):
  `SlabTables` gains `previews` (`SlabPreviewRow` from the optional
  `ChannellerSlabPreviewExcelConfigData`: `activityId` as the key, `levelRewardGadgetID`, both
  named in 7.2). Test: `a_slab_preview_is_keyed_by_its_activity_and_reads_its_reward_gadget`.
- [11-23-2026] (05:00:48) Built the video key and group link default overlays
  (`server/video_key.rs`, `server/group_link_default.rs`, `feat/player-quest-video-keys`) with
  their unit tests: a key and a `u64::MAX` key land on their main, a default set either way, a
  repeated or unknown id and an unknown or numeric field refused. Tests seen failing on `todo!()` stubs, then passing. Gate:
  fmt and workspace clippy pass; `cargo test` passes on resources, player-quest,
  feature-exploration, proto, proto-base, transport and game.
- [11-23-2026] (06:58:00) For 048 (`feat/proto-base-escoffier-and-reward-plan`): `binout/gadget.rs`'s `VehicleType` gains
  the client-recovered `Sorush` 3, `Natsaurus` 4 and `ParamMove` 5; another name stays
  `Unrecovered`. Test seen failing first; resources tests pass.
- [11-23-2026] (07:01:31) Design and build, for 062's Lantern Rite salvage stages
  (`feat/feature-activity-lantern-salvage`): `ActivityTables` gains `salvage` (`SalvageTables`,
  `excel/salvage.rs`, both files optional): `SalvageStageDataExcelConfigData` as `SalvageStageRow`
  (`stageId`, `startDay`, `unlockCondId`, `landGroupLinkList`, `seaGroupLinkList`, and
  `salvageChallengeIdList`, scrambled in 7.2 as `BNEMHKEDABE`, read through an alias;
  AstaPS-Resource names it with the same values) and `SalvageChallengeDataExcelConfigData` as
  `SalvageChallengeRow` (`id`, `playType` as `SalvagePlayType` with its 3.4 code, `groupLinkId`),
  with `bundle_stage` (official `findSalvageStagePlayTypeByBundleId`). Tests: the 7.2 row shapes,
  the bundle lookup, and the real pack's 3 stages and 5 challenges. Written without compiling; not
  yet seen failing.
- [11-23-2026] (07:41:00) The salvage bundle lookup test seen failing against a `todo!()` stub
  first; resources tests pass with the 7.2 pack, the real pack's salvage rows among them.
- [11-23-2026] (07:45:48) For 062's GM fungus cultivation (integration L review fix, on
  `fix/game-integration-l-review`): `FungusTables` gains `cultivates`
  (`FungusCultivateExcelConfigData` `cultivateId`, `fungusId`, `taskId`, optional). Tests: the row
  shape, and the real pack's 10 rows with cultivate 1 on fungus 1 and task 4008120.
  Seen failing on a `todo!()` stub first; resources tests pass.
- [11-23-2026] (07:04:18) Designed the battle pass reward plan and death zone overlays
  (`server/reward_plan.rs`, `server/death_zone.rs`, `feat/resources-reward-plan-and-death-zone-overlays`)
  for 064, 053 and 069; tests written against `todo!()` stubs, not yet compiled.
- [11-23-2026] (07:34:19) Built both overlays as designed; the load tests were seen failing on
  `todo!()` stubs, then passing (the serde refusal tests pass on the derive alone). Gate: fmt and
  workspace clippy pass; resources tests pass with the 7.2 pack set.
- [11-23-2026] (09:00:39) For 062's slab detail (`feat/feature-activity-channeller-slab-detail`):
  `SlabPreviewRow` gains `activity_stay_time` (`activityStayTime`) and `SlabTables` gains
  `loop_previews` (`SlabLoopPreviewRow` from the optional
  `ChannellerSlabLoopDungeonPreviewExcelConfigData`: `activityId` as the key, `openDay`), all
  named in 7.2. Test: `slab_previews_read_the_stay_time_and_the_loop_dungeon_open_day`; the real
  pack holds 2 rows of each. Compiled; resources tests pass with the 7.2 pack.
- [11-23-2026] (11:24:23) On `feat/feature-exploration-fishing`: the fish rows and the gadget
  `fishingZone` designed for 048's fish pools and 069's fishing.
- [11-23-2026] (11:40:27) Built the home group, day exec and fleur fair section loaders on
  `feat/resources-home-group-and-fleur-fair-overlays` for 052, 051 and 062, with golden row tests
  and the temp pack load tests, each seen failing on a `todo!()` stub first (the serde refusal
  tests pass on the derive alone). Gate: fmt, workspace clippy with `-D warnings` and workspace
  tests pass.
- [11-23-2026] (12:19:52) On `feat/feature-exploration-fishing`: built the fish rows (`excel/fish.rs`) and `GadgetConfigs::fishing_zone`. `FishStockType` keeps
  `None` as its last variant, as serde's `other` must be. Tests seen failing on `todo!()` stubs
  of `feature_for` and the stock type codes first. Gate: fmt, workspace clippy with `-D warnings` and workspace tests pass.
- [11-23-2026] (16:45:00) `fix/world-home-batch7-follow-ups`: `BattlePassLevelRow::band` reads
  the band column (1 for levels 1 to 10, up to 5; none on the level 0 row), and
  `attach_reward_plans` takes the pack's bands and fails a plan row naming another option value
  (`option value 10 is not a level band`). `ShopTables::play_products` loads
  `ProductPlayDetailConfigData` (required; the minimal fixture pack gets an empty file), with
  `ProductPlayType` (official 3.4's codes through `from_code`; 7.2's discount types read as
  `Other`), `battle_pass_products` and `play_product`. Tests seen failing on `todo!()` stubs first.
- [11-23-2026] (17:40:55) 064's free recharge: `BattlePassScheduleRow` reads `extraPaidRewardId`
  and `extra_paid_add_point` through the scrambled `KMGNKDNHNOM` (both scrambled keys are 10000
  on every 7.2 row, the cycle cap keeps the other), `ProductPlayType::code` gives official's
  play type codes, and `ShopTables::config_id` finds a product's config id from any of its
  product ids. Test `a_7_2_battle_pass_schedule_reads_its_extra_reward_and_scrambled_extra_points`,
  seen failing with the alias removed.
- [11-23-2026] (17:41:45) On `feat/world-scene-death-zones-and-climate`: `common_polygon.rs` reads
  `scene<N>_common_polygons.json` into `SceneTables::common_polygons` (069's death zone matching and
  walk), and the climate area reader keeps each area's polygon and heights (`ClimateAreaShape`) for
  039's meter.
- [11-23-2026] (18:24:03) `Server/DailyAttendanceConfig.json` loads as `DailyTaskTables::attendance`
  with built-in defaults for 060's encounter points; tests seen failing on a `todo!()` default
  first.
- [11-23-2026] (19:20:37) `Server/ViewpointOneoff.json` loads as `SceneTables::viewpoint_oneoffs` (optional,
  a repeated viewpoint fails the load naming file and row) for 048's viewpoints; tests seen failing
  on `todo!()` stubs first.
- [11-24-2026] (01:30:00) For 050's `is_explorable`, on
  `fix/feature-achievement-handbook-domains-training`: `DungeonEntryRow.cond_comb` (`condComb`,
  `LogicType`) and `satisfied_cond` (`satisfiedCond`, a list of `DungeonEntryCond` with its `type`
  string and `param1`; the `{}` padding reads as an empty type), official's explore conditions, with
  a row test. 7.2 uses `LOGIC_OR` on 37 rows and only the `DUNGEON_ENTRY_CONDITION_LEVEL` and
  `_QUEST` types.
- [11-24-2026] (01:04:13) `json_climate_type_code` reads `ColdHideAndSeek` as 14, the 7.0 client's
  `JsonClimateType` addition (045 "Snezhnaya cold", `feat/world-ability-snezhnaya-cold`).
- [11-24-2026] (04:27:41) `ActivityMistTrialLevelRow` reads `openDay` and `trialAvatarIdList`, and
  `ActivityMistTrialAvatarRow` loads `ActivityMistTrialAvatarDataExcelConfigData` (89 rows in 7.2)
  as `ActivityTables.mist_trial_avatars`, for 062's mist trial kind (`feat/feature-activity-mist-trial-entry`).
- [11-24-2026] (14:39:22) `CoinCollectLevelRow` loads `CoinCollectExcelConfigData` (5 rows in 7.2)
  as `ActivityTables.coin_collect_levels`, for 051's coin collect result
  (`feat/m8-sweep-e-batch-3`).
- [11-24-2026] (23:55:52) `Server/HomeworldSceneAutoGen/` read as `HomeTables::block_centers` and the furniture
  row's `groupRecordType` for 052's home groups (`fix/world-home-furniture-groups`). Test seen failing on a `todo!()` stub
  first.
- [11-25-2026] (11:45:51) `NewActivitySaleExcelConfigData` read as `ActivityTables::sales` (`excel/activity_sale.rs`;
  a weapon upgrade row without a weapon and ratio fails the load), and the cond exec action names
  `ACTIVATE_SALE`, `DEACTIVATE_SALE` and `SEND_MAIL` (`feat/feature-activity-sale-and-mail-exec`).
  Tests seen failing on `todo!()` stubs first; the name test was written with its arms.
- [11-25-2026] (12:15:42) `MailRow` loads `MailExcelConfigData` (333 rows in 7.2, 264 with a
  `rewardId`, every one in `RewardExcelConfigData`) as `DropTables.mails`, keyed by `id` with
  `reward_id`, for 065's template mail rewards (`fix/feature-mail-template-rewards`). Required in
  the `Drop` area; `pack-minimal` gains two made-up rows.
- [11-25-2026] (14:13:04) On `feat/player-avatar-glider-and-buffs`: `AvatarFlycloakRow`
  (`AvatarTables::flycloaks`, keyed by `flycloak_id` read from 7.2's `FBBOPPGICOK`; the other
  scrambled key equals it on every row) and `ItemUseOp::GainFlycloak`, for 056's gliders.
- [11-25-2026] (14:54:27) `MaterialType` reads every 3.4 `MATERIAL_*` name, and `code` gives the
  3.4 code (064's shop watcher rows naming material types, FEA-40). A post-3.4 name reads as
  `Other` with no code. Test seen failing on a `todo!()` stub first.
- [11-25-2026] (15:05:41) `MailRow` gains `expire_days` (`expireDays`) and `is_star` (`isStar`,
  7.2 `OAOJAGPMNPM`: true on the same seven ids as 3.4's `isStar`), for 065's official
  `addExcelMail` expiry and star (`fix/game-template-mail-content`).
- [11-25-2026] (21:12:44) For 039's forecast refresh on `feat/world-weather-forecast-refresh`:
  `WeatherRow.template_name` and `SceneTables.weather_templates` (`WeatherTemplateRow`,
  `weather_template`, `probs` in climate order), required in the pack; the fixture pack gains two
  template rows, checked by the load test.
- [11-26-2026] (06:53:09) On `fix/resources-post-34-enum-codes`, from static analysis of the 7.2 client: `MaterialType`
  reads the 47 names after 3.4's with the client's codes (49 to 93, `REMUS_MUSIC_BOX` 4601 and
  `GREATEFESTIVALV2_INVITE` 4602), so 064's shop watcher rows naming 53 and 57 count (FEA-40);
  every name the 7.2 pack uses has a code. The shop type table gains the 23 `ShopType` names the
  7.2 client has and it lacked (`HCOIN` 901 to `ACTIVITY_LANTERN_RITE_V6` 63001), 16 of them
  named by 7.2 shops that were dropped before (FEA-355); its 184 earlier codes all match the
  client. Tests seen failing first.
- [11-26-2026 (15:37:55)] For 062's vintage market (`feat/feature-activity-vintage-market`): `ActivityTables`
  gains `vintage_bargains` (`VintageBargainRow`, `VintageMarketBargainExcelConfigData`: the
  scrambled `OEOGFELFNOD`, `HEIFLGOBHPF` and `HMAMKCBOLJC` read as hk4e-sources' `bargain_id`,
  `quest_item_id` and `fail_coin_num`, placed by value against `BargainExcelConfigData`, and
  `questId`) and `vintage_deals` (`VintageDealRow`, `VintageMarketDealExcelConfigData`: `itemId`
  and `traderConfig`'s `id` and `num`, the `{}` padding dropped), both optional. Row tests seen failing
  first; `the_real_pack_vintage_market_rows_match_the_7_2_data` passes on the 7.2.0 pack.
- [11-26-2026] (20:20:00) For 048's `EvtDestroyServerGadgetNotify` (WLD-263): `GadgetConfigs`
  reads each `BinOutput/Gadget` config's top-level `canRemoveByClient` (`can_remove_by_client`,
  false when absent; 129 7.2 configs set it), with `with_removable_by_client` for packs built in
  code. Test `a_gadget_config_reads_can_remove_by_client`, seen failing first on a `todo!()` stub.
- [11-27-2026] (20:29:39) `ActivityTables.trial_avatar` (`TrialAvatarActivityTables`) loads
  `TrialAvatarActivityExcelConfigData` (15 rows in 7.2, PascalCase keys) and
  `TrialAvatarActivityDataExcelConfigData` (122 rows), both optional, for 062's trial avatar kind
  (`feat/feature-activity-trial-avatar`).
- [11-28-2026] (06:09:31) For 080's static chain check (`feat/player-quest-chain-check-group-vars`):
  `QuestGlobalVarRow` gains `groups`, read from the scrambled 7.2 key `HHPODGKCNCF` (018's entries
  table), the scene groups whose Lua writes the var; empty when absent. The pack already carries
  the key, so no rebuild. Tests `a_7_2_global_var_row_reads_its_groups_from_the_scrambled_key`,
  seen failing first, and 7006702's group 610301006 in
  `the_real_pack_quest_rows_match_the_7_2_data`.
- [11-28-2026] (09:57:37) Coverage sweep of the 4 open items against main
  (`docs/plan-sweep-small-plans`). No GAP, so no code changed.
  - STALE, the 2 `**In-game:**` items of the Tests list: copies of the checks `docs/CATALOGUE.md`
    holds under PLT-170, where their state lives (both ticked there; none was run in this task).
    The list now names the catalogue feature.
  - STALE, removed: "Each later milestone's rows are added by the plan that consumes them". A
    standing rule that never closes, and "Rows and fields other plans declare" already states it.
  - BLOCKED, kept open: which `GroupLinksBundle` column is `isDefaultShowMark` (client recovery
    from the 7.2 binary, 069's owner).
- [11-28-2026] (10:05:30) On `fix/world-ability-global-value-abilities` (043's 11-28 entry):
  `DefaultAbilities` gains `evaluate_global_value_abilities`, read as `evaluateGlobalValueAbilities`
  and by alias as the 7.2 key `DGMMHCBBEJK`, so the live pack needs no rebuild, and
  `is_level_element_ability`, official `isGlobalCombatLevelElementAbility`: in the level element
  list or that one. Tests `the_global_value_list_reads_under_its_name_or_its_7_2_key` and
  `a_global_value_ability_counts_as_a_level_element_ability`, seen failing first, and the 12-entry
  list in `the_real_pack_ability_tables_match_the_7_2_data`.
- [11-28-2026] (09:12:38) `CraftTables::reliquary_decomposes` (`excel/craft.rs`'s `ReliquaryDecomposeRow`, keyed by
  `id`): `needReliquaryCount`, `needReliquaryRankLevel` and the pack's 3.4-seeded `dropId`, 0 on
  the 7.2-only recipes 15 to 40 and on a pack without the column (055's strongbox). The minimal
  fixture pack carries one row. Tests `a_strongbox_recipe_reads_its_seeded_drop_and_none_without_the_column`
  and `the_real_pack_seeds_the_3_4_strongbox_drops_and_no_newer_one`, the second seen failing on
  pack `7.2.0-wave54` (no seeded column) first.
- [11-28-2026] (11:03:28) `SceneTables::climate` (`feat/world-scene-climate-from-pack`, for 039's
  climate meter): `ClimateConfig` from the optional `Server/ConfigClimate.json`, the 7.2 client's
  `ConfigClimate` (`climate_config.rs`): `common`'s length, threshold, damping (whole
  milliseconds) and fade, its debuffs and area buffs, and each template's speed, all by official
  `JsonClimateType` code. A type two templates name or an unknown type name fails the load, a
  template without `climateType` reads as `Normal` (official's default); an absent file loads
  empty. `ResourcePack::try_dungeon`, like `try_gadget`, for 059's typed
  dungeon contents on a test pack without dungeon tables. Tests seen failing first.
- [11-28-2026] (16:50:00) `GroupLinksBundle` columns on `feat/world-ability-client-recovery`:
  official 3.4's own bundle table names its columns, and its default mark column agrees with the
  7.2 `isDefaultShowMark` on every one of the 209 bundles both carry (167 set, 42 not); its two
  yellow circle columns agree with `showAreaOnMap` (6 rows) and `alwaysShowArea` (3), and its
  auto track after activate column is set on none. So the 7.2 names stand and AstaPS-Resource's
  `isDefaultShowMark` is a column off; `trackShowMarkOnly` and `guestShow` are post-3.4. No code
  changed. The same table holds 3.4's `isDefaultActivate` (set on 153 of the 209), which is
  `079#group-link-bundle-server-fields`'s gap for those bundles.
- [11-28-2026] (16:50:00) `AvatarFlycloakExcelConfigData`'s id pair (018's row): the 7.2
  client's table loader (`MJGEEEJMICM.CNLIBMNOALB`, 0x15252BC30) keys its dictionary by the uint
  at 0x28 of each row (`MFJCOLFGMKK`), whose dump name `FLEHHGDBLBH` is the pack's key, and the
  table's lookup `DIELFCLGHPF(uint)` takes that id. So `FLEHHGDBLBH` is `flycloakId`;
  `FBBOPPGICOK` (0x38) is `materialId` by 3.4's field order, not read from code.
  `AvatarFlycloakRow::flycloak_id` now reads `flycloakId`, with `FLEHHGDBLBH` as its alias (the
  name map's key once the glider pair lands in `names/excel/`); test
  `a_flycloak_row_takes_its_id_from_the_key_the_7_2_client_tables_it_by`, seen failing first. The 7.2 values are equal on every row, so nothing changes on the 7.2 pack.
- [11-28-2026] (18:04:53) `Server/GroupLinksBundleDefault.json` is seeded (pack format 2.21,
  018's entry of the same time): official 3.4's `isDefaultActivate` for the 209 bundles it shares
  with 7.2, 153 `true` and 56 `false`; the 355 post-3.4 bundles have no row and stay `false`
  (`079#group-link-bundle-server-fields`). `server/group_link_default.rs` reads it unchanged, and
  `the_real_pack_group_link_bundles_match_the_7_2_data` now expects 153 activated bundles (camp
  20160112 among them) and the overlay's 56 `false` rows, seen failing on `7.2.0-wave56` first.
  The glider pair is in `names/excel/` in the same pack format, so pack `7.2.0-wave57` keys
  `AvatarFlycloakExcelConfigData` by `flycloakId` and `materialId` and the `FLEHHGDBLBH` alias
  goes unused there.
- [11-30-2026] (02:27:27) `Server/QuestVideoKey.json` rows take an optional `aesKey`, written onto
  the new `MainQuestRow::aes_key` (empty when absent, so older packs load unchanged) for 059's
  7.2 AES key text, on `fix/quest-video-aes-key-clean`. Test seen failing first.
- [11-30-2026] (06:53:10) For 062's fleur fair kind and 051's gallery groups on
  `feat/activity-kinds-d`: `FleurFairDungeonRow` reads `dungeonId`, `openDay` and
  `watcherIdList`; the optional `FleurFairChapterExcelConfigData`, `FleurFairMiniGameExcelConfigData`
  and `FleurFairPreviewExcelConfigData` load as `fleur_fair_chapters`, `fleur_fair_minigames` and
  `fleur_fair_previews`; `NewActivityActionType` names `FLEUR_FAIR_OPEN_MINIGAME` and
  `CLOSE_FLEUR_FAIR_CONTENT`; `GalleryRow` reads `groupId` and
  `isDisableGroupDefaultReviseLevel`.
- [11-30-2026] (07:09:26) For 062's summer time sprint boat races on `feat/activity-kinds-d`: the
  optional `ActivitySummerTimeRaceExcelConfigData` loads as `summer_time_races`,
  `SummerTimeRaceRow` reading `Id`, `activityCondId`, `medalWatcher`, `goldFactor` and
  `timeFactor`.
- [11-30-2026] (07:22:20) For 062's Graven Innocence on `feat/activity-kinds-d`: the optional
  Graven Innocence camp stage, camp level, race level, photo stage and carve stage excels load as
  `graven_camp_stages`, `graven_camp_levels`, `graven_race_levels`, `graven_photo_stages` and
  `graven_carve_stages`; `NewActivityActionType` names the four `OPEN_GRAVEN_INNOCENCE_*`
  actions and `CLOSE_GRAVEN_INNOCENCE_CONTENT`.
- [11-30-2026] (06:56:23) `BounceConjuringTables` under `ActivityTables::bounce_conjuring`, on
  `feat/activity-requests-rest` for 062's bounce conjuring kind (FEA-281): the optional
  `BounceConjuringChapterExcelConfigData` (chapter, gallery, `openDay`, `watcherIdList`) and
  `BounceConjuringPreviewExcelConfigData` (activity, `activityStayTime`), present on the 7.2 pack
  with 3 and 1 rows.
- [11-30-2026] (07:38:19) 069's region search rows on `feat/activity-requests-rest` (FEA-173):
  `RegionSearchRow` gains `reviseLevel`, `RegionSearchCondRow` its conds (`RegionSearchCond`,
  `RegionSearchCondType`), `logicType`, `rewardId` and `totalProgress`, and the new optional
  `RegionSearchRegionExcelConfigData` (`RegionSearchRegionRow`: oneoff and recycle groups, recycle
  count, type and param) loads as `ExplorationTables::region_search_regions`;
  `NewActivityActionType` names `OPEN_REGION_SEARCH` and `CLOSE_REGION_SEARCH`. Tests written
  with the rows.
- [11-30-2026] (10:40:12) For 062's summer time content close on `feat/activity-kinds-d`: the
  optional `ActivitySummerTimeExcelConfigData` loads as `summer_time_previews`,
  `SummerTimePreviewRow` reading `Id` and `contentDuration`. Test
  `a_summer_time_preview_reads_its_content_duration`.
- [12-01-2026] (13:24:51) For 061's world watchers on `fix/player-watcher-world-watchers`:
  `WorldWatcherConfigData` loads as `WatcherTables::worlds` (`WorldWatcherRow`: id, `condId`,
  `triggerConfig`, `progress`, `rewardID`, `titleTextMapHash`, `isDisuse` and the unnamed
  `AHGCLKBLKAB` flag; unknown fields are ignored like any client excel row). Tests `the_real_pack_world_watcher_rows_load`,
  seen failing on an unread table first, and the row tests in `excel/watcher.rs`.
- [12-01-2026] For 042's co-op scaling fix on `fix/world-ability-entity-multiplayer-scaling`:
  `MonsterTables::multi_players` reads `EntityMultiPlayerExcelConfigData` (`EntityMultiPlayerRow`:
  `id`, `propPerVec` of `propType` and `propValueVec`), the only table official resolves
  `mpPropID` against; `MonsterMultiPlayerExcelConfigData` is no longer read. Tests
  `the_real_pack_finds_every_monsters_mp_prop_among_the_entity_multi_player_rows`,
  `describe_affix_and_multi_player_rows_read_their_renamed_keys`.
- [12-02-2026] For 073 (QST-148, `feat/feature-ugc-beyond-handbook-watchers`):
  `ActivityTables::beyond_handbook_watchers` reads `BeyondHandbookWatcherExcelConfigData`
  (`BeyondHandbookWatcherRow`: `id`, `isDisuse`, `triggerConfig`, `progress`). Test
  `a_7_2_handbook_watcher_row_reads_its_trigger_progress_and_disuse`.
- [12-02-2026] (18:48:00) For 051, 052 and 060 (`feat/world-home-play-table-readers`):
  `GalleryRow` reads `isEnableMpPrepare` and `mpPrepareTime`; `DungeonTables::multistages` reads
  `MultistageExcelConfigData` (`MultistageRow`: the type under 7.2's `ICLHINBKGMK`,
  `isMainGroupCanUnload`); `ExplorationTables::death_region_levels` reads
  `DeathRegionLevelExcelConfigData` (`DeathRegionLevelRow`, level 0 a valid key);
  `HomeTables::server_gadgets` (`HomeServerGadgetRow`, by furniture id) and `HomeTables::suites`
  (`FurnitureSuiteRow`); `CoopTables::cgs` (`CoopCgRow`: chapter, unlock point, `CoopCgType`,
  `unlockCond`). 7.2's scrambled keys read by value shape against official 3.4's columns. Unit
  tests per row and the pack test
  `the_real_pack_world_home_and_play_table_readers_match_the_7_2_data`.
- [12-02-2026] (19:27:32) Corrected: 7.2's `isEnableMpPrepare` is 3.4's mp prepare switch.
- [12-02-2026] On `feat/feature-activity-table-readers` for 062: `ActivityTables::time_groups`
  reads `NewActivityTimeGroupExcelConfigData` (`excel/activity_time_group.rs`, 7 rows in 7.2; a
  window not of two hours in the day or a group in two rows fails the load, as official
  `checkNewActivityTimeGroupConfig`), `ActivityTables::avatar_selections` reads
  `NewActivityAvatarSelectionExcelConfigData` by schedule (`excel/avatar_selection.rs`, 32 rows),
  `ActivityItemLimits::avatar` the avatar limit type, and `BonusActivityRow` its
  `rewardItemList`.
- [12-03-2026] On `feat/feature-activity-treasure-hunt-v4-regions`, for 062's treasure hunt V4
  kind: `ActivityTables::treasure_hunt_v4_regions` (`TreasureHuntV4RegionRow`,
  `TreasureHuntV4ExcelCongfigData`, 7.2's spelling, optional, six rows): `id`, `openDay`, and
  `chestGroupId` and `chestConfigIdList` through the `KCIFJKDMCMF` and `NAPIHAHBOPC` aliases
  (018's evidence). `NewActivityType` gains `TreasureHuntV4` at its 7.2 client code 4302. Tests:
  the row shape and the real pack's rows.
