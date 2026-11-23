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
the 7.2 Capturing Radiance rule reconstructed from the client's published rates, the roll as a pure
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
  yet owned, and for duplicates `avatar::duplicate_item(&ResourcePack, AvatarId, talents: u32)
  -> Option<ItemCount>` (056's rule: the constellation item below six constellations, one
  Masterless Stella Fortuna, item 104300, for a five-star at six or more, `None` for a four-star at
  six or more) with `avatar::talent_count(&World, Entity) -> u32`. An avatar id passed to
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
`gachaType` is none of the eight reads as `GachaType::Unknown` and is dropped at load. The shape
below is the original sketch:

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
was read (009), and read from `open_shen_proto::client_codes("v72")`, family `"gacha_type"`,
matched by the client enum member name. Its banners are refused at load while that file has no
entry for it. Not built: `v72/client_codes.toml` has no `gacha_type` family yet, so no chronicled
banner can load (see Progress).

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
schedule in `onGetGachaInfoReq`; the leaving out follows the human's answer.

`apply_banner_windows` reads each entry and skips it with `warn!` when its row is missing, a
condition kind is not one of the two above or has the wrong param count, the payload does not
decode as `BannerOverridesBin`, or an override fails validation (036 leaves these checks to the
owner). Every change reaches the game as `ActivityChangedNotify`, so the wish menu sees it on its
next `GetGachaInfoReq` without a restart; a wish already checked against the old entry completes.
Validation of rows at load, each failure dropping the banner with `warn!`: the prob rule exists
and every rarity row sums to at most 10000 before the remainder rule; every pool item exists in
the item tables; every up item is in the pool with the up config's rarity; no guarantee rule id is
listed twice; every guarantee rule's rarity is a rarity of the prob rule; and every rarity can
finish a pull: no up list is empty, each rarity has a pool item
outside its up list, no item type's items outside the up list all weigh 0, and no item type's
weights sum past `u32::MAX`. Overridden up lists go through the same draw checks, so a loaded
banner never answers a wish `GACHA_INAVAILABLE` at random. With these checks a loaded banner
never reaches the roll's fallback of a `Lost` with no non-up item; it stays for tables that were
not checked.

### Banner rows at runtime (design, not built)

Only a banner's window is runtime state today: the calendar entry lives in multi's store and
reaches every world on `ActivityChangedNotify`, so opening, closing or moving a banner is instant.
The row itself (prefab, title, type, costs, up lists, pool, rule) is pack data, read once per
process (016, "Hot reload: none"), so a new or changed row needs a pack rebuild and a game server
restart; only up lists and sort id can already change per entry through `BannerOverridesBin`. Ways
to make rows changeable without a restart, for a later task:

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

Recommended: 1 when the need is new art or items on existing rules, 2 when operators must author
whole banners; 3 only if neither is built. Open until a human picks one.

### The roll

Probabilities are in ten-thousandths. Two levels, as the official `calcGachaDrop`: first the
rarity (parent type), then the item type inside it, each with its own soft pity counter.

