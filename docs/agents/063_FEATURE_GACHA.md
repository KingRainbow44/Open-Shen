# Human - Gacha

"World / player / features"

"Pure logic, outbox + events"

"Own resource pack repo"

"Own schema, modelled on official"

"Equipment as entities, materials as a map"

"Seed server overlay from fan-made data"

---

# Agent - Gacha

## Scope

Builds `crates/open-shen-feature-gacha` (plugin `feature-gacha`): banner definitions read from the
server overlay, each run by operator entries in multi's calendar (window, per-player conditions,
overrides, set at runtime), pools and probability rules, per-player pity, guarantee and wish state,
the 7.2 Capturing Radiance rule derived from the client's published rates, the roll as a pure
function over a random source with golden tests, the wish request as one transaction (check, pay,
roll, grant), duplicate conversion through player-core, and the wish history: records appended to a
dbgate table through an intent, kept for ever and read back by the history page over this plan's
history window (six months by default), and the `GetAuthkeyReq` handler that gives the client the
authkey those pages check.

Left to other plans: the calendar service, its `GachaBanner` entries and the admin command that
sets them (`036_MULTI_SERVICES`, `035_ADMIN`); granting avatars and their duplicate conversion,
the Masterless Stella Fortuna rule included (`056_PLAYER_AVATAR`);
item grants and bag limits (`055_PLAYER_ITEM`); the `gacha_record` table and its dbgate
operations (`014_DATA_STORAGE`, `029_DBGATE`); the HTTP history and details pages
(`024_SDK_ENDPOINTS`); issuing and verifying authkeys (`023_SDK_ACCOUNTS`); buying fates
with primogems, which the client does through the shop (`064_FEATURE_SHOP`).

## Depends on

- 020_ECS_CORE, 021_ECS_PERSIST_MOVE, 031_GAME_LOGIN_SAVE: `Plugin`, `Registrar`, `HandlerCtx`,
  `Outbox`, `WallClock`, `WorldRng`, `GameData`, `request`, `PersistEntry`, `changed_on_root`,
  `PlayerPhase::Spawned`, `player_core::intent::RequestSave { uid }` (031).
- 003_TYPES: `Uid`, `ItemId`, `AvatarId`, `QuestId`, `ItemCount { item, count }`, `UnixMillis`,
  `Retcode`.
- 054_PLAYER_BASIC: `PlayerEventKind::DailyRefresh`, `DailyRules`, `next_boundary`, the
  `PlayerLevel` component (020) for banner conditions.
- 055_PLAYER_ITEM: `item::Cost`, `item::check_cost(&World, Entity, &Cost, ActionReason) ->
  Result<CostToken, Retcode>`, `item::pay(&mut World, CostToken)`, `item::grant(&mut World,
  Entity, &[ItemCount], ActionReason) -> GrantReport`, `item::check_grant(&World, Entity,
  &[ItemCount]) -> Result<(), Retcode>` (bag room, `ITEM_EXCEED_LIMIT`), `ActionReason::GACHA`.
- 056_PLAYER_AVATAR: `avatar::by_id`, `avatar::obtain(.., ActionReason::GACHA)` for an avatar not
  yet owned, and for duplicates `avatar::duplicate_items(&ResourcePack, AvatarId, talents: u32)
  -> Vec<ItemCount>` (056's rule: one Masterless Stella Fortuna, item 104300, for a five-star at
  six or more, then the card change row's items for the repeat; without the table the
  constellation item below six constellations) with `avatar::talent_count(&World, Entity) -> u32`. An avatar id passed to
  `item::grant` is unknown to 055, so avatars never go through `grant`.
- 036_MULTI_SERVICES: the calendar's `CalendarEntry` of kind `CalendarKind::GachaBanner` (`id`
  the banner schedule id, `ref_id` the `GachaBanner` row, `begin`, `end`, `conditions`, `payload`
  this crate's `BannerOverridesBin`), set by operators through `activity.calendar.set`, fetched
  with `R.multi.activity.global.get` and refreshed on `R.game.activity.changed`
  (`ActivityChangedNotify`); the game glue hands them to `apply_banner_windows`.
- 058_QUEST_CORE: `is_quest_finished(&World, Entity, QuestId) -> bool` for banner conditions.
- 017_RESOURCES_TABLES: overlay row structs in `excel/gacha.rs`, `Area::Gacha`;
  `NewActivityCondType` (the condition kind codes, shared with 062's activity rows); excel
  `MaterialExcelConfigData` and `WeaponExcelConfigData` (`rankLevel`), `AvatarExcelConfigData`
  (`qualityType`).
- 023_SDK_ACCOUNTS: `G.sdk.authkey.issue` (`IssueAuthkeyReq`), reached by the game's executor of
  `IssueAuthkey`; the pages verify with `G.sdk.authkey.verify`, which carries the region.
- 029_DBGATE and 011: `R.dbgate.gacha.append` (`AppendGachaRecordsReq`) and
  `R.dbgate.gacha.list` (`ListGachaRecordsReq { uid, gacha_type, page, size, since_ms }`); 014 owns
  the `gacha_record` DDL as migration `0005_gacha_record.sql` and `gacha_records(.., since, ..)`.
- 024_SDK_ENDPOINTS: the history page `GET /gacha/record` (endpoint 37), the details page
  `GET /gacha/details` (endpoint 38), and the `[sdk] gacha_history_days` key that configures this
  plan's history window.
- 077_CLIENT: the `BrowserLoadUrl` rewrite that moves an absolute web view URL onto the client's
  configured origin, which the seeded `recordUrl` relies on.
- 007_PROTOBUF_COMPILER, 009_PROTO_V72: `open_shen_proto::client_codes(version) -> &'static
  [ClientCode]` and `ClientCode { family, name, code }`, read with `"v72"` and family
  `"gacha_type"` for the chronicled wish code.
- 061_WATCHER: `player_watcher::report_with(&mut World, Entity, WatcherTriggerType, &T,
  matcher)` with `WatcherTriggerType::GachaNum` (`TRIGGER_GACHA_NUM`, a `Leaf` entry) and a
  matcher adding the pull count whatever the watcher's params, as official `GachaNumWatcher`.

Crate dependencies: `open-shen-player-core`, `open-shen-player-quest`, `open-shen-player-watcher`,
`open-shen-common`, `open-shen-ecs`, `open-shen-resources`, `open-shen-proto`, `bevy_ecs`,
`thiserror`, `tracing`.

## Design

### Module layout

```
crates/open-shen-feature-gacha/
  proto/save.proto   GachaCompBin
  proto/store.proto  BannerOverridesBin (a calendar entry's payload)
  proto/schema.lock
  src/lib.rs         PLUGIN
  src/types.rs       GachaType, Rarity, GachaItemType, PityKey
  src/banner.rs      Banner, BannerSet (built from overlay rows), BannerEntry, BannerCond,
                     BannerOverrides, BannerWindows, apply_banner_windows, open_at
  src/card.rs        AvatarCard, avatar_card, client_item (avatar pool items as their cards)
  src/roll.rs        PityState, RollTables, roll_one, RollError (pure)
  src/state.rs       GachaState, GachaRecord
  src/wish.rs        do_gacha transaction, duplicate conversion, GachaItem building
  src/handlers.rs    GetGachaInfoReq, DoGachaReq, GachaWishReq, GetAuthkeyReq
  src/history.rs     AppendGachaRecords and IssueAuthkey intents, on_authkey_issued
  src/save.rs        GACHA PersistEntry
```

### Types

Codes from the 3.4 server's `GachaExcelConfig.gen.cpp`. As built, the three enums live beside the
overlay rows in 017's `excel/gacha.rs` (`GachaType`, `GachaItemParentType`, `GachaItemType`, serde
names, `code()` and `from_code()`), since the rows parse them, and `types.rs` re-exports them with
`GachaItemParentType` as `Rarity` (agent); a common material counts as `S3`. A banner row whose
`gachaType` is none of the eight or the chronicled wish's reads as `GachaType::Unknown` and is
dropped at load. The shape below is the original sketch:

```rust
code_enum! { pub enum GachaType: u32 {
    Newbie = 100 => "GACHA_TYPE_NEWBIE", Standard = 200 => "GACHA_TYPE_STANDARD",
    StandardAvatar = 201 => "GACHA_TYPE_STANDARD_AVATAR",
    StandardWeapon = 202 => "GACHA_TYPE_STANDARD_WEAPON", Activity = 300 => "GACHA_TYPE_ACTIVITY",
    ActivityAvatar = 301 => "GACHA_TYPE_ACTIVITY_AVATAR",
    ActivityWeapon = 302 => "GACHA_TYPE_ACTIVITY_WEAPON",
    SpecialActivityAvatar = 400 => "GACHA_TYPE_SPECIAL_ACTIVITY_AVATAR",
}}
code_enum! { pub enum Rarity: u32 {   // GachaItemParentType
    S5 = 1 => "GACHA_ITEM_PARENT_S5", S4 = 2 => "GACHA_ITEM_PARENT_S4",
    S3 = 3 => "GACHA_ITEM_PARENT_S3",
}}
code_enum! { pub enum GachaItemType: u32 {
    AvatarS5 = 11 => "GACHA_ITEM_AVATAR_S5", AvatarS4 = 12 => "GACHA_ITEM_AVATAR_S4",
    AvatarS3 = 13 => "GACHA_ITEM_AVATAR_S3", WeaponS5 = 21 => "GACHA_ITEM_WEAPON_S5",
    WeaponS4 = 22 => "GACHA_ITEM_WEAPON_S4", WeaponS3 = 23 => "GACHA_ITEM_WEAPON_S3",
    CommonMaterial = 31 => "GACHA_ITEM_COMMON_MATERIAL",
}}
impl GachaItemType { pub const fn rarity(self) -> Rarity; }

/// Pity is shared by banners of one key; 400 shares with 301 (agent, after
/// `findAvatarGachaRecordBySpecial`; verify).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PityKey(pub GachaType);
impl PityKey { pub fn of(gacha_type: GachaType) -> Self; }
```