```rust
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PityState {
    pub since_rarity: BTreeMap<Rarity, u32>,           // GachaItemParentTypeData.last_gacha_times
    pub since_item_type: BTreeMap<GachaItemType, u32>, // GachaItemTypeData.last_gacha_times
    pub up_lost: BTreeMap<Rarity, u32>,                // GachaUpData.gacha_no_up_times
    pub guarantees: BTreeMap<u32, u32>,                // rule id to pulls since it last fired
    pub wish: Option<Wish>,
    pub total: u32,
    pub radiance_streak: u32,                          // lost 50/50s since the last Radiance
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wish { pub item: ItemId, pub progress: u32 }

pub struct RollTables<'a> {
    pub rarities: &'a [ProbRow<Rarity>],       // priority order, highest first
    pub item_types: &'a [ProbRow<GachaItemType>],
    pub pool: &'a [GachaPoolRow],
    pub up: &'a [UpConfig],
    pub guarantees: &'a [GuaranteeRule],
    pub wish_max: u32,                         // 0 = banner has no wish
    pub radiance: Option<&'a RadianceRule>,    // character event banners only
}
/// Capturing Radiance, reconstructed (no official source): chance in ten-thousandths that a lost
/// 50/50 turns into a win, by `radiance_streak` (the last entry covers every longer streak).
pub struct RadianceRule { pub chance_by_streak: Vec<u32> }
#[derive(Clone, Copy, Debug)]
pub struct ProbRow<T> { pub key: T, pub base: u32, pub start: u32, pub inc: u32 }
pub struct UpConfig { pub rarity: Rarity, pub prob: u32, pub items: Vec<ItemId> }
pub struct GuaranteeRule { pub id: u32, pub kind: GuaranteeKind, pub count: u32,
                           pub rarity: Rarity, pub reset: GuaranteeReset }   // id: gacha_rule_id
pub enum GuaranteeKind { SpecifiedCount, LoopCount, NCount }   // official GachaGuaranteeType
pub enum GuaranteeReset { Never, ScheduleChange }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pulled { pub item: ItemId, pub item_type: GachaItemType, pub up: UpResult }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpResult { NoUp, Won, Lost, Guaranteed, Wished, Radiance }

/// `below(n)` returns a uniform value in `0..n`; callers pass `|n| rng.below(n)` (020).
pub fn roll_one(t: &RollTables, pity: &mut PityState, below: &mut dyn FnMut(u32) -> u32)
    -> Result<Pulled, RollError>;
pub(crate) fn chance(row: &ProbRow<impl Copy>, times: u32) -> u32;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum RollError {
    #[error("the prob rule has no rarity row")]
    NoRarity,
    #[error("no pool item of {0:?}")]
    EmptyItemType(GachaItemType),
    #[error("no item type has a pool item for {0:?}")]
    EmptyRarity(Rarity),
    #[error("item {0} is up or wished but not in the pool")]
    OutsidePool(ItemId),
}
```

As built, `ProbRow`, `UpConfig`, `GuaranteeRule` and `RadianceRule` are aliases of 017's
`GachaProbRow`, `GachaUpRow`, `GachaGuaranteeRow` and `GachaRadianceRow`, so the overlay rows feed
`RollTables` without a copy (agent). An empty item type is a pool type whose weights sum to 0.

`chance(row, times) = row.base + row.inc * (times - row.start)` when `times > row.start`, else
`row.base` (official: `base_prob + inc_guarantee_prob * (times - start_guarantee_count)`). Official
`times` is `total_gacha_times - last + 2`, read before the pull counts, so on the k-th pull since
the last drop of that rarity or item type it is k + 1: the walks pass the counter after step 1's
increment plus one. The raised chance starts on the pull numbered `start`, so the published
character rates need `start` 74 and 9, the weapon rates 63 and 8.

`roll_one`:

1. Add 1 to every `since_rarity`, to the `since_item_type` of every `item_types` row and to every
   guarantee counter (keyed by the rule's `id`, as official keys by `gacha_rule_id`), and to
   `total`. Official reads item-type pity as `total - last` for every type, so it advances on
   every pull, not only on pulls of that rarity.
2. Rarity: if a guarantee rule fires (`SpecifiedCount` when `total == count`, `LoopCount` when
   its counter reaches `count`, `NCount` when its counter reaches `count` without that rarity),
   take its rarity. Otherwise walk `rarities` in order, each taking
   `min(chance(row, since_rarity + 1), 10000 - sum)`;
   the last row takes `10000 - sum` whatever its own chance (official: "total_prob is not 10000"
   is an error, the last type absorbs the rest). Draw `r = below(10000)` and pick by cumulative
   ranges.
3. Reset `since_rarity[picked]` and every guarantee counter of that rarity to 0.
4. Up (when `up` has the rarity): `Wished` if a wish is set, the rarity is S5,
   `progress >= wish_max` and the wish item is still one of `up.items`; else `Guaranteed` if `up_lost[rarity] >= 1`; else `Won` when
   `below(10000) < up.prob`, else, on an S5 pull of a banner with `radiance`, `Radiance` when
   `below(10000) < chance_by_streak[min(radiance_streak, len - 1)]` (drawn even when that chance
   is 0; an empty table draws nothing), else `Lost`. On `Wished` the
   item is the wish item; on `Won`, `Guaranteed` or `Radiance` one of `up.items` by `below(len)`;
   then go to 6.
5. Item type, on `NoUp` and `Lost`: among the rarity's item types that have pool items other than
   up items, by the same chance walk over `since_item_type + 1`. Then one pool item of that type, excluding up items, by pool weight with
   `below(total_weight)`. If no non-up item exists, a `Lost` falls back to the up list (agent).
6. `since_item_type[pulled item type]` to 0 whatever the outcome (official
   `updateLastItemTypeGachaTimes` for every dropped item).
   `up_lost[rarity]`: 0 on `Won`, `Guaranteed`, `Wished`, `Radiance`; +1 on `Lost`.
   `radiance_streak`: +1 on an S5 `Lost`, 0 on `Radiance`, unchanged otherwise. Wish: on an S5
   result, progress 0 when the item is the wish item, else +1.

The draw order (rarity, then up, then radiance, then item type, then item) is fixed, so a test
that feeds a fixed sequence of `below` results gets a fixed list of pulls. Every random value goes
through `below`; nothing reads `WorldRng` inside `roll.rs`.

Capturing Radiance is a 7.2 mechanic the 3.4 code has no trace of. Its shape (a lost 50/50 can
turn into a win, shown by `DoGachaRsp.make_win_50_50`) and its outcome come from the client: the
7.2 wish details text states the consolidated probability of the promotional five-star character,
guarantees and Capturing Radiance included, as 1.103% (the same texts give 1.600% for the
standard wish, 1.480% for the promotional weapon, 1.067% for the chronicled wish). The streak rule
above and the `chance_by_streak` table are the reconstruction, marked `Recovered` in the overlay;
under this streak rule a flat `[1000]` (one lost 50/50 in ten turns) gives 1.103% (simulated 1.109%
over 600,000 fixed-seed pulls of the published character rates), so that is the table the test
fixture pins and the value to seed (agent). The rate alone cannot tell `[1000]` from no radiance
(both land within a few hundredths of 1.103%), so a second test pins the share of five-stars that
are the promotional character: `1 / 1.45` under `[1000]`, `1 / 1.5` without, checked within 0.01
over 1,200,000 pulls with the no-radiance run required to miss;
the table's values are fan-made seed data, and a long simulated run of the seeded rules must give
the client's 1.103% (a test pins it). If an in-game history of real pulls contradicts the streak
rule, the rule is changed here and the figure test still decides the table.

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
(official `refreshGachaRecord`): counters of guarantee rules the banner does not list are dropped,
and when the schedule id differs from `record.schedule_id` the record switches to it:
`schedule_total = 0`, guarantee counters of rules with `ScheduleChange` reset, the wish cleared
for weapon types (agent; the official clears it with the schedule). A wish-2 (400) banner reads
the shared 301 record refreshed against the open character event (301) banner's schedule and
rules instead of its own, and rolls with that 301 banner's guarantee rules, as official walks the
record's own `gacha_guarantee_map`. While no 301 banner is open it leaves the record as it is
(official `findAvatarGachaRecordBySpecial`) and rolls with its own rules whose ids the record
already counts (agent). Alternating between the two keeps the 301 counters. A wish
whose item is not among the reading banner's five-star up items (an operator re-set the entry's
`up5` override) is cleared. `random` starts as a
`WorldRng` value on `PlayerPhase::Spawned` and changes after every accepted wish.

### The wish transaction

`DoGachaReq { gacha_times, gacha_type, gacha_random, gacha_schedule_id }`, one `on_request`
handler:

1. Check, before anything is paid, answering the first failure (`check_grant` takes `&mut World`
   for its exceed notify): times is 1 or 10 (`GACHA_INVALID_TIMES`); the
   banner is open for this player (window and conditions), its schedule id and type match
   (`GACHA_SCHEDULE_NOT_MATCH`, or `GACHA_INAVAILABLE` when nothing is open); a newbie banner
   takes no single pull (`GACHA_INVALID_TIMES`, official "NEWBIE not support 1"); `gacha_random ==
   state.random` (`GACHA_RANDOM_NOT_MATCH`); `gachaTimesLimit` not passed by the pity key's total
   (`GACHA_TIMES_LIMIT`, official `getLeftGachaTimes`; a 0 limit is unlimited and both
   `gacha_times_limit` and `left_gacha_times` answer `u32::MAX`, as official answers every banner
   but the newbie one); the cost, `costItemId` and `costItemNum` for one pull and the ten-pull
   columns for ten, with `check_cost(.., GACHA)` (`GACHA_COST_ITEM_NOT_ENOUGH`); weapon room for
   `times` copies of the pool's first weapon with `check_grant` (`ITEM_EXCEED_LIMIT`; a pool
   without a weapon skips it).
2. Roll `times` pulls on a clone of the record's pity, with
   `|n| world.resource_mut::<WorldRng>().below(n)`. A `RollError` answers `GACHA_INAVAILABLE` and
   logs `error!` naming the banner; nothing was paid yet.