The 7.2 chronicled wish has no 3.4 type code; its code is recovered from the 7.2 client's gacha
type enum by static analysis, written in Open-Shen-Protocol's `v72/client_codes.toml` with how it
was read (009): `GACHA_TYPE_ACTIVITY_CITY`, 500, family `"gacha_type"`. 017's
`GachaType::ActivityCity` reads that name and carries 500 in `code()` and `from_code()` beside
the eight 3.4 codes. Resources does not depend on the protocol crate, so instead of a lookup at
load the gacha crate pins the constant to `open_shen_proto::client_codes("v72")` by name in a
test (agent, rust.md's cross-file rule): a changed or missing entry fails the suite, not a banner.
A chronicled banner is its own pity key and rolls on what its row names: no 3.4 source has the
chronicled wish's pity or Chronicled Path rules, so its prob rule, guarantee rules and
`GachaWishConfig` row are pack data, and the pack holds none yet (079 "Gacha banners and pools").
Its wish records keep type 500; the 3.4 history page (024) has no tab listing them.

### Banners

```rust
pub struct Banner<'p> {
    pub schedule_id: u32,                   // the calendar entry's id, on the wire
    pub entry: &'p BannerEntry,
    pub row: &'p GachaBannerRow,            // type, costs, up lists, ui strings; no window
    pub rule: &'p GachaProbRuleRow,
    pub pool: &'p [GachaPoolRow],           // rows of the banner's pool id
}
pub struct BannerSet { /* built once per world from GameData, by GachaBanner row id */ }
impl BannerSet {
    /// Entries open at `now` whose conditions hold for the player, by sort id.
    pub fn open_at<'a>(&'a self, windows: &'a BannerWindows, now: UnixMillis,
        holds: &dyn Fn(&BannerCond) -> bool) -> Vec<Banner<'a>>;
    pub fn get<'a>(&'a self, windows: &'a BannerWindows, schedule_id: u32) -> Option<Banner<'a>>;
}

/// One operator `GachaBanner` calendar entry, read and checked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BannerEntry {
    pub banner: u32,                        // ref_id: the GachaBanner row
    pub begin: UnixMillis,
    pub end: UnixMillis,
    pub conditions: Vec<BannerCond>,        // every one must hold; empty is everyone
    pub overrides: BannerOverrides,
}
/// Kinds are 017's `NewActivityCondType` codes, so operators use one vocabulary with 062.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BannerCond {
    PlayerLevelAtLeast(u32),                // NEW_ACTIVITY_COND_PLAYER_LEVEL_GREAT_EQUAL, [level]
    QuestFinished(QuestId),                 // NEW_ACTIVITY_COND_QUEST_FINISH, [quest id]
}
/// From `BannerOverridesBin`; an empty list or 0 keeps the row's value.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BannerOverrides {
    pub up5: Vec<ItemId>, pub up4: Vec<ItemId>,
    pub display_up5: Vec<ItemId>, pub display_up4: Vec<ItemId>,
    pub sort_id: u32,
}

/// The calendar's GachaBanner entries, by banner schedule id; one copy per world.
#[derive(Resource, Debug, Default)]
pub struct BannerWindows { revision: u64, by_schedule: BTreeMap<u32, BannerEntry> }
/// 036's entry fields, as the glue hands them over.
pub struct RawBannerEntry { pub id: u32, pub ref_id: u32, pub begin: UnixMillis,
    pub end: UnixMillis, pub conditions: Vec<(u32, Vec<u32>)>, pub payload: Vec<u8> }
/// Replaces the copy when `revision` is newer; a late reply never rolls it back.
pub fn apply_banner_windows(world: &mut World, revision: u64,
    entries: impl IntoIterator<Item = RawBannerEntry>);
```

The overlay rows define banners only; every window of a rotating banner is an operator entry in
036's calendar, kind `GachaBanner`, set through admin (035) with `activity.calendar.set`. There are
no pack entries, so no rotating banner opens until an operator adds one. One row can run under
several entries, so a rerun is a new entry naming the same row with its own schedule id, which is
the `gacha_schedule_id` the client sends and the key pity records switch on. A banner is open for a
player while an entry's window contains now (begin inclusive, end exclusive) and each of its
conditions holds: `PlayerLevelAtLeast` against 054's `PlayerLevel`, `QuestFinished` through 058's
`is_quest_finished`. Overrides replace the row's up and display lists and sort id for that entry
only; overridden up items pass the same validation as the row's.

Permanent banners (human, 11-22-2026: "There must ALWAYS be two banners open: the standard banner
(Wanderlust Invocation) and the beginner's wish", the latter "available for the player's first 20
wishes, a 10-wish costs 8 Acquaint Fate instead of 10 ... closes for that player after 20 wishes as
official newbie gacha does") are rows with `permanentScheduleId`: `BannerSet::build` opens each
valid one for every player at all times under that schedule id, with no calendar entry, no
conditions and no overrides, and keeps the first row of a schedule id, leaving a later one out with
`warn!`. That is only the default (human, 11-22-2026: "The resource pack should include all the
banners, and the schedules should be controllable by the dbgate. This means any banner can be
enabled/disabled with the admin CLI."): an operator `GachaBanner` entry on a permanent schedule id
replaces the default, window, conditions, overrides and row included, as official 3.4 reads every
schedule, the standard and newbie ones too, from `t_gacha_schedule_config`. An entry whose window
has ended closes Beginners' Wish or Wanderlust Invocation for everyone; removing the entry brings
the always-open default back. An entry that fails the checks below is skipped and leaves the default
open. With no override in its payload the entry keeps the row's sort id, so Beginners' Wish keeps
its place. The admin CLI's `activity calendar disable-banner <schedule_id> <banner_id>` sets an
entry from 0 to now (closed at once, on any banner) and `enable-banner <schedule_id> <banner_id>
[--end T]` one from now to `--end`, 2031-01-01 UTC without it (035). Their `GachaInfo` carries `begin_time` 0 and `end_time` 1924992000 (2031-01-01 UTC),
Grasscutter's values for its permanent banners (agent). A banner with a times limit is left out of
`GetGachaInfoRsp` once its pity key's total reaches the limit, so the beginner's wish closes after
20 wishes; a `DoGachaReq` on it still answers `GACHA_TIMES_LIMIT`. Official 3.4 lists every active
schedule in `onGetGachaInfoReq`; the leaving out follows the human's answer. The Beginners' Wish is
the first banner of the menu (human, 11-22-2026: "The Beginner's Wish should always be the first
banner shown in the Gacha menu."): the 7.2 client orders tabs by `gacha_sort_id`, highest first,
as official sends it, so its row carries `gachaSortId` `20000`, above every other row.

`apply_banner_windows` refuses an entry with `error!` when its row is missing, a condition kind
is not one of the two above or has the wrong param count, the payload does not decode as
`BannerOverridesBin`, or an override fails validation (036 leaves these checks to the owner). A
refused entry on a permanent schedule id is skipped, so the default stays open; on any other
schedule it closes the schedule. Every change reaches the game as `ActivityChangedNotify`, so the
wish menu sees it on its next `GetGachaInfoReq` without a restart; a wish already checked against
the old entry completes.
Validation of rows at load, each failure dropping the banner with `warn!`: a known gacha type;
the `newbie` costs on the `GACHA_TYPE_NEWBIE` row and on no other; the pack's three
`CONST_VALUE_GACHA_*` constants (without them no banner loads); the prob rule exists and has item
type rows; every pool item exists in the item tables; every guarantee rule id is listed once,
exists in `GachaRuleConfig`, sets the param its kind reads and lands on an item type its prob rule
draws (`rule_drawable`); every up item is in the pool with the up config's rarity; and every item
type of the prob rule can finish a pull: no up list is empty, each item type has a pool item
outside every up list, those items do not all weigh 0 and their weights fit `u32`. Overridden up
lists go through the same draw checks, so a loaded banner never answers a wish
`GACHA_INAVAILABLE` at random. A prob rule whose rows do not sum to 10000 loads with `warn!`, as
official logs "total_prob is not 10000" and rolls on.

A row whose prefab the 7.2 client lacks is dropped the same way (`PrefabNotInClient`): the client
shows its panel as "Loading failed" and asks to download resources again on every opening of the
wish menu. The 7.2 client lists its prefabs nowhere a server can read (its excel and binary name
none; the art sits in encrypted asset bundles), so the line is the first prefab seen failing
there: a `GachaShowPanel_A<n>` prefab, or its `UI_Tab_` preview, numbered 316 or more is left
out, and any other shape is kept (agent). `A316` to `A318` fail in the client; `A309` to `A315`
are unchecked (FEA-7). A 7.3 pack leaves none out: the three belong to 7.2's second phase, so the
7.3 client should hold them (inferred, FEA-15 checks it in-game). `open_at` applies the line again
to the player's own `ProtocolVersion`, so a 7.2 player on a 7.3 pack is neither listed such a
banner nor able to pull or set a path on it. `check_reload` does not apply it, so `gacha reload` of
a pack holding such rows still loads the rest. Unit tested: `client_ships` on both sides of the
line, a dropped row staying closed under its calendar entry and both clients on one 7.3 pack; the
menu itself is an in-game check (FEA-15).

### Banner rows at runtime

A banner's window is runtime state: the calendar entry lives in multi's store and reaches every
world on `ActivityChangedNotify`, so opening, closing or moving a banner is instant. The row itself
(prefab, title, type, costs, up lists, pool, rule) is pack data, read once per process (016, "Hot
reload: none"), so without the reload below a new or changed row needs a game server restart; only
up lists and sort id change per entry through `BannerOverridesBin`. The ways considered:

1. **Wider overrides** (smallest). Add `prefab_path`, `preview_prefab_path`, `title_textmap`,
   `gacha_type` and `extra_pool: repeated (item_id, item_type)` to `BannerOverridesBin`. An
   operator reuses any row as a base and gives the entry its own art and items; validation runs
   in `apply_banner_windows` as it does now. No new store or admin command, but every banner still
   needs a base row with a usable pool and rule, the entry payload grows by the pool rows, and a
   wrong prefab only shows in the client.
2. **Rows in the database** (matches 001 and 016: operator values live in the database). A new
   multi blob kind holding `GachaBannerRowBin`, `GachaPoolRowBin` and `GachaProbRuleRowBin`, set by
   a new `activity gacha set <file.json>` admin command that takes the overlay's JSON shape, fetched
   by the calendar glue with the windows, and merged over the pack's rows by id in
   `BannerSet::build`, the database winning. Instant and per region, survives restarts, and the
   pack keeps the defaults. Costs: three new store messages with schema locks, an admin command,
   two sources for one row id (the admin listing has to say which won), and history records that
   name a row id whose meaning can change.
3. **Reload the gacha area only.** An admin command makes each game server re-read
   `Server/Gacha*` into a new `GachaTables` and rebuild every world's `BannerSet`. No spawned
   entity derives from these tables, so 016's reason against hot reload does not bite here, but
   the pack file must be redeployed to every game server first, a server that misses the command
   serves old rows, and it breaks the "a pack is read once" rule 016 and 017 rely on.

Picked: 3 (human, 11-24-2026: "reload the gacha area, with every known banner as a pack row").
Every banner is a pack row, so the reload changes rows the rest of the region already knows.

Built as follows (agent picks unless quoted):

- `GachaTables::load` is public in the resources crate, so the game reads the gacha area alone
  from a `PackDir` without loading the rest of the pack.
- `BannerSet` holds the reloaded tables as `Option<Arc<GachaTables>>` next to the pack;
  `tables()` returns them, or the pack's own when none were reloaded. Every gacha read (rows,
  pools, prob rules, guarantee rules, wishes, token drops, restrictions) goes through it, so a
  reload swaps them together.
- `BannerWindows` keeps the raw entries it last applied.
- `reload_banners(world, Arc<GachaTables>) -> bool` does nothing and answers false in a world
  without a `BannerSet` or one that already holds those tables (`Arc::ptr_eq`). Otherwise it
  rebuilds the `BannerSet` over the world's pack and the new tables (rows validated again, a
  failing row dropped with `warn!` as at load), applies the kept raw entries again at the kept
  revision, so every window, condition and override stays (an entry the new rows fail closes
  with `error!`, one they now pass opens), and sends every player in the world
  `GachaSimpleInfoNotify` as the login burst does.
- Each game serves `R.game.{id}.gacha.reload` (`GachaReloadReq`, answered by `GachaReloadRsp`
  with the row count or the reason): it opens `resources.path` again, loads the gacha area off
  the async threads, stores it in the game's `GachaReload` (on `RuntimeEnv`), then runs
  `reload_banners` in every world this game lists, sleeping ones included. A world started later
  swaps the stored tables in at `init_world` through the game seam. A load error, an empty banner
  schedule (a missing file loads empty) or any banner row failing the load check against the
  running pack (`check_reload`) refuses the whole reload on that game, naming each failing row,
  and changes nothing there. One lock, held across the load, the store and the world loop, runs
  reloads one at a time.
- The console command `gacha reload` (034; local, node `command.gacha`, no target) asks
  `gacha.reload` of every game node lists and of its own game, which node may not list yet, all
  at once: 2 s for node's list and 6 s for each game, so the line fits under the console's default
  10 s reply timeout (`[game.console] reply_timeout_ms`). With every game reloaded it answers
  `Reloaded <n> gacha banner rows on <m> game servers`, `<n>` the checked rows; otherwise it is
  refused with how many of how many confirmed, and the game that ran it logs each failure.
- A wish already running finishes on the old rows: each world runs one call at a time.
- Region-wide: one `gacha reload` reaches every game server, each reading its own pack folder.
  Multi reads its banner row ids again from its pack when a set names one it doesn't know (an
  empty schedule keeps the old ids). Sdk's details page keeps the rows read at its start; a
  changed pool shows there after its restart.
- A reload reaches the client at the next wish menu opening: the 7.2 client asks
  `GetGachaInfoReq` on every opening and rebuilds its banner list from the reply, so no notify or
  changed id is needed. It does not show a changed title, though (A-49): the panel's title label
  takes a fixed text the client picks by `gacha_type`, and `title_textmap` only fills the panel's
  banner name label (`gachaNameText`, which the standard panel `A022` does not show). The prefab paths are read
  on every opening, so a changed panel shows at once. A known limit, in
  `docs/release/KNOWN_ISSUES.md`; no server change can move the title.

No unit test fakes the console run (wiring); the swap's checks are unit tests in `banner.rs` and
`handlers.rs`, the wish page an in-game check (FEA-13).

### The roll

Ported from official 3.4 `doGacha`, `calcGachaDrop`, `getGachaParentTypeWeight`,
`getGachaTypeWeight` and `gachaWishItem` (human, 11-22-2026: "For Gacha, emulate the behavior in
hk4e, instead of the one from Grasscutter."). Rarity and item type weights are ten-thousandths, the
up chance thousandths, as official.

```rust
pub type ProbRow = GachaProbRow;        // official GachaProbRuleConfig, one per item type
pub type UpConfig = GachaUpRow;         // prob in thousandths
pub type GuaranteeRule = GachaRuleRow;  // official GachaRuleExcelConfig
pub type RadianceRule = GachaRadianceRow;
pub type WishConfig = GachaWishRow;     // official GachaWishConfig, per gacha type

pub struct GachaConsts { pub start_coef: f32, pub inc_coef: f32, pub dynamic_up_base: f32 }
pub struct ParentRow { pub rarity: Rarity, pub priority: u32, pub base: u32, pub guaranteed: bool,
                       pub start: u32, pub inc: u32 }   // official GachaParentProbRuleConfig
pub fn parent_rows(item_types: &[ProbRow], consts: &GachaConsts) -> Vec<ParentRow>;

pub struct PityState {
    pub since_rarity: BTreeMap<Rarity, u32>,           // total - GachaItemParentTypeData.last
    pub since_item_type: BTreeMap<GachaItemType, u32>, // total - GachaItemTypeData.last
    pub up_lost: BTreeMap<Rarity, u32>,                // GachaUpData.gacha_no_up_times
    pub guarantees: BTreeMap<u32, u32>,                // rule id to total - last_gacha_guarantee
    pub triggered: BTreeSet<u32>,                      // is_cur_schedule_triggered
    pub wish: Option<Wish>,
    pub total: u32,
    pub radiance_streak: u32,                          // no official counterpart
}
pub struct RollTables<'a> { pub parents: &'a [ParentRow], pub item_types: &'a [ProbRow],
    pub pool: &'a [GachaPoolRow], pub up: &'a [UpConfig], pub rules: &'a [GuaranteeRule],
    pub wish: Option<&'a WishConfig>, pub dynamic_up_base: f32,
    pub radiance: Option<&'a RadianceRule> }
pub struct Pulled { pub item: ItemId, pub item_type: GachaItemType, pub up: UpResult,
                    pub flash: bool }
pub enum UpResult { NoUp, Won, Lost, Wished, Radiance, Specified }
pub fn roll_one(t: &RollTables, pity: &mut PityState, below: &mut dyn FnMut(u32) -> u32)
    -> Result<Pulled, RollError>;   // RollError: NoRarity, EmptyItemType, EmptyRarity,
                                    // OutsidePool, BadRule
```

Official `rewriteGachaProbRuleConfig`, run once per world by `BannerSet::build`: a prob rule's
item type rows of one rarity sum into its parent row (base, `round_table_priority` and
`is_guaranteed` OR), then `start = int(10000 * START_COEF / base + 1)` and `inc = int(base *
INC_COEF)` from the 7.2 client's `CONST_VALUE_GACHA_GUARANTEE_START_COEFFICIENT` (0.44) and
`_INCREASE_COEFFICIENT` (10) (client recovery: `ConstValueExcelConfigData`). Parents walk by
ascending summed priority. So the overlay holds only base rates and the soft pity follows them: a
0.6% five-star starts rising on its 74th pull by 6% a pull and is certain on the 90th, a 5.1%
four-star on its 9th and certain on the 10th unless a five-star takes the pull.

`chance(base, guaranteed, start, inc, times) = base + inc * (times - start)` when guaranteed and
`times > start`, else `base`. Official `times` is `total - last + 2`, read before the pull counts:
`since + 2`. A weight walk (parents in walk order, a rarity's item types heaviest first) takes
each chance capped at what the earlier ones left of 10000 and stops at 10000; the pick is
official `weightSelectOne`, `below(sum)` over cumulative ranges.

`roll_one`:

1. Guarantee rules: the record's rules, lowest `priority` first; the first that fires decides.
   `SPECIFIED_COUNT` fires when `times == total + 1`, the `LOOP_COUNT` kinds when
   `times <= since + 1`, the `N_COUNT` kinds the same but only while not `triggered`; a
   `SPECIFIED_COUNT` fires only while not `triggered`.
2. A fired `SPECIFIED_COUNT` hands out its pool item (`Specified`). Otherwise the rarity: an
   `N_COUNT` rule's parent type (`_WITH_CHILDS`: only its item types), a `LOOP_COUNT` rule's
   `parentTypeWeights` drawn by weight, or the parent walk.
3. Wish: when the banner type has a wish config, the progress reached `wishMaxProgress`, the
   rarity is the wish's and the item is in the pool and up list, the wish item (`Wished`).
4. Up: `below(1000) < round(min(prob * DYNAMIC_UP_BASE ^ up_lost, 1000))` wins one up item by
   `below(len)` (official weights them 10 each); `CONST_VALUE_GACHA_DYNAMIC_UP_BASE` is 3, so a
   lost 50/50 makes the next one certain. A lost five-star on a banner with `radiance` then
   draws `below(10000) < chance_by_streak[min(radiance_streak, len - 1)]` for `Radiance`.
5. Otherwise the item type walk of the rarity (a rule's children only), then a pool item of that
   type outside every up list (official `excludeUpItems`) by pool weight.
6. Flash: `below(100) < flashCardProb` of the pool row (a 0 chance draws nothing).
7. Counters: `total` and every counter of the prob rule's parents, item types and the record's
   rules move on; the pulled rarity and item type reset; `up_lost` resets on `Won`, `Wished` and
   `Radiance` and grows otherwise; the radiance streak grows on a five-star `Lost` and resets on
   `Radiance`; wish progress resets on the wish item and grows on another pull of the wish's
   rarity. A rule met by the pull resets its counter (`SPECIFIED_COUNT`: its item; `LOOP_COUNT`:
   a listed parent type, `_WITH_CHILDS` also a listed item type; `N_COUNT`: its parent type,
   `_WITH_CHILDS` also a listed item type), and a met `SPECIFIED_COUNT` or `N_COUNT` kind is
   `triggered` until the schedule changes, as official.

The draw order is fixed, so a scripted `below` gives a fixed list of pulls; nothing in `roll.rs`
reads `WorldRng`.

Capturing Radiance is a 7.2 mechanic the 3.4 code has no trace of. Its shape (a lost 50/50 can
turn into a win, shown by `DoGachaRsp.make_win_50_50`) and its outcome come from the client: the
7.2 wish details text states the consolidated probability of the promotional five-star character,
guarantees and Capturing Radiance included, as 1.103% (the same texts give 1.600% for the
standard wish, 1.480% for the promotional weapon, 1.067% for the chronicled wish). The streak rule
above and the `chance_by_streak` table are the derived rule, marked `Recovered` in the overlay;
`[1000]` stays the seeded table. Two simulation tests pin the published consolidated rates under
the official rules with the published base rates, and the promotional share of five-stars
(`1 / 1.45` with `[1000]`).

### Player state

```rust
#[derive(Component, Debug, Default)]
pub struct GachaState {
    pub random: u32,                               // echoed by DoGachaReq.gacha_random
    pub records: BTreeMap<PityKey, GachaRecord>,
    pub daily: DailyCount,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GachaRecord {
    pub pity: PityState,
    pub schedule_id: u32,
    pub schedule_total: u32,
    pub total_ten: u32,
    pub new_wish: bool,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DailyCount { pub day_start: UnixMillis, pub times: u32 }
```

Every time a banner reads its record, the record is refreshed against that banner's schedule
(official `refreshGachaRecord`): counters of rules the banner does not list are dropped, a listed
rule the record lacks starts at 0, and when the schedule id differs from `record.schedule_id` the
record switches to it: `schedule_total` and `schedule_daily` to 0, the wish cleared, and each rule
with reset `ACTIVITY_CHANGE` back to 0 and no longer `triggered`. A wish-2 (400) banner reads the
shared 301 record refreshed against the open character event (301) banner's schedule and rules;
while no 301 banner is open it leaves the record as it is (official
`findAvatarGachaRecordBySpecial`). Every banner rolls with the rules its record counts, looked up
by id and sorted by priority, as official walks the record's `gacha_guarantee_map`, not the row.
A wish whose item left the up list stays set, as official, and is never granted. `random` starts
as a `WorldRng` value on `PlayerPhase::Spawned`; every `GetGachaInfoReq` and `DoGachaReq` moves it
on by one (official `++gacha_random_`), and a `DoGachaReq` must echo the value before its own
move. `schedule_daily` (official `cur_schedule_daily_gacha_times`) is reset with the daily count
on 054's `DailyRefresh`.

The 400 record. A wish-2 banner also keeps a record of its own, under its own type, refreshed
against its own schedule (official `getGachaRecord` before `findAvatarGachaRecordBySpecial`). The
pity, the wish and the guarantees are the shared 301 record's; each wish-2 pull bumps the total,
`schedule_total` and `total_ten` of both records (official `doGacha` bumps the special record's
three counters beside the real one's), and `schedule_daily` only on its own record. The wish-2
banner's times left, costs, `cur_schedule_daily_gacha_times` and general restriction read its own
record; `handlers::own_record` returns it (`None` for every other type, whose own record is the
pity record).

Restrictions (official `isUnderGeneralRestrict`): `GachaRules { general_restrict }`, a resource
the game inserts from `[game.gacha] general_restrict` (off by default: official's feature switch
is server config). On, `GachaRestrictConfigData`'s row for the banner type
(`GachaRestrictRow { gacha_type, general_limit_count }`; 7.2 scrambles both limit keys and both
are 2000 on every row, so `GGFNIEKPCJJ` is read as the general one, agent) refuses a non-beginner
wish whose own record's `schedule_daily` plus `times` passes `general_limit_count` with
`GACHA_GENERAL_TIMES_LIMIT` (1410), after the times-left check; a type with no row is not
limited. `is_under_general_restrict` in `GetGachaInfoRsp` and `DoGachaRsp` is the switch. The
minors restriction is not built: it needs official's `Player::isMinor`, which no account
carries.

### The wish transaction

`DoGachaReq { gacha_times, gacha_type, gacha_random, gacha_schedule_id }`, one `on_request`
handler:

1. Check, before anything is paid, in official `onDoGachaReq` order, answering the first failure:
   move the random on and require the old value (`GACHA_RANDOM_NOT_MATCH`); times is 1 or 10
   (`GACHA_INVALID_TIMES`); the banner is open for this player (window and conditions), its
   schedule id and type match (`GACHA_SCHEDULE_NOT_MATCH`, or `GACHA_INAVAILABLE` when nothing is
   open); a newbie banner takes no single pull (`GACHA_INVALID_TIMES`); the cost (official
   `getGachaCostItem`: `costItemNum * times` of `costItemId`, the beginner's wish its `newbie`
   single, ten or first-ten cost by `total_ten`) is not empty (`FAIL`) and is held
   (`check_cost(.., GACHA)`, `GACHA_COST_ITEM_NOT_ENOUGH`); the times left
   (`GACHA_TIMES_LIMIT`, official `getLeftGachaTimes`: the beginner's `gachaTimesLimit` less the
   record's total, every other banner `u32::MAX`); with `general_restrict` on, the general limit
   (`GACHA_GENERAL_TIMES_LIMIT`, above); weapon room for `times` copies of the pool's
   first weapon with `check_grant` (`ITEM_EXCEED_LIMIT`; official checks the bag's weapon and
   material counts before the schedule instead).
2. Roll `times` pulls on a clone of the record's pity, with
   `|n| world.resource_mut::<WorldRng>().below(n)`. A `RollError` answers `GACHA_INAVAILABLE` and
   logs `error!` naming the banner; nothing was paid yet.
3. Apply: `pay`; then for each pull in order: for an avatar, the pool item resolves to its card
   and avatar (below), then `avatar::by_id` decides. Not owned:
   `avatar::obtain`, and `is_gacha_item_new` is set. Owned: `item::grant` of
   `avatar::duplicate_items(pack, id, talent_count)`, each a transfer item, as official lists
   every item of the card change row (056): on a pack with official 3.4's
   `Server/AvatarCardChange.json`, the constellation item and its starglitter below six, at six
   or more the Masterless Stella Fortuna (item 104300) for a five-star, then the row's
   starglitter; without the table, the constellation item below six, the Stella Fortuna for a
   five-star at six or more, and for a four-star at six or more nothing, leaving only its token
   items (056's 7.2 rule, from `CONST_VALUE_RARE_GROWTH_PARAM`). For a weapon,
   `grant` of the weapon. Token items (starglitter, stardust) are this crate's: they come from
   `GachaTokenDrop` by item type and outcome (`New` for a weapon or a new avatar, `Duplicate`
   below six constellations, `Maxed` at six or more: the first row by id whose `outcome` matches
   or is absent) and are granted in the same call, less any line 055's `limit_drop` leaves out
   under `GACHA_TOKEN_DROP` (official rolls the token drop under it), which `token_item_list`
   then omits too. Each pull is
   checked after the previous one was granted, so two copies
   in one ten-pull convert correctly.
4. Store the rolled pity, bump `schedule_total`, `total_ten` (10 only), and, except on the
   beginner's wish, `schedule_daily` and `daily` (official leaves the newbie gacha out of both). A
   refused wish answers its retcode with the moved-on `random` in `new_gacha_random` and today's
   count in `daily_gacha_times`, as official sets both on every response.
5. Push `AppendGachaRecords`, call `report_with(GachaNum, &times, gacha_num)` (every pull counts,
   params unread, as official `GachaNumWatcher`), push `RequestSave { uid }`
   so a wish is not lost to a crash (031's save-on-gacha).
6. Respond `DoGachaRsp` with `gacha_item_list` (one `GachaItem` per pull: `gacha_item`,
   `transfer_items`, `token_item_list`, `is_gacha_item_new`, `is_flash_card`), the new random,
   the costs and times left as they stand after the pulls (so the beginner's first-ten cost turns
   into its ten cost), `cur_schedule_daily_gacha_times`, the daily times, the wish fields only
   when the banner type has a wish config, and `make_win_50_50` true when any pull of the
   response is `Radiance`.

Avatar ids on the wire (official 3.4 `doGacha`): a pool item is an item id, and for an avatar that
is its `MATERIAL_AVATAR` card (Chongyun `1036`, whose one `itemUse` is `ITEM_USE_GAIN_AVATAR` with
param `10000036`). Official adds the card with `addItem` and writes the same id to
`gacha_item.item_id` and the record; `checkDbGachaConfig` looks display and up items up in the
item tables too. The 7.2 client draws a blank card for a bare avatar id. `card.rs`:

```rust
pub(crate) struct AvatarCard { pub card: ItemId, pub avatar: AvatarId }
/// A card id, or a bare avatar id an older overlay carries; `None` when either side is missing.
pub(crate) fn avatar_card(data: &ResourcePack, item: ItemId) -> Option<AvatarCard>;
/// The id the client is sent: an avatar's card, anything else unchanged.
pub(crate) fn client_item(data: &ResourcePack, item: ItemId) -> ItemId;
```

A card resolves to the avatar of its `ITEM_USE_GAIN_AVATAR` param when that avatar exists. A bare
avatar id resolves to its card with a blank initial level param (7.2's `3004` also gains Ayaka,
at level 15), lowest id first. Both forms load during the overlay's migration: a pool avatar item
that does not resolve drops its banner like an unknown item. A banner's up lists name items in
its pool's form, so a banner whose pool and up lists mix forms is dropped (`UpOutsidePool`). The
avatar is still obtained with `avatar::obtain`, not by granting the card, so duplicates keep the
conversion above and no `AddNoGachaAvatarCardNotify` is sent, as official skips it for
`ACTION_REASON_GACHA`. `client_item` maps `gacha_item`, the `AppendGachaRecords` items and the
`GachaInfo` up and display lists.

`GachaWishReq { gacha_schedule_id, item_id, gacha_type }`, official `onGachaWishReq`: no wish
config for the type is `FAIL`; the banner must be open (`GACHA_INAVAILABLE`,
`GACHA_SCHEDULE_NOT_MATCH`); a non-zero item must be in the pool (`FAIL`) and in the up list of the
wish's parent type (`GACHA_WISH_INVALID_ITEM`); the record's current wish item, 0 for none, equal
to the request's is `GACHA_WISH_SAME_ITEM`; otherwise the wish is set with progress 0, or cleared
by item 0. Every answer echoes the request's item.

`GetGachaInfoReq` answers every banner open for the player as `GachaInfo`: schedule, type, times
(begin and end from its calendar entry), costs, prefab paths, title, up lists,
`display_up4_item_list`, `display_up5_item_list` (the five-star up items, as official, unless the
entry overrides it), the wish fields only when the banner type has a wish config,
`cur_schedule_daily_gacha_times`, left times
and limit, the record and details URLs (from the overlay, with `{schedule}`, `{type}` and
`{banner}` substituted, written to both the plain and the `_oversea` fields), sort id; plus `daily_gacha_times` and `gacha_random`, moved on by one. Restrictions
(`is_under_general_restrict` is the `general_restrict` switch, `is_under_minors_restrict` false). With no
banner open it answers only `GACHA_INAVAILABLE` (1401), no list and no random, as official
`onGetGachaInfoReq`.

The wish open state. Before any other check, `GetGachaInfoReq`, `DoGachaReq`, `GachaWishReq` and
`GachaOpenWishNotify` ask player-core's `basic::is_open` for `OPEN_STATE_GACHA` (31; the 7.2
pack's `OpenStateConfigData` opens it with quest 2010001). While it is locked the three requests
answer a bare `OPEN_STATE_NOT_OPEN` (141), no random and no echoed field, and the notify changes
nothing, as official `onGetGachaInfoReq`, `onDoGachaReq`, `onGachaWishReq` and
`onGachaOpenWishNotify` (`isStateOpen(0x1F)` first). On by default: it is official behaviour, not
a stricter rule.

At login, `GachaSimpleInfoNotify { is_new }` (7.2 cmd id 1463), as official
`PlayerGachaComp::notifyAllData`: sent only while a schedule is open (every open window, its
conditions not asked, as official `findActivieGachaSchedules`), `is_new` when the record any of
them reads, refreshed as `record_for` does, carries `new_wish`. Sent whatever the open state, as
official. Its burst rank is 1900: `PlayerGachaComp` is official's 19th player component.

```rust
/// Official `OPEN_STATE_GACHA`.
pub(crate) const OPEN_STATE_GACHA: OpenStateId = OpenStateId(31);
pub(crate) fn is_locked(world: &World, player: Entity) -> bool;
/// The login burst hook, `RANK_GACHA` in the game's table.
pub(crate) fn notify_simple_info(world: &mut World, player: Entity);
```

Tests: the three requests answer a bare 141 while locked, a locked wish pays nothing and a locked
`GachaOpenWishNotify` leaves the path new (`handlers.rs`, `wish.rs`); the simple info is new on a
fresh path's schedule, not new once opened or without a path, unsent with nothing open
(`handlers.rs`); the burst rank matches the game's table (`lib.rs`). The client's locked wish
entry and the login badge are in-game checks.

### History

```rust
#[derive(Clone, Debug)]
pub struct AppendGachaRecords {                  // Intent, executed by the game
    pub uid: Uid,
    pub gacha_type: GachaType,
    pub schedule_id: u32,
    pub at: UnixMillis,
    pub items: Vec<ItemId>,                      // pull order
}
```

The game executes it as one `R.dbgate.gacha.append` request (`AppendGachaRecordsReq`, 029) into
014's `gacha_record (uid, gacha_type, seq, schedule_id, item_id, at)` table (migration
`0005_gacha_record.sql`), fire and forget with a `warn!` on failure: records are informational,
the pulls are already in the save. As official 3.4 `doGacha` logs each pull
(`PlayerLogBodyDoGacha`: the schedule's own `gacha_type`, `schedule_id`, the awarded item, the
time), a record is one pull: `gacha_type` is the banner's own type, so a wish-2 pull is stored as
400, not under its pity key's 301, `item_id` is the item the client was shown and `at` the wish's
time. The official log also carries the pull's item type and parent type; the record does not, as
the page reads both from the pack (024). Records are kept for ever; nothing trims them.

The page behind `gacha_record_url` is `GET /gacha/record` on the sdk origin (024, endpoint 37); it
reads the `authkey`, `gacha_type` (or the official page's `init_type`), `page` and `lang` the
client appends, verifies the client's authkey with `G.sdk.authkey.verify` (023), which yields the
uid and region, and asks that region's dbgate `R.dbgate.gacha.list` (`ListGachaRecordsReq { uid,
gacha_types, page, size, since_ms }`, 029 clamps `size` to 20). It shows one tab per wish type,
as the official page does: Character Event Wish (asking for 301 and 400 together, so both
character event banners list the same pulls and each row names which one it came from),
Weapon Event Wish (302), Standard Wish (200) and Beginners' Wish (100). `since_ms` is now minus
this plan's history window: six months by default, as the official page shows, configured as
024's `[sdk] gacha_history_days` (default 180; 0 shows everything). The window only limits what the
page lists; dbgate never deletes a record for its age, only the player purge does. Records are not
part of the player save. Records written before 11-22-2026 hold a wish-2 pull as 301; they still
list under Character Event Wish.

```rust
#[derive(Clone, Debug)]
pub struct IssueAuthkey { pub uid: Uid, pub ctx: HandlerCtx, pub req: GetAuthkeyReq }  // Intent
/// The executor's way back in: responds `GetAuthkeyRsp` on `ctx`.
pub fn on_authkey_issued(world: &mut World, ctx: &HandlerCtx, req: &GetAuthkeyReq,
    result: Result<String, Retcode>);
```

`GetAuthkeyReq { auth_appid, authkey_ver, sign_type }` is registered with `on_notify` and pushes
`IssueAuthkey`; the game's executor asks `G.sdk.authkey.issue` and calls `on_authkey_issued`,
which responds `GetAuthkeyRsp { authkey, game_biz: "hk4e_global", auth_appid, sign_type,
authkey_ver, retcode }` with the request's own `auth_appid`, `sign_type` and `authkey_ver`
echoed (agent). An sdk failure answers `SVR_ERROR` with an empty authkey.

## Persistence

`feature-gacha/gacha`, scope `Player`, schema 1, `changed_on_root::<GachaState>`.

```proto
// package open_shen.feature_gacha
message GachaCompBin {
  uint32 random = 1;
  repeated GachaRecordBin records = 2;   // ascending pity key
  uint64 daily_day_start_ms = 3;
  uint32 daily_times = 4;
}
message GachaRecordBin {
  uint32 pity_key = 1;                   // GachaType code
  uint32 schedule_id = 2;
  uint32 schedule_total = 3;
  uint32 total = 4;
  uint32 total_ten = 5;
  repeated CountBin since_rarity = 6;    // key Rarity code
  repeated CountBin since_item_type = 7; // key GachaItemType code
  repeated CountBin up_lost = 8;         // key Rarity code
  repeated CountBin guarantees = 9;      // key rule id
  uint32 wish_item_id = 10;              // 0 = none
  uint32 wish_progress = 11;
  bool new_wish = 12;
  uint32 radiance_streak = 13;
  repeated uint32 triggered_guarantees = 14;  // is_cur_schedule_triggered
  uint32 schedule_daily_times = 15;           // cur_schedule_daily_gacha_times
}
```

`CountBin { key, value }` is the key and count pair of 010's shared package `open_shen.common`:
`save.proto` writes `import "open_shen/common.proto";` and the crate depends on
`open-shen-common`. Modelled on the official `GachaRecordBin` and `PlayerGachaCompBin`; field 13
has no official counterpart. Fields 14 and 15 were added without a schema bump: an older save reads
them as empty.

```proto
// proto/store.proto, package open_shen.feature_gacha: a GachaBanner calendar entry's payload
message BannerOverridesBin {
  repeated uint32 up5_items = 1;          // empty = the row's
  repeated uint32 up4_items = 2;
  repeated uint32 display_up5_items = 3;
  repeated uint32 display_up4_items = 4;
  uint32 sort_id = 5;                     // 0 = the row's
}
```

Multi stores the payload as bytes and never reads it. Both files' messages are entered in the
crate's own `proto/schema.lock` (one lock per package, 010).

## Events and intents

Pushed: `AppendGachaRecords` (this crate; the game calls dbgate), `IssueAuthkey` (this crate; the
game calls sdk and comes back through `on_authkey_issued`), `RequestSave` (031). Watcher report
`GachaNum` through 061's API: every pull counts, params unread (official
`GachaNumWatcher::tryUpdateProgressImpl` adds `gacha_times`). Consumed: `PlayerPhase::Spawned` and
054's `DailyRefresh` (daily count reset). Called by the game: `apply_banner_windows` (036 glue, with
the calendar's `GachaBanner` entries from `activity.global.get`, at world creation, on each
player's `PlayerPhase::Spawned` and on every `ActivityChangedNotify`). No events published: nothing
below this crate may react to a wish, and no other leaf depends on it.

## Packets

Handled: `GetGachaInfoReq`, `DoGachaReq`, `GachaWishReq`, `GetAuthkeyReq` (answered after the
sdk round trip, through `on_authkey_issued`). Sent: their responses.
Order for a wish: cost item notifies, grant notifies (`StoreItemChangeNotify`,
`AvatarAddNotify` from 056 for new avatars, `ItemAddHintNotify`), `DoGachaRsp`. The client plays
the wish animation from `DoGachaRsp` and reads the bag from the notifies, so the response must be
last (020's request rule gives this).

## Data

| Table | Source | 7.2 status |
|---|---|---|
| `Server/GachaScheduleConfig` | none; official read `t_gacha_schedule_config` from its database, Grasscutter's hand-authored `Banners.tsj` is the nearest | seeded, Curated from Grasscutter and AstaPS: 197 rows, the Beginners' Wish and Wanderlust Invocation permanent; six Inferred from the 7.2 client's banner art |
| `Server/GachaPool` | none; official pools lived in the database | seeded, Curated from Grasscutter's default pools; no `flashCardProb` |
| `Server/GachaProbRuleConfig` | none; official txt server data, the published base rates are the only source | seeded, Inferred: base rates per item type; the soft pity is derived from the client constants |
| `Server/GachaRuleConfig` | none; official txt server data | seeded, Inferred: the beginner's Noelle on the 10th pull |
| `Server/GachaWishConfig` | none; official txt server data | seeded, Curated: one row, the weapon event wish's Epitomized Path at one Fate Point, the 7.2 rule (official 3.4 and Grasscutter's default took two) |
| `ConstValueExcelConfigData` `CONST_VALUE_GACHA_GUARANTEE_START_COEFFICIENT`, `_INCREASE_COEFFICIENT`, `CONST_VALUE_GACHA_DYNAMIC_UP_BASE` | excel, present: `0.44`, `10`, `3` | client recovery: read at world creation; no banner loads without them |
| `ConstValueExcelConfigData` `CONST_VALUE_RARE_GROWTH_PARAM` | excel, present: `["5", "225", "104300", "7016", "6", ""]` | 056 reads quality 5, item 104300 and six constellations from it; 225 and 7016 unread |
| `Server/GachaTokenDrop` | none; Grasscutter hard-codes starglitter 221 and stardust 222 amounts; official keyed a drop id by item type alone | seeded, Curated from Grasscutter's amounts |
| `GachaRestrictConfigData` | excel, present | `restricts`, the general limit by type |
| `MaterialExcelConfigData`, `WeaponExcelConfigData`, `AvatarExcelConfigData` | excel, present | rarity of pool items; the `MATERIAL_AVATAR` card of each avatar |

Rates, pity values and token amounts are seeded in the pack repository, with provenance marked, as
the human approved ("Seed server overlay from fan-made data"). The 2.6 overlay carried Curated rows
from Grasscutter's `Banners.tsj` (human, 11-22-2026: "Cite Grasscutter as the source"); format 2.7
reshapes them to the official 3.4 config model (human, 11-22-2026: "For Gacha, emulate the behavior
in hk4e, instead of the one from Grasscutter."), through the pack repository's rerunnable
`tool/scripts/gacha_hk4e.py`, which converts any row still in the 2.6 shape and copies item ids,
avatar or card ids, as they are. Grasscutter stays the source of the banner, pool and token rows;
the prob rules are no longer its curves but the published base rates (`079#gacha-banners-and-pools`
has the dated note). Row `16` is the Beginners' Wish (permanent schedule `803`, 20 wishes, 8
Acquaint Fate a ten-pull, the first ten too, Noelle on the 10th pull by rule `1`), row `22`
Wanderlust Invocation (permanent schedule `893`) and the event rows run under operator entries such
as `activity calendar set banner 1019 19 <begin> <end>`.

Overlay shapes (018 format; a banner row has no window; official field names):

```json
{ "id": 19, "gachaType": "GACHA_TYPE_ACTIVITY_AVATAR", "gachaSortId": 10000,
  "costItemId": 223, "costItemNum": 1, "gachaPoolId": 19, "gachaProbRuleId": 2,
  "gachaUpConfig": [ { "itemParentType": "GACHA_ITEM_PARENT_S5", "prob": 500,
                       "itemList": [1022] } ],
  "gachaRuleConfig": [], "displayUp4ItemList": [1014],
  "gachaPrefabPath": "", "gachaPreviewPrefabPath": "", "titleTextmap": "",
  "gachaRecordUrl": "", "gachaProbUrl": "" }
{ "poolId": 19, "itemId": 1022, "itemType": "GACHA_ITEM_AVATAR_S5", "weight": 1 }
{ "gachaProbRuleId": 2, "itemTypes": [ { "gachaItemType": "GACHA_ITEM_AVATAR_S5",
    "roundTablePriority": 1, "baseProb": 60, "isGuaranteed": true, "startGuaranteeCount": 0,
    "incGuaranteeProb": 0 } ],
  "radiance": { "chanceByStreak": [1000], "source": "Recovered" } }
{ "id": 1, "priority": 1, "gachaGuaranteeType": "GACHA_GUARANTEE_SPECIFIED_COUNT",
  "gachaGuaranteeTimes": 10, "gachaGuaranteeItem": 1034,
  "gachaGuaranteeResetType": "GACHA_GUARANTEE_RESET_NONE" }
{ "gachaType": "GACHA_TYPE_ACTIVITY_WEAPON", "wishParentType": "GACHA_ITEM_PARENT_S5",
  "wishMaxProgress": 1 }
{ "id": 1, "itemType": "GACHA_ITEM_AVATAR_S5", "outcome": "Maxed",
  "items": [ { "itemId": 221, "count": 25 } ] }
```

A ten-pull costs ten singles, as official; only the `GACHA_TYPE_NEWBIE` row carries `"newbie": {
"singleCostItemId", "singleCostItemNum", "tenCostItemId", "tenCostItemNum", "firstTenCostItemId",
"firstTenCostItemNum", "gachaTimesLimit" }` (official `GachaNewbieDataConfig`). A rule's
`gachaGuaranteeItemParentType` serves the `N_COUNT` kinds, `itemTypes` the `N_COUNT_WITH_CHILDS`
kind, `parentTypeWeights` (`[{ "itemParentType", "weight", "itemTypes" }]`) the `LOOP_COUNT`
kinds; `id` is the official `gacha_rule_id` the counter follows across banners and reruns. A
permanent banner row adds `"permanentScheduleId": 893`; a pool row may add `"flashCardProb"`, a
percent. A `GachaTokenDrop` row's `outcome` is `New`, `Duplicate` or `Maxed`, or absent for every
outcome (agent). Every file is optional: a pack without them loads empty tables and opens no
banner. The server change must be running before a pack of format 2.7: an older server finds no
`GachaBanner` rows in such a pack and opens no banner.

`radiance` is absent on every rule but the character event banners'; its values are seeded with
the rest.

`recordUrl` is seeded as `http://localhost:8080/gacha/record`, an absolute URL whose path is the
sdk's history page (024, endpoint 37): the patched client's `BrowserLoadUrl` rewrite (077) moves
any absolute URL onto its configured origin, so the web view opens `{base}/gacha/record` and
appends `authkey`, `authkey_ver`, `sign_type`, `lang` and the banner's `gacha_type`. `probUrl` is
seeded the same way as `http://localhost:8080/gacha/details`, the sdk's details page (024,
endpoint 38). How that URL names the banner was 024's open question 1; its recommended answer is
adopted (agent): seed `http://localhost:8080/gacha/details?banner={banner}`, and the `{banner}`
placeholder (the `GachaBanner` row id) is part of the substitution above.

Event banner rows (human, 11-22-2026: "The resource pack should include all the banners, and the
schedules should be controllable by the dbgate. This means any banner can be enabled/disabled with
the admin CLI."): the pack repository's 7.2.0 overlay carries one row per event banner prefab a
source names, written by a script: every Grasscutter `CHARACTER`, `CHARACTER2` and `WEAPON` row
(`A018` to `A108`, 1.0 to 3.2, reruns their own prefab and row) and, from AstaPS, one prefab per
character and per weapon pair after 3.2 (`A121` to `A303`). Row id, pool id and prefab number are
one number, the schedule id this plan suggests is 1000 plus it, and none is permanent, so each opens
only through `activity calendar set banner <1000 + row> <row> <begin> <end>` and closes through
`activity calendar remove banner <1000 + row>` or an end of now. Character rows use rule `2`, wish-2
rows `GACHA_TYPE_SPECIAL_ACTIVITY_AVATAR`, weapon rows `GACHA_TYPE_ACTIVITY_WEAPON` and rule `3`
(the published weapon base rates since 2.7, 75% up). Weapon rows offer an Epitomized Path through
the pack's one `GachaWishConfig` row: `GACHA_TYPE_ACTIVITY_WEAPON`, `GACHA_ITEM_PARENT_S5`,
`wishMaxProgress` 1, the 7.2 rule (AstaPS's 1); official 3.4 and Grasscutter's `GachaBanner.java`
default took 2. The row is authored, not recovered: the 7.2 server's own value is the
server-only `wish_max_progress` of `GetGachaInfoRsp` (`079#gacha-banners-and-pools`).
Sort ids (agent): 10000 character, 9900 wish-2, 9800 weapon, all below the Beginners' Wish. Every
banner the 7.2 client ships art for is a row, open or not; adding rows never changes which banners
the calendar shows. Rows `302` and `304` to `308` are hand-written, Inferred, for prefabs the
7.2 client ships and no source names, each opened in the client to see its art: `302` Arlecchino's
rerun as wish-2 beside Odette's `301`, with her four-stars (AstaPS's companion list agrees), `304`
Flins and `305` Ineffa as wish-2 (reruns; their shared four-stars are not identified, so neither
has a four-star up list), `306` their weapon banner (Bloodsoaked Ruins and Fractured Halo, the two
polearms on its art), `307` Vesna, the only Anemo five-star without a row, and `308` Vodyanitsa,
one phase whose two panels show Diona, Chongyun and Faruzan. Of a phase's two character rows the
lower prefab is the character event wish and the higher the wish-2, as in Grasscutter's pairs
(agent); `308` keeps the character event wish it was written with. A rerun takes its first run's
title. Titles are client recovery, not server data: every row's
`titleTextmap` is a key of the 7.2 client's `ManualTextMapConfigData`, whose text map holds each
title (`A007` to `A0252`, `B001` to `B006` and `C001` for wishes with no type code here). From
`A0100` on a key has four digits and follows the character's first run, not the row's prefab, and
every weapon row takes `A021`; each row's key is checked against that table, and `307` and `308`
take the two titles after Odette's whose colour is their element (`A0250` Anemo, `A0251` Hydro).
No prefab is known yet for Mitya (most likely titled `A0252`, Electro) or for the five-star
weapons A Teaspoon of Transcendence, Exaiphanes Blade, Beyond the Chrysalis, Hymn of the
Maelstrom, Starsealed Edict and The Daybreak Chronicles: none of `A302` to `A308` shows them, so
they stay off banners until the prefabs after `A308` are opened in the 7.2 client (task below).
Most rows after 3.2 have no four-star up list (no source checked holds one); the overlay README
lists them.

A pack without these tables opens no banner, and a rotating banner opens only once an operator
adds its calendar entry; with no banner open `GetGachaInfoReq` answers `GACHA_INAVAILABLE` and the
client shows its wish-unavailable result. A pack with the Curated rows always lists the two
permanent banners.

## Tests

Unit tests (`roll.rs` uses scripted `below` sequences and hand-built tables, the golden tests):

- `roll.rs`: `parent_rows_sum_the_item_types_and_take_their_pity_from_the_client_consts`,
  `parent_rows_walk_by_their_summed_priority`, `the_consts_read_the_three_gacha_values`,
  `chance_stays_at_base_until_the_start_count`, `chance_grows_by_inc_per_pull_after_start`,
  `a_lost_up_triples_the_up_chance_up_to_a_thousand`,
  `the_raised_rarity_chance_starts_on_the_start_count_pull`,
  `the_raised_item_type_chance_starts_on_the_start_count_pull`,
  `rarity_weights_below_ten_thousand_are_drawn_in_proportion`,
  `a_rarity_past_ten_thousand_leaves_nothing_to_the_rows_after_it`,
  `item_type_weights_walk_heaviest_first`,
  `the_ninetieth_pull_without_a_five_star_is_a_five_star_when_every_draw_is_high`,
  `the_tenth_pull_without_a_four_star_is_a_four_star_when_every_draw_is_high`,
  `a_lost_up_makes_the_next_same_rarity_pull_win`, `a_won_up_picks_only_from_the_up_items`,
  `a_lost_up_never_picks_an_up_item`,
  `item_type_counters_advance_on_every_pull_and_reset_on_any_pull_of_that_type`,
  `the_wish_item_comes_when_progress_reaches_the_max`,
  `getting_the_wish_item_resets_progress_and_other_pulls_of_its_rarity_add_one`,
  `a_wish_for_an_item_no_longer_up_is_not_granted`, `guarantee_counters_are_keyed_by_the_rule_id`,
  `a_specified_count_rule_hands_out_its_item_once_at_its_count`,
  `a_loop_count_rule_draws_its_rarity_weights_every_count_pulls`,
  `an_n_count_rule_fires_once_until_the_schedule_changes`,
  `the_lowest_priority_of_the_rules_that_fire_decides`,
  `a_with_childs_rule_draws_only_its_item_types`,
  `a_pool_row_with_a_flash_chance_flashes_on_a_low_draw`,
  `a_scripted_sequence_gives_the_golden_ten_pull`,
  `a_lost_50_50_turns_into_radiance_when_the_radiance_draw_is_low`,
  `radiance_resets_the_streak_and_a_loss_raises_it`, `a_banner_without_radiance_never_radiates`,
  `an_empty_item_type_is_an_error_not_a_panic`,
  `the_seeded_radiance_table_gives_the_fitted_promotional_share`,
  `the_seeded_rules_give_the_client_stated_consolidated_rates` (fixed seed: 1.103% promotional
  character, 1.600% standard, 1.480% promotional weapon, within 0.04).
- `state.rs`: `a_schedule_change_resets_only_rules_marked_schedule_change`,
  `a_refresh_drops_rules_the_banner_lacks_and_counts_new_ones_from_zero`,
  `any_schedule_change_clears_the_wish`.
- `banner.rs`: `a_banner_with_an_up_item_outside_its_pool_is_dropped`,
  `a_banner_of_an_unknown_gacha_type_is_dropped`, `open_at_orders_banners_by_sort_id`,
  `a_banner_is_open_only_inside_its_calendar_window`,
  `a_permanent_banner_is_open_at_any_time_without_a_calendar_entry`,
  `a_rotating_banner_beside_permanent_ones_is_open_only_inside_its_window`,
  `a_calendar_entry_on_a_permanent_schedule_id_replaces_its_default`,
  `an_ended_entry_closes_a_permanent_banner_until_the_entry_is_removed`,
  `an_entry_that_fails_its_checks_leaves_its_permanent_default_open`,
  `an_entry_on_a_permanent_schedule_id_keeps_the_row_s_sort_id`,
  `a_second_permanent_row_on_a_taken_schedule_id_stays_closed`,
  `an_older_window_revision_is_ignored`, `two_entries_of_one_row_are_two_banners`,
  `a_banner_with_a_level_condition_is_hidden_below_that_level`,
  `an_entry_with_an_unknown_condition_kind_is_skipped`,
  `an_override_up_item_outside_the_pool_skips_the_entry`,
  `overrides_replace_only_the_fields_they_set`, `draws_need_a_filled_up_list`,
  `draws_need_a_weighted_item_outside_the_up_lists_for_each_item_type`,
  `draws_need_each_item_type_weight_sum_to_fit_u32`,
  `a_banner_listing_one_guarantee_rule_id_twice_is_refused`,
  `a_banner_naming_a_missing_guarantee_rule_is_refused`,
  `only_the_beginner_row_carries_the_newbie_costs`, `no_banner_loads_without_the_gacha_constants`,
  `a_guarantee_rule_needs_the_param_its_kind_reads`,
  `a_guarantee_rule_must_land_on_an_item_type_its_prob_rule_draws`,
  `a_banner_rolls_with_the_rules_the_record_counts_by_priority`,
  `condition_codes_match_the_3_4_new_activity_cond_type`,
  `a_reload_keeps_the_open_windows_and_overrides_and_picks_up_a_changed_row`,
  `a_reload_closes_an_entry_whose_row_the_new_tables_drop`,
  `a_reload_opens_an_entry_the_old_rows_refused`,
  `a_reload_of_the_tables_already_held_changes_nothing`,
  `a_world_without_gacha_ignores_a_reload`,
  `a_reload_check_counts_the_rows_of_tables_that_all_pass`,
  `a_reload_check_refuses_naming_each_failing_row`,
  `a_reload_check_refuses_an_empty_banner_schedule`.
- `handlers.rs`: `gacha_info_lists_the_open_banner_with_its_urls_filled_in`,
  `each_gacha_info_moves_the_random_on`, `gacha_info_is_unavailable_without_an_open_entry`,
  `permanent_banners_are_listed_with_an_empty_calendar`,
  `the_beginner_banner_takes_its_first_ten_cost_once_and_leaves_the_list_after_20_wishes`,
  `a_wish_on_a_five_star_up_item_sets_it_with_no_progress`, `a_wish_of_item_0_clears_the_path`,
  `a_wish_on_a_gacha_type_without_a_path_fails`,
  `a_wish_outside_the_up_items_or_on_the_same_item_is_refused`,
  `gacha_info_answers_a_bare_141_while_the_wish_state_is_locked`,
  `a_wish_item_answers_a_bare_141_while_the_wish_state_is_locked`,
  `opening_a_path_while_the_wish_state_is_locked_leaves_it_new`,
  `the_simple_info_is_new_until_the_open_path_is_opened`,
  `the_simple_info_is_not_new_without_a_path`,
  `no_simple_info_is_sent_with_no_schedule_open`, `a_chronicled_banner_is_listed_under_type_500`,
  `a_reload_resends_the_simple_info_to_every_player_here`; the game's `commands/server/gacha.rs`:
  `gacha_takes_only_reload`, `the_reload_reply_and_summary_come_from_the_locale_files`; the
  game's `seam/gacha.rs`:
  `a_reload_of_a_pack_without_banner_rows_refuses_and_stores_nothing`,
  `a_region_reload_reaches_this_game_through_the_broker`; multi's `activity/service.rs`:
  `a_banner_row_the_pack_gained_after_start_is_accepted`,
  `a_pack_with_no_banner_rows_keeps_the_ids_read_at_start`.
- `types.rs`: `special_activity_avatar_shares_pity_with_activity_avatar`,
  `the_chronicled_wish_code_is_the_7_2_client_s`; resources
  `excel/gacha.rs`: `a_banner_row_reads_the_schedule_config_shape`,
  `a_permanent_newbie_row_reads_its_costs_and_schedule_id`,
  `a_banner_row_of_the_2_6_shape_is_refused`, `an_unknown_gacha_type_reads_as_unknown`,
  `a_prob_rule_reads_its_item_type_rows_and_radiance_table`, `rule_rows_read_each_kind_of_param`,
  `a_wish_row_is_keyed_by_its_gacha_type_code`, `pool_and_token_rows_read_their_shapes`,
  `codes_match_the_3_4_server`, `the_chronicled_wish_reads_its_7_2_name_and_code`.
- `wish.rs` (in-process world, no client): `a_wish_with_a_stale_random_charges_nothing`,
  `a_refused_wish_answers_the_stored_random_and_the_next_wish_may_echo_it`,
  `a_single_pull_on_the_beginner_banner_is_refused`,
  `a_beginner_ten_pull_hands_out_its_specified_avatar_and_leaves_the_daily_count`,
  `alternating_character_event_and_wish_2_pulls_keep_the_shared_schedule`,
  `a_wish_2_pull_is_recorded_under_its_own_type`,
  `a_wish_2_pull_counts_on_its_own_record_and_on_the_shared_pity`,
  `a_chronicled_pull_counts_on_its_own_pity_record`,
  `the_general_restriction_refuses_a_wish_past_its_types_daily_limit`,
  `with_the_restriction_off_a_wish_passes_its_types_limit`,
  `a_wish_without_enough_fates_charges_nothing`, `a_wish_on_a_schedule_that_is_not_open_is_refused`,
  `a_ten_pull_charges_ten_fates_and_hands_out_a_new_random`,
  `copies_of_one_avatar_in_a_ten_pull_give_one_avatar_then_constellation_items`,
  `a_new_avatar_reaches_the_client_before_the_response`,
  `a_five_star_duplicate_at_six_constellations_gives_a_masterless_stella_fortuna`,
  `a_four_star_duplicate_at_six_constellations_gives_only_token_items`,
  `a_radiance_pull_sets_make_win_50_50`,
  `a_wish_pushes_one_append_intent_with_items_in_pull_order`,
  `a_wish_moves_every_gacha_num_watcher_by_its_pulls_whatever_its_param`,
  `a_wish_while_the_wish_state_is_locked_pays_nothing_and_answers_a_bare_141`.
- `lib.rs`: `a_spawned_player_has_a_random_to_echo`, `the_daily_refresh_clears_the_daily_counts`,
  `the_burst_rank_matches_the_game_table`.
- `card.rs`: `a_card_resolves_to_the_avatar_it_gains`,
  `a_bare_avatar_id_resolves_to_its_levelless_card`, `a_weapon_id_is_sent_as_it_is`,
  `an_avatar_id_pool_is_drawn_and_recorded_as_its_card`,
  `a_card_pool_obtains_the_avatar_and_sends_the_card`,
  `a_card_pool_duplicate_still_converts_to_the_constellation_item`.
- `history.rs`: `get_authkey_pushes_one_issue_intent`,
  `an_issued_authkey_is_answered_with_the_request_fields_echoed`,
  `an_sdk_failure_answers_svr_error`.
- `save.rs`: `gacha_state_round_trips_through_the_save_part`, `gacha_part_matches_golden_bytes`,
  `a_save_without_the_part_loads_an_empty_state`, `schema_matches_the_lock_file`.

In-game checks live in `docs/CATALOGUE.md` (10.1 Wishes) under the feature each proves:

- The wish menu's open state: FEA-1.
- Banner listing and the rows from `302` on: FEA-2, FEA-5.
- Permanent banners under `disable-banner` and `enable-banner`: FEA-9.
- Operator banner entries at runtime: FEA-10.
- Fate costs and Beginners' Wish: FEA-14, FEA-15.
- The echoed random: FEA-16.
- The roll, Capturing Radiance and duplicates: FEA-17, FEA-18, FEA-19.
- Character Event Wish-2's own record: FEA-22.
- Epitomized Path and its new mark: FEA-23, FEA-24.
- Wish history and its authkey: FEA-27, FEA-28.
- Chronicled Wish banners: FEA-30.

## References

- hk4e-sources: `gameserver/src/player/gacha/player_gacha_comp.cpp` (`onDoGachaReq`, `doGacha`,
  `calcGachaDrop`, `refreshGachaRecord`, `findAvatarGachaRecordBySpecial`, `gachaWishItem`,
  `onGetGachaInfoReq`, `onGachaWishReq`, `onGachaOpenWishNotify`, `notifyAllData`),
  `gameserver/src/player/gacha/player_gacha_comp.h` (`GachaRecord`, `GachaGuaranteeData`,
  `GachaUpData`), `hk4e_data/src/db_data_manual/db_gacha_config_mgr.cpp`
  (schedules and urls from the database), `hk4e_data/src/txt_data_manual/GachaExcelConfig.cpp`
  (prob rules, `round_table_priority`, guarantee rules), `hk4e_data/src/txt_data_auto/
  GachaExcelConfig.gen.cpp` (enum codes), `GachaRecordBin` in `hk4e_proto/src/server_only/
  bin.server.pb.cc`.
- Grasscutter: `src/main/java/emu/grasscutter/game/gacha/GachaSystem.java` (`doPull`,
  `doRarePull`, `drawRoulette`, token amounts), `GachaBanner.java`, `PlayerGachaBannerInfo.java`,
  `src/main/java/emu/grasscutter/server/http/handlers/GachaHandler.java` (history page),
  `src/main/resources/defaults/data/Banners.tsj`.
- AstaPS: `src/main/java/emu/grasscutter/game/gacha/` (`GachaEpitomizedCompanionHelper.java` for
  the 7.x wish flow), `data/GachaEpitomizedPrefabMap.json`.
- Starlight-Protocol: `Starlight.Protocol.Base/cmd_gacha.proto` (`DoGachaRsp.make_win_50_50`).
- The 7.2 client: the wish details texts (`TextMap_Medium`, consolidated rates) for the radiance
  figure; static analysis of the gacha type enum for the chronicled wish code.

## Tasks

- [x] Report to the lead: overlay tables for 018, the history page and its `gacha_history_days`
  window for 024, the `IssueAuthkey` executor for 032, the `GachaBanner` entry's conditions and
  `BannerOverridesBin` payload for 036 and 035.
- [x] 017: `GachaBannerRow`, `GachaPoolRow`, `GachaProbRuleRow`, `GachaTokenDropRow` with
  `deny_unknown_fields`.
- [x] `types.rs` with the code test; `roll.rs` tests with `todo!()` bodies, watch them fail.
- [x] `roll.rs` implementation until the golden tests pass; the fixture `radiance` table
  (`[1000]`) passes the consolidated rate test.
- [x] Seed `chanceByStreak: [1000]` in the pack repository's `Server/GachaProbRule` rows of the
  character event banners (018's seeding).
- [x] Permanent banners: `GachaBannerRow.permanentScheduleId`, `BannerSet` opens them with no
  calendar entry, a spent times limit leaves the info list; tests in `banner.rs` and `handlers.rs`.
- [x] Operator control of permanent banners: an entry on a permanent schedule id replaces the
  default (an ended one closes it, removing it restores it); 035's `disable-banner` and
  `enable-banner` CLI shorthands; tests in `banner.rs` and the CLI's `args.rs`.
- [x] Curated 7.2.0 rows from Grasscutter in the pack repository: Beginners' Wish, Wanderlust
  Invocation, the 1.0 Venti banner, their pools, two prob rules and the token drops.
- [x] `banner.rs` with validation, window, condition and override tests; `store.proto`;
  `apply_banner_windows`.
- [x] `state.rs`, `save.proto`, `save.rs` with round-trip and golden tests.
- [x] `wish.rs` transaction tests, then implementation; `handlers.rs`; `history.rs` tests, then
  the intents and `on_authkey_issued`.
- [x] Create `crates/open-shen-feature-gacha/INDEX.md` with the in-game items; full gate.
- [x] Game wiring: `feature-gacha` Cargo feature and `PLUGIN` in the stock plugins, the
  `AppendGachaRecords` and `IssueAuthkey` executors in the game's seam.
- [x] Calendar glue (036): call `apply_banner_windows` with the calendar's `GachaBanner` entries
  at world creation, on each player's `PlayerPhase::Spawned` and on every
  `ActivityChangedNotify`.
- [x] 061's `TRIGGER_GACHA_NUM` leaf entry, so the wish's `GachaNum` report moves watchers.
- [x] Avatar pool items as `MATERIAL_AVATAR` cards: `card.rs`, both id forms load, the card on
  the wire and in records; the pack repository's 7.2.0 overlay converted by a rerunnable script.
- [x] Chronicled wish: `GachaType::ActivityCity` (500, pinned to `open_shen_proto::client_codes`
  `("v72")` family `gacha_type` by a test), its banners accepted at load on their own pity key.
  Its banner rows, pool, pity and Chronicled Path rules are pack data the pack lacks (079).
- [x] Event banner rows in the pack repository for every prefab Grasscutter or AstaPS names
  (human, 11-22-2026), weapon rule `3`, Vesna, Vodyanitsa and Mitya reported without a prefab.
- [x] Rows for the prefabs the 7.2 client ships past every source (`302`, `304` to `306`, `308`),
  inferred from their art; the calendar's open banners unchanged.
- [x] Banner titles: every row's `titleTextmap` checked against the 7.2 client's
  `ManualTextMapConfigData`, so no title needs server-only data.
- [x] Vesna's banner: prefab `A307`, her art and Vodyanitsa's four-stars, title `A0250`.
- [ ] Mitya and the six five-star weapons without a row: in the 7.2 client, open a test row on
  each prefab from `GachaShowPanel_A309` (and `UI_Tab_GachaShowPanel_A309`) up until one fails to
  load, note whose art each carries, the four-stars and, on a weapon panel, the two five-stars;
  then add their rows. Client data, not server-only. Blocked: needs the 7.2 client rendering each
  panel (FEA-7).
- [ ] Four-star up lists of `304` and `305`: name the three four-stars their art shows. Blocked:
  the four-stars show only in the panel art (11-24-2026 12:00:00 entry, FEA-8).
- [x] Banner rows changeable without a restart: option 3 of "Banner rows at runtime" (human,
  11-24-2026), `gacha reload`. Built: `crates/open-shen-feature-gacha/src/banner.rs`
  (`reload_banners`), `src/open-shen-game/src/seam/gacha.rs`, the console spec in
  `src/open-shen-game/src/console/commands.rs`.
- [x] Wish history as official 3.4: a record under the banner's own type (wish-2 as 400), the
  history tabs and columns with names and rarity (024), `gacha.list` over several types (029,
  014). Built: `crates/open-shen-feature-gacha/src/wish.rs`, `src/open-shen-sdk/src/http/gacha.rs`.
- [x] Official 3.4 parity (human, 11-22-2026: "For Gacha, emulate the behavior in hk4e, instead of
  the one from Grasscutter."): 017's rows in the official config model, `roll.rs`, `state.rs`,
  `banner.rs`, `handlers.rs`, `wish.rs` and the save fields ported, tests red on `todo!()` stubs
  first; full gate.
- [x] The `OPEN_STATE_GACHA` (31) check first in `GetGachaInfoReq`, `DoGachaReq`, `GachaWishReq`
  and `GachaOpenWishNotify` (a bare 141), and the login `GachaSimpleInfoNotify` at burst rank
  1900, with their tests.
- [x] Pack repository: `tool/scripts/gacha_hk4e.py` reshapes the 7.2.0 overlay, format 2.7 with
  the new overlay keys, merged only after the server change above.
- [x] Epitomized Path on weapon event rows: the pack repository's `GachaWishConfig` row (one Fate
  Point in 7.2, two in 3.4); 079's server-only `wish_max_progress` replaces it.
- [x] The 400 record's own totals and daily count (official keeps one; 400 shares the 301 record
  here) and the `GachaRestrictConfigData` restrictions, which the design answers as always false
  today; design both against `player_gacha_comp.cpp` first.

## Open questions

1. Which way makes banner rows changeable without a restart: wider `BannerOverridesBin`
   overrides, rows in the database, or a reload of the gacha area ("Banner rows at runtime")?
   Recommended: wider overrides first, database rows when operators must author whole banners.
   Answered (human, 11-24-2026): reload the gacha area, with every known banner as a pack row.

## Progress

- [11-19-2026] (21:59:49) Server-side-only data this plan meets is recorded in 079 entries
  `079#duplicate-character-conversion`, `079#gacha-banners-and-pools`.
- [11-20-2026] (23:18:58) Built `open-shen-feature-gacha` (types, roll, banner, state, save, wish, handlers,
  history), 017's gacha overlay rows behind `Area::Gacha` and the gacha retcodes. Agent picks,
  recorded above: the gacha enums live with the rows in 017 and an unknown `gachaType` drops its
  banner; `RollError` gained `NoRarity` and `OutsidePool`; the radiance table `[1000]`;
  `GachaTokenDrop` rows by item type and outcome; unlimited banners answer `u32::MAX`; urls go
  into both the plain and `_oversea` fields; 024's open question 1 adopted (`{banner}`). Not
  built: the chronicled wish (no `gacha_type` family in `v72/client_codes.toml`);
  `cur_schedule_daily_gacha_times` and `is_new_wish` stay at their defaults. Waiting outside this
  crate: the game registers `PLUGIN`, runs `AppendGachaRecords` and `IssueAuthkey` (032) and calls
  `apply_banner_windows` from the calendar glue (036); player-watcher has no leaf entry for
  `TRIGGER_GACHA_NUM`, so the `GachaNum` report is dropped until it gets one. In-game checks are
  recorded unticked in the crate's `INDEX.md`.
- [11-21-2026] (00:21:45) Review fixes, official 3.4 over the earlier text: item-type pity
  advances on every pull and resets on any pull of its type; guarantee counters are keyed by the
  new `GachaGuaranteeRow.id` and a refresh drops rules the banner lacks; a wish-2 pull refreshes
  the shared record against the open 301 schedule; a wish whose item left the up list is neither
  granted nor kept; a refused wish answers the stored random; the newbie banner refuses a single
  pull; records go under the pity key's type and the history page folds 400 into 301; banners
  whose draws cannot finish are dropped at load; a promotional-share test pins the radiance table.
  The game now registers `PLUGIN` behind the `feature-gacha` Cargo feature and runs both intents,
  and sdk serves the history page; the calendar glue and the chronicled wish stay open tasks.
- [11-21-2026] (00:46:15) Second review fixes: the chance walks pass official `times`
  (pulls since the last drop plus one), so the fixture start counts moved up by one; a wish-2
  pull rolls with the open 301 banner's guarantee rules; a banner whose guarantee names a rarity
  its prob rule never draws is dropped at load; 079 says how to number guarantee rule ids. The
  executor checks for `AppendGachaRecords` and `IssueAuthkey` in the game's seam test wait for
  the merge of main.
- [11-21-2026] (02:28:59) The calendar glue is built in the game (036's Game side, "Calendar glue"):
  each new world fetches the calendar and `activity.changed` refetches it for every world of a
  player here, so an operator `GachaBanner` entry opens its banner without a restart. 061's table
  now has `TRIGGER_GACHA_NUM` as a `Leaf`, and the wish reports through `report_with` with a matcher
  that adds every pull and reads no param, as official (the 7.2 rows, all battle pass missions,
  carry empty params, so the earlier `report` matched the same rows). The sdk history page needed
  nothing here: 024 already merged `HistoryPage` with `gacha_history_days`. Still open: the
  chronicled wish and the `chanceByStreak` seeding. In-game checks for the glue are on
  `src/open-shen-game/INDEX.md`'s `src/multi/` entry, unticked.
- [11-21-2026] (03:20:56) Calendar glue review fixes: wish step 5 names `report_with`; the game
  refetches `BannerWindows` on each player's `PlayerPhase::Spawned` as well as at world creation and
  on `ActivityChangedNotify`, and retries a failed fetch with backoff.
- [11-21-2026] (17:00:37) Wish menu hang on 7.2: the client's `GetGachaInfoReq` (1481) had no 7.2 cmd id, so the
  gate dropped it and the menu waited forever. 009 maps it now; the handler already answers with
  an empty `gacha_info_list` when no banner is open, which is the answer while no pack seeds a
  banner.
- [11-21-2026] (17:21:56) Review fix: with no banner open `GetGachaInfoReq` now answers
  `GACHA_INAVAILABLE` (1401) and nothing else, as official `onGetGachaInfoReq` does, replacing
  the empty list of the entry above. Official's `OPEN_STATE_GACHA` check before it (141) is not
  built; this plan never listed it.
- [11-22-2026] (20:58:12) Wishes testable on the 7.2 client (human, 11-22-2026: two banners always
  open, the beginner's wish closing after 20 wishes at 8 fates a ten-pull, rotating banners set at
  runtime through the admin CLI, the 1.0 Venti banner on). Built: `permanentScheduleId` banners open
  with no calendar entry, a calendar entry on a permanent schedule id is skipped, and a banner whose
  times limit is spent leaves `GetGachaInfoRsp`. The pack repository's 7.2.0 overlay carries Curated
  rows from Grasscutter for Beginners' Wish, Wanderlust Invocation and the Venti banner, with
  `chanceByStreak` `[1000]` on the character rule. The admin CLI already covers a rotating window:
  `activity calendar set banner` creates it and replaces it (a new end, or an end of now to close it
  early), `activity calendar remove banner` drops it; nothing was added. Not modelled: official's
  Noelle within the first ten beginner wishes, Grasscutter's pool balancing and the slow part of its
  five-star curve. Agent picks: row and pool ids are the prefab numbers, the Venti row's sort id
  `10000` and its schedule id `1019`. In-game checks are unticked on the crate's `INDEX.md`.
- [11-22-2026] (22:28:19) Operator control of every banner (human, 11-22-2026, quoted under Banners):
  a `GachaBanner` entry on a permanent schedule id now replaces the always-open default instead of
  being skipped, so an ended entry closes Beginners' Wish or Wanderlust Invocation and removing it
  restores the default, live through `activity.changed` as before. 035's CLI gains
  `activity calendar disable-banner` and `enable-banner`. Agent picks: the entry may name any valid
  row, not only the permanent one; disable is a window from 0 to now; enable without `--end` runs
  to 2031-01-01 UTC. In-game checks are unticked on the crate's and the CLI's `INDEX.md`.
- [11-22-2026] (22:29:26) Event banners (human, 11-22-2026: add the Keqing limited banner, Raiden
  Shogun, Columbina, Escoffier, Skirk, Nicole, Vesna, Odette and Vodyanitsa, applied instantly
  through dbgate, else statically now and reloadable later; then "The resource pack should include
  all the banners ..."). Only windows were in dbgate; rows are pack data. The pack repository's
  `feat/pack-more-banners` adds 188 script-written event rows (89 from Grasscutter's
  `Banners.tsj`, 99 from AstaPS's prefab map at `a49f51aa`) and weapon rule `3`; Keqing's is her
  1.3 run, `32`. Not built: Vesna, Vodyanitsa and Mitya rows (no prefab in any source), four-star
  up lists for most rows after 3.2, Epitomized Path on weapon rows. "Banner rows at runtime" holds
  the reload design, docs only. Agent picks: one row per prefab, schedule id 1000 plus the row,
  sort ids 10000, 9900 and 9800, rule `3`'s one-ramp flattening. In-game checks are unticked on
  the crate's `INDEX.md`.
- [11-22-2026] (22:30:13) Live bug: `DoGachaRsp` sent Chongyun's avatar id `10000036` as
  `gacha_item.item_id` and the 7.2 client drew a blank card. Official 3.4 pools hold the
  `MATERIAL_AVATAR` card (`1036`), which `doGacha` adds and sends. `card.rs` resolves a pool item in
  either form to its card and avatar; the card goes into `gacha_item`, the wish record and the
  `GachaInfo` up and display lists, and the avatar is still obtained directly, so no
  `AddNoGachaAvatarCardNotify` goes out. The pack repository's 7.2.0 overlay is converted on
  branch `fix/gacha-avatar-cards` by a rerunnable script. Agent picks: a bare avatar id takes its
  card with a blank initial level, lowest id first; a banner mixing the two forms between pool and
  up lists is dropped. In-game check unticked on the crate's `INDEX.md`.
- [11-22-2026] (22:44:30) Wish history against official 3.4 (human goal, 11-22-2026: emulate
  official hk4e, not Grasscutter). Official `doGacha` logs every pull as `PlayerLogBodyDoGacha`
  with the schedule's own `gacha_type`, so a record now carries the banner's type and a wish-2
  pull is stored as 400; the earlier "records go under the pity key's type" is replaced. The page
  (024) shows the official tabs and columns, Character Event Wish listing 301 and 400 together
  through `gacha.list`'s new `gacha_types` (029, 014). Records stay kept for ever, one row per
  pull, 20 a page and six months shown. Not built: the page's labels in other languages (only
  item names follow `lang`) and the official page's server time zone (times are UTC). In-game
  checks are unticked on the crate's and sdk's `INDEX.md`. Code written without a compile; the
  gate has not run.
- [11-22-2026] (23:06:16) Merged with main's avatar cards: records carry the card ids, which the
  history page names as Characters. Clippy is clean on the workspace and the gacha, sdk,
  resources, dbgate, data and transport tests pass.
- [11-22-2026] (22:47:23) Official 3.4 parity (human, 11-22-2026:
  "For Gacha, emulate the behavior in hk4e, instead of the one from Grasscutter."; and "The
  Beginner's Wish should always be the first banner shown in the Gacha menu.", kept by its
  `gachaSortId` 20000). Ported from `player_gacha_comp.cpp`: prob rules per item type with the
  parent rows and soft pity derived from the client constants, guarantee rules of all five kinds
  with priority and `is_cur_schedule_triggered`, the dynamic up chance (a lost 50/50 triples it),
  the wish config per gacha type, flash cards, the official refresh, the random moved on by every
  info and wish request, the check order, `FAIL` on an empty cost, the newbie costs and limit, the
  wish fields only with a wish config, `cur_schedule_daily_gacha_times`, the newbie banner left
  out of the daily counts, and `onGachaWishReq`'s retcodes with item 0 clearing the path. The
  pack repository's branch `feat/gacha-hk4e-config` reshapes the overlay (format 2.7); it must
  merge after this change. Not built, reported: the `OPEN_STATE_GACHA` check (141), restrictions,
  `is_new_wish` and `GachaOpenWishNotify`, `GachaSimpleInfoNotify`, official's bag count check
  before the schedule, the 400 record's own totals and daily count (400 still shares the 301
  record), item type balancing values (none seeded), and listing a spent beginner's wish as
  official does (the human's answer leaves it out, confirmed 11-22-2026). The calendar override of
  permanent banners belongs to another branch.
- [11-23-2026] (03:26:48) Review fixes. A duplicate counts its unlocked constellations, the
  constellation items still in the bag and those earlier pulls of the same wish gave toward six
  (official counts repeats; no repeat count is stored here). Every pull's grant is planned before
  paying and its bag room checked with `check_grant`, new avatars' initial weapons included
  (`ITEM_EXCEED_LIMIT`). A calendar entry that has ended closes its schedule without the row
  checks and one that fails them closes it with `error!`, so neither reopens a permanent default;
  multi refuses a `GachaBanner` entry naming a row its pack lacks. An `up4` override also shows
  as `display_up4`. The details page reads the up lists from the url (`{up5}` and `{up4}`, filled
  after overrides): the sdk has no calendar of its own, and the pack's `gachaProbUrl` templates
  need the two placeholders before it shows. `GachaWishReq` requests a save. The history page
  answers a store failure as unavailable, and dbgate's `more` reads one row past the page.
  `is_new_wish` follows official: set on a schedule change of a type with a wish config, cleared
  by `GachaOpenWishNotify`, which has no 7.2 cmd id yet. Kept as official, against the review: a
  met rule stays `triggered` across a schedule change unless its reset is `ACTIVITY_CHANGE`
  (`refreshGachaRecord`), which is what step 7's "until the schedule changes" means; a
  `_WITH_CHILDS` rule's wish and up paths are not narrowed to its item types (`calcGachaDrop`).
  In-game checks whose code changed are unticked on the crate's and sdk's `INDEX.md`.
- [11-23-2026] (04:21:02) The wish open state and the login notify, as official 3.4 (see "The wish
  open state" under the wish transaction): `OPEN_STATE_GACHA` (31) is checked before anything else
  in the three gacha requests (a bare 141, no random) and in `GachaOpenWishNotify` (nothing
  changes); `GachaSimpleInfoNotify` (7.2 cmd id 1463) is sent in the login burst at the game's new
  `RANK_GACHA` (1900) while any schedule is open, `is_new` from the records' `new_wish`. The test
  pack carries a closed row 31 that the harness opens. In-game checks are unticked on the crate's
  `INDEX.md`. Still not built: restrictions and the 400 record's own totals.
- [11-23-2026] (06:10:36) M8 plan tick sweep against main: ticked the avatar card task
  (`crates/open-shen-feature-gacha/src/card.rs`, used by `wish.rs` for the pull, the record and
  the up lists; the pack repository's converted overlay merged from `fix/gacha-avatar-cards`), the
  official 3.4 parity task (`roll.rs`, `state.rs`, `banner.rs`, `handlers.rs`, `wish.rs`, merged
  from `feat/feature-gacha-hk4e-parity`) and the pack task (`tool/scripts/gacha_hk4e.py` and pack
  format 2.7, merged from `feat/gacha-hk4e-config` after the server change). The pack repository
  holds no separate card conversion script; its overlay is converted. Added a task for the 400
  record's own totals and the restrictions. The chronicled wish and the runtime banner rows stay
  blocked on client recovery and open question 1.
- [11-23-2026] (05:17:01) Client recovery on `fix/proto-v72-client-recovered-ids`, static analysis
  of the 7.2 client; evidence in `overrides.json`, golden tests in `v72/tests/golden.rs`.
  `GachaWishReq` is 24302 (`gacha_type` 3, `gacha_schedule_id` 9, `item_id` 11; item 0 clears the
  path) and `GachaOpenWishNotify` is 6518 (`gacha_schedule_id` 6, `gacha_type` 8), which the client
  sends on opening a banner's wish panel only while that banner's `is_new_wish` is set, clearing it.
  `GachaInfo.is_new_wish` is 1859, not AstaPS's 514: the info parser stores 1859 into the flag that
  panel reads, and 514 into another flag a different panel's request clears (meaning not recovered).
  The handlers and the `GachaWishConfig` rows are not built here.
- [11-23-2026] (15:26:06) Epitomized Path on weapon banners: the pack repository's
  `overlay/7.2.0/GachaWishConfig.json` gets one hand-written row, `GACHA_TYPE_ACTIVITY_WEAPON` on
  its five-star up weapons with `wishMaxProgress` 1, the 7.2 rule (official 3.4 and Grasscutter's
  default took 2); no source holds the official 7.2 row. No server change:
  the loader, the roll's wish step and the three wish packets were built. In-game checks on the
  crate's `INDEX.md` are no longer blocked and stay unticked.
- [11-23-2026] (15:29:04) Every known banner is pack data, the calendar alone choosing what shows:
  the pack repository adds rows `302` (Arlecchino's rerun, wish-2, Odette's four-stars), `304`
  (Flins), `305` (Ineffa, wish-2) and `306` (Bloodsoaked Ruins and Fractured Halo), Inferred from
  the art those 7.2 prefabs carry, with pools built as the script-written rows'. No calendar entry
  changed, so the banners on show stay as they were. The overlay README now also records `308`.
  Agent picks: the lower prefab of a phase is the character event wish, a rerun takes its first
  run's title. Not built: four-star up lists for `304` and `305` (not identified). In-game checks
  are unticked on the crate's `INDEX.md`.
- [11-23-2026] (15:29:44) Banner titles after the 3.2 rows: the 7.2 text map is client data and
  ships in the excel dump, so no server-only data is needed. Every row's `titleTextmap` is a key of
  the 7.2 `ManualTextMapConfigData` (the rows already carry the character-keyed `A0{n}` titles,
  Skirk's `UI_GACHA_SHOW_PANEL_A0236_TITLE` among them), and each coloured title matches its
  five-star's element. The pack repository's overlay README says where the keys come from. In-game
  check unticked on the crate's `INDEX.md`.
- [11-23-2026] (15:30:14) Banner prefabs for characters and weapons without a row, searched in the
  7.2 client: its asset bundles are encrypted and the binary carries no prefab names, so the only
  evidence is the art of the prefabs already opened in the client. `A307` carries an Anemo
  five-star's art with Vodyanitsa's four-stars, and Vesna is the only Anemo five-star without a
  row, so the pack repository adds row `307` (Vesna, title `A0250`), Inferred. Not built: Mitya and
  the six five-star weapons (two swords, two catalysts, a claymore, a bow), on none of `A302` to
  `A308`; a task above says what to open in the client. In-game check unticked on the crate's
  `INDEX.md`.
- [11-23-2026] (23:58:00) On `feat/m8-small-leftovers`: designed and built as "The 400 record" and
  "Restrictions" above. A wish-2 banner keeps its own record (totals, `schedule_total`,
  `total_ten`, `schedule_daily`) beside the shared 301 pity record, which still takes every pull's
  totals but no longer its daily count; `[game.gacha] general_restrict` (off by default) turns on
  the `GachaRestrictConfigData` general daily limit (1410) and `is_under_general_restrict`. Tests
  `a_wish_2_pull_counts_on_its_own_record_and_on_the_shared_pity`,
  `the_general_restriction_refuses_a_wish_past_its_types_daily_limit` and
  `with_the_restriction_off_a_wish_passes_its_types_limit` (seen failing on `todo!()` stubs
  first) and resources' `a_restrict_row_reads_its_type_and_the_scrambled_general_limit`. Agent
  pick: `GGFNIEKPCJJ` read as the general limit (both scrambled limits are 2000 on every 7.2 row).
  Not built: the minors restriction (official `Player::isMinor`, which no account carries).
- [11-24-2026] (00:02:18) In-game T2 fails on `fix/game-ingame-t2-gacha-face-fails`:
  - Capturing Radiance (T2-6): `DoGachaRsp.make_win_50_50` is 462 in 7.2, recovered statically
    (the class's reader stores the bool on tag 3696, its only unnamed bool, and the DoGachaRsp
    handler hands it to the gacha module beside the pulled items); mapped in the protocol
    repository with a golden test. The Capturing Radiance check can now run.
  - Details page up lists (T2-7): the pack's `gachaProbUrl` templates carry only `{banner}`, so
    the page never saw an override. `GachaInfo`'s details url now gets `up5` and `up4` appended,
    after overrides, when its template lacks the placeholders; the sdk still reads them from the
    url, so it shows the banner's live calendar entry without a calendar of its own. The banner
    panel art is a baked prefab; the up4 check now names `GetGachaInfoRsp` and the details page.
  - New wish mark: the 7.2 client stores `GachaSimpleInfoNotify.is_new` (8) in its gacha module
    and raises red point 1061 from it, the dot on the HUD's wish icon; its Paimon menu wish tile
    has no red point. Seen on client 2: the dot showed after the 04:25Z relog with `is_new` true
    and was gone after the 04:35Z and 04:51Z logins with `{}`. No server change; the check names
    the HUD icon.
- [11-24-2026] (02:27:24) In-game L3-1 on `fix/game-ingame-lead3-fails` (no code change): the 7.2
  client fills the banner panel's four-star names from `display_up4_item_list` (7.2 field 57),
  one per text slot of the panel, and appends its "etc." text only to the list's last entry. The
  A306 panel has one slot and the inferred row `306` lists five weapons, so it names 11403
  without "etc.". Official sends the row's `displayUp4ItemList` as is, so the fix is pack data:
  row `306` (and any weapon row inferred the same way) lists only the weapon its panel names
  (079 "Gacha banners and pools"). The 1306 check is reworded for the pack change, not run.
- [11-24-2026] (06:30:00) The chronicled wish's gacha type is 500 (`GACHA_TYPE_ACTIVITY_CITY` in
  the 7.2 client's enum), written in `v72/client_codes.toml` under `gacha_type`
  (`feat/m8-recovery-r3`). No `GachaType` variant yet: the pack has no banner rows of the type
  and its pool and pity rules are server-only.
- [11-24-2026] (12:00:00) On `feat/m8-recovery-r4`: the four-stars of `304` and `305` are not
  recoverable statically. The 7.2 client binary names no up list for a prefab (the banner
  rows that carry one are pack data), and the four-stars appear only in the panel art, which
  needs the client rendering it; the box stays open for an in-game look at each panel's Details
  page.
- [11-24-2026] (11:22:07) Chronicled wish on `feat/m8-sweep-e-batch-1`: 017's `GachaType` gains
  `ActivityCity` (`GACHA_TYPE_ACTIVITY_CITY`, 500), so its banner rows load, open under type 500
  and roll on their own pity record. Agent pick: the code is a constant in resources, which does
  not depend on the protocol crate, pinned to `v72/client_codes.toml` by
  `the_chronicled_wish_code_is_the_7_2_client_s`, instead of a lookup at load. No 3.4 source has
  the chronicled wish's pity or Chronicled Path rules and the pack has no row of the type, so
  nothing opens until a pack carries one (079 "Gacha banners and pools"); the 3.4 history page
  lists no type 500 tab. Tests seen failing on a `todo!()` code first; in-game check unticked.
- [11-27-2026] (01:55:34) Banner rows at runtime on `feat/feature-gacha-area-reload`: the
  console's `gacha reload` reads the gacha area again and swaps it into every world of the game,
  keeping each calendar entry and its overrides, then resends `GachaSimpleInfoNotify` (option 3,
  human 11-24-2026). Agent picks: a local command per game server rather than an admin method
  fanned out to every game; the raw entries kept in `BannerWindows` so a reload reads them again
  against the new rows; token drops and restrictions read through the reloaded tables too.
  Multi's banner id list and sdk's details page still read their own pack at start. Tests seen
  failing on `todo!()` stubs first; in-game check FEA-13 unticked.
- [11-28-2026] (07:47:58) Coverage sweep of the 26 open items against main
  (`docs/plan-sweep-064-063-035`). No item is a GAP, so no code changed.
  - STALE, the 24 `**In-game:**` items of the Tests list: copies of the checks `docs/CATALOGUE.md`
    holds under FEA-1 to FEA-30, where their state lives. The Epitomized Path copy still asked for
    two other five-stars; FEA-23's ticked check expects one, matching the pack's
    `wishMaxProgress` of 1 (Data's prose still says 2). The list now names the catalogue features.
  - BLOCKED, kept open: Mitya and the six five-star weapons (FEA-7) and the four-star up lists of
    `304` and `305` (FEA-8), both client recovery that needs the 7.2 client rendering the panels.
- [11-28-2026] (08:05:12) On `docs/plan-sweep-062-068-075-061-043`: the Data table, the banner
  prose, the Epitomized Path task and the 11-23 (15:26:06) entry said `wishMaxProgress` 2, but the
  pack row and FEA-23's ticked check use 1. They now say 1 in 7.2 and 2 in official 3.4, and
  FEA-23's partial tag names the one-point row.
- [12-03-2026] (b263, `feat/player-avatar-duplicate-conversion`, FEA-19) A duplicate's transfer
  items are 056's `duplicate_items`, one `GachaTransferItem` each, so on a pack carrying official
  3.4's card change table the starglitter rides with the constellation item or Stella Fortuna,
  as official's `doGacha` lists the card's `AddItemContextHolder` transfers. Official 3.4's
  avatar token drops (29000001, 29000002) are empty, so `7.2.0-wave96`'s
  `Server/GachaTokenDrop.json` drops its four avatar rows. Tests
  `a_duplicate_on_a_card_change_pack_lists_its_row_s_items_as_transfer_items`,
  `a_maxed_five_star_on_a_card_change_pack_lists_the_stella_fortuna_then_its_starglitter` and
  `a_maxed_four_star_on_a_card_change_pack_lists_only_its_starglitter`, seen failing first on
  the stub. FEA-19's three ticked duplicate checks unticked, as the code behind them changed.
- [12-04-2026] (b311, `fix/feature-gacha-banner-prefab`, R-9, FEA-15) Every opening of the wish
  menu asked to download resources again and banners 316 to 318 showed "Loading failed". Their
  titles (`A0243`, `A0245`, `A021`), gacha types and up items are all in the 7.2 client's data;
  their prefabs `GachaShowPanel_A316` to `A318` are not, while `A308` and below render. No client
  table or binary string lists the prefabs, so `BannerSet` leaves out a row whose prefab or
  preview is `A316` or later (`PrefabNotInClient`, "Banners" above); the rows stay in the pack.
  Agent picks: the line at the first prefab seen failing rather than a list of the three, any
  other prefab shape kept, and `check_reload` not applying it. Tests
  `prefabs_before_the_first_one_the_client_lacks_ship` and
  `a_banner_whose_prefab_the_client_lacks_is_dropped`, seen failing on `todo!()` stubs first; the
  fixture rows now use prefab `A022`. In-game check under FEA-15 unticked.
- [12-14-2026] (`fix/feature-gacha-operator-traps`) Three operator traps the admin page
  (`docs/wiki/GACHA.md`) had to work around:
  - A `GachaBanner` entry on a permanent schedule id that fails the checks is skipped with
    `error!` and leaves the always-open default up, as "Banners" says; the 11-23 (03:26:48) entry
    had made it close the schedule. An ended entry still closes it, and a failed entry on any
    other schedule still closes that schedule. Test
    `an_entry_that_fails_its_checks_leaves_its_permanent_default_open`, seen failing first.
  - `gacha reload` reaches every game of the region through the new `gacha.reload` subject
    ("Banner rows at runtime"), replacing the 11-27 pick of a local command per game server. The
    reply counts game servers instead of worlds. Test
    `a_region_reload_reaches_this_game_through_the_broker`, seen failing on `todo!()` stubs; the
    fan-out to other games is an in-game check (FEA-13).
  - Multi reads its banner row ids again when a set names an unknown row, rather than keeping
    those of its start. Agent pick: read on a miss, not on `gacha reload`, so it holds however the
    pack changed. Tests `a_banner_row_the_pack_gained_after_start_is_accepted` (seen failing
    first) and `a_pack_with_no_banner_rows_keeps_the_ids_read_at_start`.
  In-game checks under FEA-9 and FEA-13 unticked.