3. Apply: `pay`; then for each pull in order: for an avatar, the pool item resolves to its card
   and avatar (below), then `avatar::by_id` decides. Not owned:
   `avatar::obtain`, and `is_gacha_item_new` is set. Owned: `item::grant` of
   `avatar::duplicate_item(pack, id, talent_count)`, shown as the transfer item: the
   constellation item, for a five-star at six constellations or more one Masterless Stella
   Fortuna (item 104300) instead, and for a four-star at six or more nothing, leaving only its
   token items (056's rule, from `CONST_VALUE_RARE_GROWTH_PARAM`). For a weapon,
   `grant` of the weapon. Token items (starglitter, stardust) are this crate's: they come from
   `GachaTokenDrop` by item type and outcome (`New` for a weapon or a new avatar, `Duplicate`
   below six constellations, `Maxed` at six or more: the first row by id whose `outcome` matches
   or is absent) and are granted in the same call. Each pull is
   checked after the previous one was granted, so two copies
   in one ten-pull convert correctly.
4. Store the rolled pity, bump `schedule_total`, `total_ten` (10 only), `daily`, draw a new
   `random`. A refused wish answers its retcode with the stored `random` in `new_gacha_random`
   and today's count in `daily_gacha_times`: official sets both on every response, and a client
   that echoed a 0 would be refused `GACHA_RANDOM_NOT_MATCH` until it refetched the banners.
5. Push `AppendGachaRecords`, call `report_with(GachaNum, &times, gacha_num)` (every pull counts,
   params unread, as official `GachaNumWatcher`), push `RequestSave { uid }`
   so a wish is not lost to a crash (031's save-on-gacha).
6. Respond `DoGachaRsp` with `gacha_item_list` (one `GachaItem` per pull: `gacha_item`,
   `transfer_items`, `token_item_list`, `is_gacha_item_new`), the new random, wish fields, costs,
   left times, daily times, and `make_win_50_50` true when any pull of the response is
   `Radiance`.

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

`GachaWishReq { gacha_schedule_id, item_id, gacha_type }` sets the wish on a banner with
`wish_max > 0`; the item must be one of its S5 up items (`GACHA_WISH_INVALID_ITEM`), the same
item is `GACHA_WISH_SAME_ITEM`; changing it resets progress to 0.

`GetGachaInfoReq` answers every banner open for the player as `GachaInfo`: schedule, type, times
(begin and end from its calendar entry), costs, prefab paths, title, up lists,
`display_up4_item_list`, `display_up5_item_list` (the entry's overrides applied), wish fields,
left times
and limit, the record and details URLs (from the overlay, with `{schedule}`, `{type}` and
`{banner}` substituted, written to both the plain and the `_oversea` fields), sort id; plus `daily_gacha_times` and `gacha_random`. Restrictions
(`is_under_general_restrict`, `is_under_minors_restrict`) are always false (agent). With no
banner open it answers only `GACHA_INAVAILABLE` (1401), no list and no random, as official
`onGetGachaInfoReq`.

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
}
```

`CountBin { key, value }` is the key and count pair of 010's shared package `open_shen.common`:
`save.proto` writes `import "open_shen/common.proto";` and the crate depends on
`open-shen-common`. Modelled on the official `GachaRecordBin` and `PlayerGachaCompBin`; field 13
has no official counterpart.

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
| `Server/GachaBanner` | none; Grasscutter's hand-authored `Banners.tsj` is the nearest | seeded, Curated from Grasscutter: Beginners' Wish and Wanderlust Invocation (permanent), the 1.0 Venti banner; script-written from Grasscutter and AstaPS: 188 more event banners, one per client prefab either names (each opened by an operator calendar entry) |
| `Server/GachaPool` | none; official pools lived in the database | seeded, Curated from Grasscutter's default pools |
| `Server/GachaProbRule` | none; the published rates are the only source | seeded, Curated from Grasscutter's weights (rule `3` its weapon curves); the `radiance` table is marked recovered |
| `ConstValueExcelConfigData` `CONST_VALUE_RARE_GROWTH_PARAM` | excel, present: `["5", "225", "104300", "7016", "6", ""]` | 056 reads quality 5, item 104300 and six constellations from it; 225 and 7016 unread |
| `Server/GachaTokenDrop` | none; Grasscutter hard-codes starglitter 221 and stardust 222 amounts; official keyed a drop id by item type alone | seeded, Curated from Grasscutter's amounts |
| `GachaRestrictConfigData` | excel, present | not read (restrictions off) |
| `MaterialExcelConfigData`, `WeaponExcelConfigData`, `AvatarExcelConfigData` | excel, present | rarity of pool items; the `MATERIAL_AVATAR` card of each avatar |

Rates, pity values and token amounts are seeded in the pack repository from the published rates,
with provenance marked fan-made, as the human approved ("Seed server overlay from fan-made data").
The 7.2.0 overlay carries Curated rows from Grasscutter's `Banners.tsj` (human, 11-22-2026: "Cite
Grasscutter as the source"): row `16` the Beginners' Wish (permanent schedule `803`, 20 wishes, 8
Acquaint Fate a ten-pull, Noelle the four-star up item), row `22` Wanderlust Invocation (permanent
schedule `893`) and row `19` the 1.0 Venti banner "Ballad in Goblets" (`GachaShowPanel_A019`,
Venti up, Barbara, Fischl and Xiangling the four-star up items), opened by an operator entry such
as `activity calendar set banner 1019 19 <begin> <end>`. Grasscutter's five-star lerp curves are
flattened to one ramp (base 75 then +585 a pull from the 74th for rule `1`, base 80 then +584 for
rule `2`, both certain on the 90th); its four-star curve fits exactly. The pack repository's
`overlay/README.md` lists what was left out; `079#gacha-banners-and-pools` has the dated note.

Overlay shapes (018 format; probabilities in ten-thousandths; a banner row has no window):

```json
{ "id": 1001, "gachaType": "GACHA_TYPE_ACTIVITY_AVATAR", "sortId": 1000,
  "costItemId": 223, "costItemNum": 1, "tenCostItemId": 223, "tenCostItemNum": 10,
  "poolId": 1001, "probRuleId": 1, "gachaTimesLimit": 0, "wishMaxProgress": 0,
  "up": [ { "rarity": "GACHA_ITEM_PARENT_S5", "prob": 5000, "items": [1089] } ],
  "displayUp4": [], "displayUp5": [1089],
  "guarantees": [], "prefabPath": "", "previewPrefabPath": "", "titleTextmap": "",
  "recordUrl": "", "probUrl": "" }
{ "poolId": 1001, "itemId": 1089, "itemType": "GACHA_ITEM_AVATAR_S5", "weight": 1 }
{ "id": 1, "rarities": [ { "key": "GACHA_ITEM_PARENT_S5", "base": 60, "start": 74, "inc": 600 } ],
  "itemTypes": [ { "key": "GACHA_ITEM_AVATAR_S5", "base": 10000, "start": 0, "inc": 0 } ],
  "radiance": { "chanceByStreak": [], "source": "Recovered" } }
{ "id": 1, "itemType": "GACHA_ITEM_AVATAR_S5", "outcome": "Maxed",
  "items": [ { "itemId": 221, "count": 25 } ] }
```

A banner's `guarantees` entry is `{ "id": 1, "kind": "GACHA_GUARANTEE_N_COUNT", "count": 10,
"rarity": "GACHA_ITEM_PARENT_S4", "reset": "GACHA_GUARANTEE_RESET_ACTIVITY_CHANGE" }`, `id` the
official `gacha_rule_id` the pity counter follows across banners and reruns (how to number them:
`079#gacha-banners-and-pools`), kinds
`SPECIFIED_COUNT`, `LOOP_COUNT` and `N_COUNT` and resets `NONE` and `ACTIVITY_CHANGE` under their
official `GACHA_GUARANTEE_` names. A permanent banner row adds `"permanentScheduleId": 893`. A
`GachaTokenDrop` row's `outcome` is `New`, `Duplicate` or
`Maxed`, or absent for every outcome (agent). All four files are optional: a pack without them
loads empty tables and opens no banner.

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
(Grasscutter's weapon curves, 75% up) with `wishMaxProgress` 0, since `GachaWishReq` has no 7.2 id.
Sort ids (agent): 10000 character, 9900 wish-2, 9800 weapon, all below the Beginners' Wish. No
source checked names a prefab for Vesna, Vodyanitsa or Mitya, and most rows after 3.2 have no
four-star up list (no source checked holds one); the overlay README lists them.

A pack without these tables opens no banner, and a rotating banner opens only once an operator
adds its calendar entry; with no banner open `GetGachaInfoReq` answers `GACHA_INAVAILABLE` and the
client shows its wish-unavailable result. A pack with the Curated rows always lists the two
permanent banners.

## Tests

Unit tests (`roll.rs` uses scripted `below` sequences and hand-built tables, the golden tests):

- `chance_stays_at_base_until_the_start_count`, `chance_grows_by_inc_per_pull_after_start`.
- `the_last_rarity_takes_the_remainder_of_ten_thousand`.
- `the_ninetieth_pull_without_a_five_star_is_a_five_star_when_every_draw_is_high`.
- `the_tenth_pull_without_a_four_star_is_a_four_star_when_every_draw_is_high`.
- `a_lost_up_makes_the_next_same_rarity_pull_a_guaranteed_up`.
- `a_won_up_picks_only_from_the_up_items`, `a_lost_up_never_picks_an_up_item`.
- `the_wish_item_comes_when_progress_reaches_the_max`,
  `getting_the_wish_item_resets_progress_and_other_five_stars_add_one`.
- `item_type_counters_advance_on_every_pull_and_reset_on_any_pull_of_that_type`,
  `a_wish_for_an_item_no_longer_up_is_not_granted`, `guarantee_counters_are_keyed_by_the_rule_id`.
- `a_specified_count_guarantee_fires_exactly_at_its_count`.
- `state.rs`: `a_schedule_change_resets_only_rules_marked_schedule_change`,
  `a_refresh_drops_counters_of_rules_the_banner_lacks`, `a_weapon_schedule_change_clears_the_wish`.
- `a_scripted_sequence_gives_the_golden_ten_pull` (fixed table and fixed `below` script against a
  stored list of `Pulled`).
- `a_lost_50_50_turns_into_radiance_when_the_radiance_draw_is_low`,
  `radiance_resets_the_streak_and_a_loss_raises_it`, `a_banner_without_radiance_never_radiates`.
- `the_seeded_rules_give_the_client_stated_consolidated_rates` (a seeded long run, fixed seed:
  1.103% promotional character, 1.600% standard, 1.480% promotional weapon, within a stated
  tolerance), `the_seeded_radiance_table_gives_the_fitted_promotional_share`.
- `an_empty_item_type_is_an_error_not_a_panic`.
- `banner.rs`: `a_banner_with_an_up_item_outside_its_pool_is_dropped`,
  `open_at_orders_banners_by_sort_id`, `a_banner_is_open_only_inside_its_calendar_window`,
  `a_permanent_banner_is_open_at_any_time_without_a_calendar_entry`,
  `a_rotating_banner_beside_permanent_ones_is_open_only_inside_its_window`,
  `a_calendar_entry_on_a_permanent_schedule_id_replaces_its_default`,
  `an_ended_entry_closes_a_permanent_banner_until_the_entry_is_removed`,
  `an_entry_on_a_permanent_schedule_id_keeps_the_row_s_sort_id`,
  `a_second_permanent_row_on_a_taken_schedule_id_stays_closed`,
  `an_older_window_revision_is_ignored`, `two_entries_of_one_row_are_two_banners`,
  `a_banner_with_a_level_condition_is_hidden_below_that_level`,
  `an_entry_with_an_unknown_condition_kind_is_skipped`,
  `an_override_up_item_outside_the_pool_skips_the_entry`,
  `overrides_replace_only_the_fields_they_set`, `draws_need_a_filled_up_list`,
  `draws_need_a_weighted_item_outside_the_up_list_for_each_rarity`,
  `draws_need_each_item_type_weight_sum_to_fit_u32`,
  `a_banner_listing_one_guarantee_rule_id_twice_is_refused`.
- `handlers.rs`: `a_wish_no_longer_up_after_an_override_is_cleared`,
  `permanent_banners_are_listed_with_an_empty_calendar`,
  `the_beginner_banner_takes_8_fates_a_ten_pull_and_leaves_the_list_after_20_wishes`; resources
  `excel/gacha.rs`: `a_permanent_banner_row_reads_its_schedule_id`.
- `types.rs`: `special_activity_avatar_shares_pity_with_activity_avatar`,
  and resources `excel/gacha.rs`: `codes_match_the_3_4_server`.
- `wish.rs` (in-process world, no client): `a_wish_with_a_stale_random_charges_nothing`,
  `a_wish_without_enough_fates_charges_nothing`,
  `copies_of_one_avatar_in_a_ten_pull_give_one_avatar_then_constellation_items`,
  `a_five_star_duplicate_at_six_constellations_gives_a_masterless_stella_fortuna`,
  `a_four_star_duplicate_at_six_constellations_gives_only_token_items`,
  `a_radiance_pull_sets_make_win_50_50`,
  `a_wish_pushes_one_append_intent_with_items_in_pull_order`,
  `a_wish_moves_every_gacha_num_watcher_by_its_pulls_whatever_its_param`,
  `a_refused_wish_answers_the_stored_random_and_the_next_wish_may_echo_it`,
  `a_single_pull_on_the_beginner_banner_is_refused`,
  `alternating_character_event_and_wish_2_pulls_keep_the_shared_schedule`,
  `a_wish_2_pull_is_recorded_under_its_own_type`.
- `card.rs`: `a_card_resolves_to_the_avatar_it_gains`,
  `a_bare_avatar_id_resolves_to_its_levelless_card`, `a_weapon_id_is_sent_as_it_is`,
  `an_avatar_id_pool_is_drawn_and_recorded_as_its_card`,
  `a_card_pool_obtains_the_avatar_and_sends_the_card`,
  `a_card_pool_duplicate_still_converts_to_the_constellation_item`.
- `history.rs`: `get_authkey_pushes_one_issue_intent`,
  `an_issued_authkey_is_answered_with_the_request_fields_echoed`,
  `an_sdk_failure_answers_svr_error`.
- `save.rs`: `gacha_state_round_trips_through_the_save_part`, `gacha_part_matches_golden_bytes`,
  `schema_matches_the_lock_file`.

In-game checks, on `crates/open-shen-feature-gacha/INDEX.md` (need the Curated overlay rows):

- [ ] **In-game:** run `activity calendar set banner 1019 19 <now> <in a year>`, then open the wish
  menu; Beginners' Wish, Wanderlust Invocation and Ballad in Goblets are shown.
- [ ] **In-game:** on Beginners' Wish, make a ten-pull; it takes 8 Acquaint Fate.
- [ ] **In-game:** make 20 wishes on Beginners' Wish, then reopen the wish menu; it is gone and
  Wanderlust Invocation stays.

- [ ] **In-game:** add an operator entry for a seeded banner, then open the wish menu; the banner
  shows with its title, featured items and end date.
- [ ] **In-game:** make a ten-pull with enough fates; the wish animation plays ten results and
  the bag gains exactly what the result screen showed.
- [ ] **In-game:** pull an avatar already owned; the result screen shows the constellation item
  and starglitter, and the bag holds them.
- [ ] **In-game:** on a weapon banner, set a wish item in the epitomized path dialog; reopening
  the dialog shows the chosen item and its fate points.
- [ ] **In-game:** after a few pulls, open the history page from the wish menu; it lists the
  pulls with time, item type, item name and rarity, avatars by name, not id.
- [ ] **In-game:** with the wish menu open, have an operator end a banner early through admin, then
  reopen the menu; the banner is gone without a restart. Set a new window and it returns with the
  new end date.
- [ ] **In-game:** with a player in the world, `activity calendar disable-banner 893 22`, then open
  the wish menu; Wanderlust Invocation is gone without a restart. `activity calendar remove banner
  893` and reopen; it is back.
- [ ] **In-game:** on a fresh account, `activity calendar disable-banner 803 16`, open the wish
  menu; Beginners' Wish is gone. `activity calendar enable-banner 803 16`, reopen; it is back, first
  by sort as before, without a restart.
- [ ] **In-game:** pull a five-star avatar already at six constellations; the result screen shows
  the Masterless Stella Fortuna and the bag holds it.
- [ ] **In-game:** on a character event banner, pull until a lost 50/50 turns into a win; the
  client plays the Capturing Radiance animation for that pull.
- [ ] **In-game:** with both character event banners open, pull once on each, then open the
  history from either; it lists both pulls, one as Character Event Wish and one as Character
  Event Wish-2.

## References

- hk4e-sources: `gameserver/src/player/gacha/player_gacha_comp.cpp` (`onDoGachaReq`, `doGacha`,
  `calcGachaDrop`, `refreshGachaRecord`, `findAvatarGachaRecordBySpecial`, `gachaWishItem`,
  `onGetGachaInfoReq`), `gameserver/src/player/gacha/player_gacha_comp.h` (`GachaRecord`,
  `GachaGuaranteeData`, `GachaUpData`), `hk4e_data/src/db_data_manual/db_gacha_config_mgr.cpp`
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
- [ ] Avatar pool items as `MATERIAL_AVATAR` cards: `card.rs`, both id forms load, the card on
  the wire and in records; the pack repository's 7.2.0 overlay converted by a rerunnable script.
- [ ] Chronicled wish: read `open_shen_proto::client_codes("v72")` family `gacha_type` into a
  `GachaType` variant once 009 records it, then accept its banners.
- [x] Event banner rows in the pack repository for every prefab Grasscutter or AstaPS names
  (human, 11-22-2026), weapon rule `3`, Vesna, Vodyanitsa and Mitya reported without a prefab.
- [ ] Banner rows changeable without a restart: pick one of "Banner rows at runtime", then build
  it.
- [x] Wish history as official 3.4: a record under the banner's own type (wish-2 as 400), the
  history tabs and columns with names and rarity (024), `gacha.list` over several types (029,
  014). Built: `crates/open-shen-feature-gacha/src/wish.rs`, `src/open-shen-sdk/src/http/gacha.rs`.

## Open questions

1. Which way makes banner rows changeable without a restart: wider `BannerOverridesBin`
   overrides, rows in the database, or a reload of the gacha area ("Banner rows at runtime")?
   Recommended: wider overrides first, database rows when operators must author whole banners.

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
