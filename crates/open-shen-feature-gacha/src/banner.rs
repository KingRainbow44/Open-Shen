//! Banner definitions from the overlay, permanent or run by operator `GachaBanner` entries.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, PoisonError};

use open_shen_ecs::prelude::*;
use open_shen_protobuf::{DecodeError, Message};
use open_shen_resources::{
    GachaBannerRow, GachaPoolRow, GachaProbRuleRow, GachaTables, GuaranteeKind, ResourcePack,
};
use open_shen_types::{ItemId, QuestId, UnixMillis};
use tracing::{debug, error, warn};

use crate::handlers::notify_simple_info;
use crate::proto::BannerOverridesBin;
use crate::types::{GachaItemType, GachaType, Rarity};
use crate::wish::card::avatar_card;
use crate::wish::roll::{
    GachaConsts, GuaranteeRule, PROB_TOTAL, ParentRow, RollTables, UpConfig, WishConfig,
    parent_rows,
};

/// 3.4 `NEW_ACTIVITY_COND_QUEST_FINISH`, the code activity entries use too.
const COND_QUEST_FINISH: u32 = 4;
/// 3.4 `NEW_ACTIVITY_COND_PLAYER_LEVEL_GREAT_EQUAL`.
const COND_PLAYER_LEVEL_GREAT_EQUAL: u32 = 14;
/// Permanent banners end 2031-01-01 UTC.
const PERMANENT_END: UnixMillis = UnixMillis(1_924_992_000_000);
/// `GachaShowPanel_A316` is the first prefab seen failing to load in the 7.2 client.
const FIRST_PREFAB_NOT_IN_CLIENT: u32 = 316;

/// Every world builds its own `BannerSet`, so without this each login logs the same rows again.
static REPORTED_UNSHIPPED: Mutex<BTreeSet<u32>> = Mutex::new(BTreeSet::new());

/// One open banner: a calendar or permanent entry over its validated row, overrides applied.
pub struct Banner<'a> {
    /// The entry's id, the `gacha_schedule_id` on the wire.
    pub schedule_id: u32,
    pub entry: &'a BannerEntry,
    pub row: &'a GachaBannerRow,
    pub rule: &'a GachaProbRuleRow,
    pub parents: &'a [ParentRow],
    /// The row's guarantee rules, by priority.
    pub rules: Vec<GuaranteeRule>,
    pub pool: &'a [GachaPoolRow],
    pub up: Vec<UpConfig>,
    /// The Epitomized Path of the banner's gacha type, if it has one.
    pub wish: Option<&'a WishConfig>,
    pub display_up4: &'a [ItemId],
    /// The five-star up items go here, replaced by an override.
    pub display_up5: Vec<ItemId>,
    pub sort_id: u32,
    dynamic_up_base: f32,
}

impl Banner<'_> {
    pub fn gacha_type(&self) -> GachaType {
        self.row.gacha_type
    }

    /// `rules` are the ones the record counts, not the row's.
    pub fn tables<'b>(&'b self, rules: &'b [GuaranteeRule]) -> RollTables<'b> {
        RollTables {
            parents: self.parents,
            item_types: &self.rule.item_types,
            pool: self.pool,
            up: &self.up,
            rules,
            wish: self.wish,
            dynamic_up_base: self.dynamic_up_base,
            radiance: self.rule.radiance.as_ref(),
        }
    }

    /// The up items of `rarity` after overrides.
    ///
    /// Empty when the banner has none.
    pub fn up_items(&self, rarity: Rarity) -> &[ItemId] {
        self.up
            .iter()
            .find(|config| config.rarity == rarity)
            .map_or(&[], |config| &config.items)
    }
}

/// The overlay's banner rows that passed validation, one per world.
#[derive(Resource, Clone)]
pub struct BannerSet {
    data: Arc<ResourcePack>,
    /// From `gacha reload`, where `None` reads the pack's own.
    reloaded: Option<Arc<GachaTables>>,
    valid: BTreeSet<u32>,
    /// Banners left out for a prefab the 7.2 client lacks, with calendar entries closed quietly.
    unshipped: BTreeSet<u32>,
    /// By schedule id, where an operator entry on the same id replaces the default, window and all.
    permanent: BTreeMap<u32, BannerEntry>,
    scheduled: BTreeMap<u32, BannerEntry>,
    /// By prob rule id, empty when the pack lacks the gacha constants.
    parents: BTreeMap<u32, Vec<ParentRow>>,
    dynamic_up_base: f32,
}

impl BannerSet {
    /// Each row that fails validation is dropped with `warn!`, an unshipped one once per process.
    pub fn build(data: Arc<ResourcePack>) -> Self {
        Self::over(data, None)
    }

    fn over(data: Arc<ResourcePack>, reloaded: Option<Arc<GachaTables>>) -> Self {
        let tables = reloaded.as_deref().unwrap_or_else(|| data.gacha());
        let mut unshipped = BTreeSet::new();
        let valid: BTreeSet<u32> = tables
            .banners
            .iter()
            .filter(|row| {
                let checked = check_row(&data, tables, row)
                    .and_then(|()| check_prefabs(row, data.codec().client));
                let Err(error) = checked else {
                    return true;
                };

                let prefab = matches!(error, BannerError::PrefabNotInClient(_));
                if prefab {
                    unshipped.insert(row.id);
                }

                if !prefab || first_report(row.id) {
                    warn!("gacha banner {} dropped: {error}", row.id);
                }

                false
            })
            .map(|row| row.id)
            .collect();
        let permanent = permanent_entries(tables, &valid);
        let scheduled = scheduled_entries(tables, &valid, &permanent);
        let consts = GachaConsts::from_consts(&data.item().const_values);
        let parents = consts.map_or_else(BTreeMap::new, |consts| parents_by_rule(tables, &consts));

        Self {
            data,
            reloaded,
            valid,
            unshipped,
            permanent,
            scheduled,
            parents,
            dynamic_up_base: consts.map_or(0.0, |consts| consts.dynamic_up_base),
        }
    }

    pub(crate) fn tables(&self) -> &GachaTables {
        self.reloaded
            .as_deref()
            .unwrap_or_else(|| self.data.gacha())
    }

    /// The rules of `ids` that still exist, by priority.
    ///
    /// The others are logged and dropped.
    pub fn rules_of(&self, ids: impl IntoIterator<Item = u32>) -> Vec<GuaranteeRule> {
        let table = &self.tables().rules;
        let mut rules: Vec<GuaranteeRule> = ids
            .into_iter()
            .filter_map(|id| table.get(id).cloned())
            .collect();
        rules.sort_by_key(|rule| rule.priority);

        rules
    }

    pub fn wish_config(&self, gacha_type: u32) -> Option<&WishConfig> {
        self.tables().wishes.get(gacha_type)
    }

    /// Unreplaced permanent banners and entries open at `now` whose conditions hold, by sort id.
    pub fn open_at<'a>(
        &'a self,
        windows: &'a BannerWindows,
        now: UnixMillis,
        holds: &dyn Fn(&BannerCond) -> bool,
    ) -> Vec<Banner<'a>> {
        let windowed = windows
            .by_schedule
            .iter()
            .filter(|(_, entry)| entry.begin <= now && now < entry.end)
            .filter(|(_, entry)| entry.conditions.iter().all(holds));
        let defaults = self
            .permanent
            .iter()
            .filter(|(schedule_id, _)| !windows.holds(**schedule_id));
        let scheduled = self
            .scheduled
            .iter()
            .filter(|(id, entry)| entry.begin <= now && now < entry.end && !windows.holds(**id));
        let mut open: Vec<Banner> = defaults
            .chain(scheduled)
            .chain(windowed)
            .filter_map(|(&schedule_id, entry)| self.banner(schedule_id, entry))
            .collect();
        open.sort_by_key(|banner| (banner.sort_id, banner.schedule_id));

        open
    }

    #[cfg(test)]
    fn get<'a>(&'a self, windows: &'a BannerWindows, schedule_id: u32) -> Option<Banner<'a>> {
        let entry = match windows.by_schedule.get(&schedule_id) {
            Some(entry) => entry,
            None if windows.closed.contains(&schedule_id) => return None,
            None => self.permanent.get(&schedule_id)?,
        };
        self.banner(schedule_id, entry)
    }

    fn banner<'a>(&'a self, schedule_id: u32, entry: &'a BannerEntry) -> Option<Banner<'a>> {
        if !self.valid.contains(&entry.banner) {
            return None;
        }

        let tables = self.tables();
        let row = tables.banners.get(entry.banner)?;
        let rule = tables.prob_rules.get(row.prob_rule_id)?;
        let parents = self.parents.get(&rule.id)?;
        let overrides = &entry.overrides;
        let up = with_overrides(&row.up, overrides).ok()?;
        let display_up5 = if overrides.display_up5.is_empty() {
            let up5 = up.iter().find(|config| config.rarity == Rarity::S5);
            up5.map_or_else(Vec::new, |config| config.items.clone())
        } else {
            overrides.display_up5.clone()
        };

        let display_up4 = if !overrides.display_up4.is_empty() {
            &overrides.display_up4
        } else if !overrides.up4.is_empty() {
            &overrides.up4
        } else {
            &row.display_up4
        };

        Some(Banner {
            schedule_id,
            entry,
            row,
            rule,
            parents,
            rules: self.rules_of(row.rules.iter().copied()),
            pool: tables.pools.get(row.pool_id),
            up,
            wish: tables.wishes.get(row.gacha_type.code()),
            display_up4,
            display_up5,
            sort_id: if overrides.sort_id == 0 {
                row.sort_id
            } else {
                overrides.sort_id
            },
            dynamic_up_base: self.dynamic_up_base,
        })
    }
}

/// One operator `GachaBanner` calendar entry, read and checked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BannerEntry {
    /// The calendar entry's `ref_id`: the `GachaBanner` row.
    pub banner: u32,
    pub begin: UnixMillis,
    pub end: UnixMillis,
    /// Every one must hold, and empty is everyone.
    pub conditions: Vec<BannerCond>,
    pub overrides: BannerOverrides,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BannerCond {
    PlayerLevelAtLeast(u32),
    QuestFinished(QuestId),
}

impl BannerCond {
    fn read(kind: u32, params: &[u32]) -> Option<Self> {
        match (kind, params) {
            (COND_PLAYER_LEVEL_GREAT_EQUAL, &[level]) => Some(Self::PlayerLevelAtLeast(level)),
            (COND_QUEST_FINISH, &[quest]) => Some(Self::QuestFinished(QuestId(quest))),
            _ => None,
        }
    }
}

/// From `BannerOverridesBin`, where an empty list or 0 keeps the row's value.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BannerOverrides {
    pub up5: Vec<ItemId>,
    pub up4: Vec<ItemId>,
    pub display_up5: Vec<ItemId>,
    pub display_up4: Vec<ItemId>,
    pub sort_id: u32,
}

impl BannerOverrides {
    /// An empty payload is no override.
    fn decode(payload: &[u8]) -> Result<Self, DecodeError> {
        let bin = BannerOverridesBin::decode(payload)?;
        let items = |ids: Vec<u32>| ids.into_iter().map(ItemId).collect();

        Ok(Self {
            up5: items(bin.up5_items),
            up4: items(bin.up4_items),
            display_up5: items(bin.display_up5_items),
            display_up4: items(bin.display_up4_items),
            sort_id: bin.sort_id,
        })
    }
}

/// The calendar's `GachaBanner` entries by banner schedule id, one copy per world.
#[derive(Resource, Clone, Debug, Default)]
pub struct BannerWindows {
    revision: u64,
    by_schedule: BTreeMap<u32, BannerEntry>,
    /// Ended entries, and unreadable ones on a schedule with no permanent default.
    closed: BTreeSet<u32>,
    /// As applied, so a reload reads them again against its rows.
    raw: Vec<RawBannerEntry>,
}

impl BannerWindows {
    fn holds(&self, schedule_id: u32) -> bool {
        self.by_schedule.contains_key(&schedule_id) || self.closed.contains(&schedule_id)
    }
}

/// Multi's calendar entry fields, as the glue hands them over.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawBannerEntry {
    pub id: u32,
    pub ref_id: u32,
    pub begin: UnixMillis,
    pub end: UnixMillis,
    /// `(kind, params)`, 3.4 `NewActivityCondType` codes.
    pub conditions: Vec<(u32, Vec<u32>)>,
    /// A `BannerOverridesBin`, or empty.
    pub payload: Vec<u8>,
}

#[derive(Debug, thiserror::Error)]
pub enum BannerError {
    #[error("invalid or conflicting default schedule {0}")]
    InvalidSchedule(u32),
    #[error("its gacha type has no 3.4 code")]
    UnknownType,
    #[error("the beginner's wish row needs the newbie costs and no other row may set them")]
    NewbieCost,
    #[error("the pack lacks a `CONST_VALUE_GACHA_*` constant")]
    NoConsts,
    #[error("prob rule {0} does not exist")]
    MissingRule(u32),
    #[error("prob rule {0} has no item type row")]
    NoRarity(u32),
    #[error("pool item {0} is not in the item tables")]
    UnknownPoolItem(ItemId),
    #[error("up item {0} is not a pool item of the up rarity")]
    UpOutsidePool(ItemId),
    #[error("the {0:?} up list is empty")]
    EmptyUp(Rarity),
    #[error("no pool item of {0:?} is outside the up lists")]
    NothingBesideUp(GachaItemType),
    #[error("every pool item of {0:?} outside the up lists weighs 0")]
    ZeroWeight(GachaItemType),
    #[error("the pool weights of {0:?} sum past u32")]
    WeightsPastLimit(GachaItemType),
    #[error("guarantee rule id {0} is listed twice")]
    DuplicateGuarantee(u32),
    #[error("guarantee rule {0} does not exist")]
    MissingGuarantee(u32),
    #[error("guarantee rule {0} lacks a param its kind reads, or its prob rule never draws it")]
    BadGuarantee(u32),
    #[error("the row has no {0:?} up list to override")]
    NoUpToOverride(Rarity),
    #[error("prefab {0} is not in the 7.2 client")]
    PrefabNotInClient(String),
    #[error("banner row {0} does not exist or was dropped")]
    MissingRow(u32),
    #[error("banner row {0} was left out, its prefab is not in the 7.2 client")]
    Unshipped(u32),
    #[error("condition kind {kind} with params {params:?} is not a level or quest condition")]
    Condition { kind: u32, params: Vec<u32> },
    #[error("payload: {0}")]
    Payload(#[from] DecodeError),
}

/// Replaces the copy unless `revision` is older.
///
/// Ended entries close their schedule, unusable ones too unless it's permanent.
pub fn apply_banner_windows(
    world: &mut World,
    revision: u64,
    entries: impl IntoIterator<Item = RawBannerEntry>,
) {
    let current = world.resource::<BannerWindows>().revision;
    if revision < current {
        return debug!("banner windows revision {revision} dropped, {current} is newer");
    }

    let now = world.resource::<WallClock>().now();
    let set = world.resource::<BannerSet>();
    let mut windows = BannerWindows { revision, ..BannerWindows::default() };
    for raw in entries {
        windows.raw.push(raw.clone());
        let id = raw.id;
        if raw.end <= now {
            windows.closed.insert(id);
            continue;
        }

        let has_default = set.permanent.contains_key(&id) || set.scheduled.contains_key(&id);
        match read_entry(set, raw) {
            Ok(entry) => {
                windows.by_schedule.insert(id, entry);
            }
            Err(error) if has_default => {
                error!("gacha banner entry {id} skipped, its default stays: {error}");
            }
            Err(error @ BannerError::Unshipped(_)) => {
                debug!("gacha banner entry {id} closed: {error}");
                windows.closed.insert(id);
            }
            Err(error) => {
                error!("gacha banner entry {id} closed: {error}");
                windows.closed.insert(id);
            }
        }
    }

    *world.resource_mut::<BannerWindows>() = windows;
}

/// Swaps in reloaded tables, keeping the calendar's entries.
///
/// False when already held or no gacha.
pub fn reload_banners(world: &mut World, tables: Arc<GachaTables>) -> bool {
    let Some(set) = world.get_resource::<BannerSet>() else {
        return false;
    };

    let held = set.reloaded.as_ref();
    if held.is_some_and(|held| Arc::ptr_eq(held, &tables)) {
        return false;
    }

    let set = BannerSet::over(set.data.clone(), Some(tables));
    world.insert_resource(set);

    let windows = world.resource::<BannerWindows>();
    let (revision, raw) = (windows.revision, windows.raw.clone());
    apply_banner_windows(world, revision, raw);

    let index = world.resource::<PlayerIndex>();
    let players: Vec<Entity> = index.iter().map(|(_, player)| player).collect();
    for player in players {
        notify_simple_info(world, player);
    }

    true
}

/// Why `gacha reload` refused its tables.
#[derive(Debug, thiserror::Error)]
pub enum ReloadError {
    /// A missing schedule file loads as an empty table.
    #[error("the banner schedule has no rows")]
    NoBanners,
    #[error("banner rows refused: {}", refused_rows(.0))]
    BadRows(Vec<(u32, BannerError)>),
}

/// The startup row check against the running pack, all rows or nothing, giving the row count.
pub fn check_reload(data: &ResourcePack, tables: &GachaTables) -> Result<usize, ReloadError> {
    if tables.banners.is_empty() {
        return Err(ReloadError::NoBanners);
    }

    let mut refused = Vec::new();
    let mut taken: BTreeSet<_> = tables
        .banners
        .iter()
        .filter_map(|row| row.permanent_schedule_id)
        .collect();
    for row in tables.banners.iter() {
        let checked =
            check_row(data, tables, row).and_then(|()| check_default_schedule(row, &mut taken));
        if let Err(error) = checked {
            refused.push((row.id, error));
        }
    }

    if !refused.is_empty() {
        return Err(ReloadError::BadRows(refused));
    }

    Ok(tables.banners.len())
}

fn refused_rows(rows: &[(u32, BannerError)]) -> String {
    let rows: Vec<String> = rows
        .iter()
        .map(|(id, error)| format!("{id} ({error})"))
        .collect();
    rows.join(", ")
}

fn read_entry(set: &BannerSet, raw: RawBannerEntry) -> Result<BannerEntry, BannerError> {
    if set.unshipped.contains(&raw.ref_id) {
        return Err(BannerError::Unshipped(raw.ref_id));
    }

    let tables = set.tables();
    let row = tables.banners.get(raw.ref_id);
    let row = row
        .filter(|row| set.valid.contains(&row.id))
        .ok_or(BannerError::MissingRow(raw.ref_id))?;

    let mut conditions = Vec::with_capacity(raw.conditions.len());
    for (kind, params) in raw.conditions {
        let Some(cond) = BannerCond::read(kind, &params) else {
            return Err(BannerError::Condition { kind, params });
        };
        conditions.push(cond);
    }

    let overrides = BannerOverrides::decode(&raw.payload)?;
    let up = with_overrides(&row.up, &overrides)?;
    let rule = tables.prob_rules.get(row.prob_rule_id);
    let rule = rule.ok_or(BannerError::MissingRule(row.prob_rule_id))?;
    check_draws(rule, tables.pools.get(row.pool_id), &up)?;

    Ok(BannerEntry {
        banner: raw.ref_id,
        begin: raw.begin,
        end: raw.end,
        conditions,
        overrides,
    })
}

/// One entry per permanent schedule id.
///
/// A later row on a taken id is left out with `warn!`.
fn permanent_entries(tables: &GachaTables, valid: &BTreeSet<u32>) -> BTreeMap<u32, BannerEntry> {
    let mut permanent: BTreeMap<u32, BannerEntry> = BTreeMap::new();
    for row in tables.banners.iter() {
        let schedule_id = row.permanent_schedule_id;
        let Some(schedule_id) = schedule_id.filter(|_| valid.contains(&row.id)) else {
            continue;
        };

        if let Some(taken) = permanent.get(&schedule_id) {
            let first = taken.banner;
            warn!(
                "gacha banner {} not permanent: schedule {schedule_id} is {first}'s",
                row.id
            );
            continue;
        }

        let entry = BannerEntry {
            banner: row.id,
            begin: UnixMillis(0),
            end: PERMANENT_END,
            conditions: Vec::new(),
            overrides: BannerOverrides::default(),
        };

        permanent.insert(schedule_id, entry);
    }

    permanent
}

fn check_default_schedule(
    row: &GachaBannerRow,
    taken: &mut BTreeSet<u32>,
) -> Result<(), BannerError> {
    if let Some(schedule) = row.default_schedule
        && (schedule.id == 0
            || schedule.begin >= schedule.end
            || row.permanent_schedule_id.is_some()
            || !taken.insert(schedule.id))
    {
        return Err(BannerError::InvalidSchedule(schedule.id));
    }
    Ok(())
}

fn scheduled_entries(
    tables: &GachaTables,
    valid: &BTreeSet<u32>,
    permanent: &BTreeMap<u32, BannerEntry>,
) -> BTreeMap<u32, BannerEntry> {
    let mut entries = BTreeMap::new();
    let mut taken = permanent.keys().copied().collect();
    for row in tables.banners.iter().filter(|row| valid.contains(&row.id)) {
        let Some(schedule) = row.default_schedule else {
            continue;
        };
        if let Err(error) = check_default_schedule(row, &mut taken) {
            warn!("gacha banner {}: {error}", row.id);
            continue;
        }
        let entry = BannerEntry {
            banner: row.id,
            begin: UnixMillis(u64::from(schedule.begin) * 1000),
            end: UnixMillis(u64::from(schedule.end) * 1000),
            conditions: Vec::new(),
            overrides: BannerOverrides::default(),
        };
        entries.insert(schedule.id, entry);
    }
    entries
}

fn with_overrides(
    up: &[UpConfig],
    overrides: &BannerOverrides,
) -> Result<Vec<UpConfig>, BannerError> {
    let mut up = up.to_vec();
    for (rarity, items) in [(Rarity::S5, &overrides.up5), (Rarity::S4, &overrides.up4)] {
        if items.is_empty() {
            continue;
        }

        let config = up.iter_mut().find(|config| config.rarity == rarity);
        let config = config.ok_or(BannerError::NoUpToOverride(rarity))?;
        config.items.clone_from(items);
    }

    Ok(up)
}

/// Every item type of `rule` can finish a pull, so a loaded banner never fails a wish at random.
fn check_draws(
    rule: &GachaProbRuleRow,
    pool: &[GachaPoolRow],
    up: &[UpConfig],
) -> Result<(), BannerError> {
    check_up(pool, up)?;
    let is_up = |item: &ItemId| up.iter().any(|config| config.items.contains(item));
    for item_type in rule.item_types.iter().map(|row| row.item_type) {
        let rest = pool
            .iter()
            .filter(|row| row.item_type == item_type && !is_up(&row.item_id));
        let (count, weight) = rest.fold((0, 0), |(count, weight), row| {
            (count + 1, weight + u64::from(row.weight))
        });

        if count == 0 {
            return Err(BannerError::NothingBesideUp(item_type));
        }

        if weight == 0 {
            return Err(BannerError::ZeroWeight(item_type));
        }

        if weight > u64::from(u32::MAX) {
            return Err(BannerError::WeightsPastLimit(item_type));
        }
    }

    Ok(())
}

fn check_up(pool: &[GachaPoolRow], up: &[UpConfig]) -> Result<(), BannerError> {
    for config in up {
        if config.items.is_empty() {
            return Err(BannerError::EmptyUp(config.rarity));
        }

        for &item in &config.items {
            let pooled = pool
                .iter()
                .any(|row| row.item_id == item && row.item_type.rarity() == config.rarity);
            if !pooled {
                return Err(BannerError::UpOutsidePool(item));
            }
        }
    }

    Ok(())
}

fn check_row(
    data: &ResourcePack,
    tables: &GachaTables,
    row: &GachaBannerRow,
) -> Result<(), BannerError> {
    if row.gacha_type == GachaType::Unknown {
        return Err(BannerError::UnknownType);
    }

    if (row.gacha_type == GachaType::Newbie) != row.newbie.is_some() {
        return Err(BannerError::NewbieCost);
    }

    if GachaConsts::from_consts(&data.item().const_values).is_none() {
        return Err(BannerError::NoConsts);
    }

    let rule = tables.prob_rules.get(row.prob_rule_id);
    let rule = rule.ok_or(BannerError::MissingRule(row.prob_rule_id))?;
    if rule.item_types.is_empty() {
        return Err(BannerError::NoRarity(rule.id));
    }

    let pool = tables.pools.get(row.pool_id);
    if let Some(unknown) = pool.iter().find(|pooled| !item_exists(data, pooled)) {
        return Err(BannerError::UnknownPoolItem(unknown.item_id));
    }

    let mut ids = BTreeSet::new();
    for &id in &row.rules {
        if !ids.insert(id) {
            return Err(BannerError::DuplicateGuarantee(id));
        }

        let guarantee = tables.rules.get(id);
        let guarantee = guarantee.ok_or(BannerError::MissingGuarantee(id))?;
        if !rule_drawable(guarantee, rule, pool) {
            return Err(BannerError::BadGuarantee(id));
        }
    }

    check_draws(rule, pool, &row.up)
}

fn first_report(row: u32) -> bool {
    let mut reported = REPORTED_UNSHIPPED
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    reported.insert(row)
}

fn check_prefabs(row: &GachaBannerRow, version: &str) -> Result<(), BannerError> {
    if version == "7.3"
        && (319..=324).contains(&row.id)
        && row.prefab_path == format!("GachaShowPanel_A{}", row.id)
        && row.preview_prefab_path == format!("UI_Tab_{}", row.prefab_path)
    {
        return Ok(());
    }
    let paths = [&row.prefab_path, &row.preview_prefab_path];
    match paths.into_iter().find(|path| !client_ships(path)) {
        Some(path) => Err(BannerError::PrefabNotInClient(path.clone())),
        None => Ok(()),
    }
}

/// Any shape but `GachaShowPanel_A<n>`, bare or under `UI_Tab_`, is taken as shipped.
fn client_ships(path: &str) -> bool {
    let panel = path.strip_prefix("UI_Tab_").unwrap_or(path);
    let number = panel.strip_prefix("GachaShowPanel_A");
    let number = number.and_then(|number| number.parse::<u32>().ok());

    number.is_none_or(|number| number < FIRST_PREFAB_NOT_IN_CLIENT)
}

/// The params `guarantee`'s kind reads are set, and its pull lands on a drawn item type.
fn rule_drawable(
    guarantee: &GuaranteeRule,
    rule: &GachaProbRuleRow,
    pool: &[GachaPoolRow],
) -> bool {
    let types = || rule.item_types.iter().map(|row| row.item_type);
    let drawn = |rarity: Rarity, children: &[GachaItemType]| {
        if children.is_empty() {
            return types().any(|item_type| item_type.rarity() == rarity);
        }
        let drawn_child = |child: &GachaItemType| types().any(|item_type| item_type == *child);
        children
            .iter()
            .all(|child| child.rarity() == rarity && drawn_child(child))
    };

    match guarantee.kind {
        GuaranteeKind::SpecifiedCount => guarantee
            .item
            .is_some_and(|item| pool.iter().any(|row| row.item_id == item)),
        GuaranteeKind::NCount => guarantee.rarity.is_some_and(|rarity| drawn(rarity, &[])),
        GuaranteeKind::NCountWithChilds => {
            let children = &guarantee.item_types;
            !children.is_empty()
                && guarantee
                    .rarity
                    .is_some_and(|rarity| drawn(rarity, children))
        }
        GuaranteeKind::LoopCount | GuaranteeKind::LoopCountWithChilds => {
            let with_childs = guarantee.kind == GuaranteeKind::LoopCountWithChilds;
            let weights = &guarantee.parent_type_weights;
            let shaped = weights.iter().all(|entry| {
                with_childs != entry.item_types.is_empty() && drawn(entry.rarity, &entry.item_types)
            });

            shaped && weights.iter().any(|entry| entry.weight > 0)
        }
    }
}

/// Groups the parent rows by rule at load.
///
/// A rule off 10000 is logged.
fn parents_by_rule(tables: &GachaTables, consts: &GachaConsts) -> BTreeMap<u32, Vec<ParentRow>> {
    let mut by_rule = BTreeMap::new();
    for rule in tables.prob_rules.iter() {
        let parents = parent_rows(&rule.item_types, consts);
        let sum: u32 = parents.iter().map(|parent| parent.base).sum();
        if sum != PROB_TOTAL {
            warn!(
                "gacha prob rule {} sums to {sum}, not {PROB_TOTAL}",
                rule.id
            );
        }
        by_rule.insert(rule.id, parents);
    }

    by_rule
}

fn item_exists(data: &ResourcePack, row: &GachaPoolRow) -> bool {
    let id = row.item_id;
    if row.item_type.is_avatar() {
        avatar_card(data, id).is_some()
    } else if row.item_type.is_weapon() {
        data.weapon().weapons.contains(id)
    } else {
        data.item().materials.contains(id)
    }
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{GachaProbRow, GachaRuleWeight, GuaranteeReset, ItemTables, Table};

    use super::*;
    use crate::testing::*;

    fn world() -> World {
        world_over(test_pack())
    }

    fn world_over(data: ResourcePack) -> World {
        let mut world = World::new();
        world.insert_resource(BannerSet::build(Arc::new(data)));
        world.insert_resource(BannerWindows::default());
        world.insert_resource(WallClock::new(NOW));
        world.init_resource::<PlayerIndex>();

        world
    }

    fn open(world: &World, now: UnixMillis, level: u32) -> Vec<(u32, u32)> {
        let holds = |cond: &BannerCond| match *cond {
            BannerCond::PlayerLevelAtLeast(at_least) => level >= at_least,
            BannerCond::QuestFinished(_) => false,
        };
        let set = world.resource::<BannerSet>();
        let windows = world.resource::<BannerWindows>();

        set.open_at(windows, now, &holds)
            .iter()
            .map(|banner| (banner.schedule_id, banner.row.id))
            .collect()
    }

    fn overrides(bin: BannerOverridesBin) -> Vec<u8> {
        let mut payload = Vec::new();
        bin.encode(&mut payload);

        payload
    }

    #[test]
    fn a_banner_with_an_up_item_outside_its_pool_is_dropped() {
        let mut world = world();

        apply_banner_windows(
            &mut world,
            1,
            [entry(SCHEDULE, BROKEN), entry(12, CHARACTER)],
        );

        assert_eq!(open(&world, NOW, 60), [(12, CHARACTER)]);
    }

    #[test]
    fn a_calendar_entry_can_replace_and_close_a_default_event() {
        let data = pack_with(|row| {
            if row.id == CHARACTER {
                row.default_schedule = Some(open_shen_resources::GachaSchedule {
                    id: SCHEDULE,
                    begin: (BEGIN.0 / 1000) as u32,
                    end: (END.0 / 1000) as u32,
                });
            }
        });
        let mut world = world_over(data);
        assert!(open(&world, UnixMillis(BEGIN.0 - 1), 60).is_empty());
        assert_eq!(open(&world, BEGIN, 60), [(SCHEDULE, CHARACTER)]);
        assert!(open(&world, END, 60).is_empty());

        let mut replacement = entry(SCHEDULE, WEAPON);
        apply_banner_windows(&mut world, 1, [replacement.clone()]);
        assert_eq!(open(&world, NOW, 60), [(SCHEDULE, WEAPON)]);

        replacement.end = NOW;
        apply_banner_windows(&mut world, 2, [replacement]);
        assert!(open(&world, NOW, 60).is_empty());
        apply_banner_windows(&mut world, 3, []);
        assert_eq!(open(&world, NOW, 60), [(SCHEDULE, CHARACTER)]);
    }

    #[test]
    #[ignore = "requires the 7.3.0 resource pack"]
    fn the_73_pack_opens_the_three_event_wishes_only_during_phase_one() {
        use open_shen_resources::{Area, ResourcesConfig};

        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let config = ResourcesConfig { path: root.join("7.3.0.zip") };
        let areas = [Area::Avatar, Area::Weapon, Area::Item, Area::Gacha];
        let data = ResourcePack::load(&config, &areas).unwrap();
        let world = world_over(data);
        let set = world.resource::<BannerSet>();
        let windows = world.resource::<BannerWindows>();
        let start = UnixMillis(1_797_390_000_000);
        let end = UnixMillis(1_799_143_200_000);
        let permanent = [(893, 22), (803, 16)];
        assert_eq!(open(&world, UnixMillis(start.0 - 1), 60), permanent);
        assert_eq!(open(&world, end, 60), permanent);
        let banners = set.open_at(windows, start, &|_| true);
        let expected: &[(u32, &[u32], &[u32])] = &[
            (319, &[4149], &[4148, 1074, 1043]),
            (320, &[4147], &[4148, 1074, 1043]),
            (321, &[15517, 12517], &[15437, 11405, 12405, 13407, 14403]),
        ];
        for &(id, five, four) in expected {
            let row = set.tables().banners.get(id).unwrap();
            check_row(&set.data, set.tables(), row).unwrap();
            let banner = banners.iter().find(|b| b.row.id == id).unwrap();
            assert_eq!(banner.entry.end, end);
            assert_eq!(
                banner.up_items(Rarity::S5),
                five.iter().copied().map(ItemId).collect::<Vec<_>>()
            );
            assert_eq!(
                banner.up_items(Rarity::S4),
                four.iter().copied().map(ItemId).collect::<Vec<_>>()
            );
            assert_eq!(
                row.preview_prefab_path,
                format!("UI_Tab_GachaShowPanel_A{id}")
            );
            let unique: BTreeSet<_> = banner.pool.iter().map(|item| item.item_id).collect();
            assert_eq!(unique.len(), banner.pool.len());
            assert!(!unique.contains(&ItemId(4150)));
        }
        let standard = banners.iter().find(|banner| banner.row.id == 22).unwrap();
        let cards: BTreeSet<_> = standard.pool.iter().map(|item| item.item_id.0).collect();
        for id in [1079, 4109, 4137, 4148] {
            assert!(cards.contains(&id));
        }
        for id in [4147, 4149, 12517, 15517, 15437] {
            assert!(!cards.contains(&id));
        }
        assert_eq!(banners.len(), 5);
        assert_eq!(open(&world, UnixMillis(end.0 - 1), 60).len(), 5);
    }

    #[test]
    fn prefabs_before_the_first_one_the_client_lacks_ship() {
        assert!(client_ships("GachaShowPanel_A308"));
        assert!(client_ships("UI_Tab_GachaShowPanel_A315"));
        assert!(!client_ships("GachaShowPanel_A316"));
        assert!(!client_ships("UI_Tab_GachaShowPanel_A318"));
        assert!(client_ships("GachaShowPanel_B001"));
        assert!(client_ships(""));
    }

    #[test]
    fn a_banner_whose_prefab_the_client_lacks_is_dropped() {
        let data = pack_with(|row| {
            if row.id == CHARACTER {
                row.prefab_path = "GachaShowPanel_A316".to_owned();
            }
            if row.id == WEAPON {
                row.preview_prefab_path = "UI_Tab_GachaShowPanel_A318".to_owned();
            }
        });

        let mut world = world_over(data);

        let entries = [
            entry(SCHEDULE, CHARACTER),
            entry(11, WEAPON),
            entry(12, SPECIAL),
        ];
        apply_banner_windows(&mut world, 1, entries);

        assert_eq!(open(&world, NOW, 60), [(12, SPECIAL)]);
    }

    #[test]
    fn an_entry_on_a_row_left_out_for_its_prefab_is_unshipped_not_missing() {
        let data = pack_with(|row| {
            if row.id == CHARACTER {
                row.prefab_path = "GachaShowPanel_A316".to_owned();
            }
        });

        let world = world_over(data);
        let set = world.resource::<BannerSet>();

        let unshipped = read_entry(set, entry(SCHEDULE, CHARACTER));
        let broken = read_entry(set, entry(11, BROKEN));
        let absent = read_entry(set, entry(12, 99));

        assert!(matches!(unshipped, Err(BannerError::Unshipped(CHARACTER))));
        assert!(matches!(broken, Err(BannerError::MissingRow(BROKEN))));
        assert!(matches!(absent, Err(BannerError::MissingRow(99))));
    }

    #[test]
    fn an_unshipped_row_is_reported_once_per_process() {
        let row = 4_000_000_001;

        assert!(first_report(row));
        assert!(!first_report(row));
    }

    #[test]
    fn a_banner_of_an_unknown_gacha_type_is_dropped() {
        let mut world = world();

        apply_banner_windows(&mut world, 1, [entry(SCHEDULE, UNKNOWN_TYPE)]);

        assert!(open(&world, NOW, 60).is_empty());
    }

    #[test]
    fn open_at_orders_banners_by_sort_id() {
        let mut world = world();

        let entries = [entry(7, STANDARD), entry(8, WEAPON), entry(9, CHARACTER)];
        apply_banner_windows(&mut world, 1, entries);

        let rows: Vec<u32> = open(&world, NOW, 60).iter().map(|open| open.1).collect();
        assert_eq!(rows, [CHARACTER, WEAPON, STANDARD]);
    }

    #[test]
    fn a_banner_is_open_only_inside_its_calendar_window() {
        let mut world = world();

        apply_banner_windows(&mut world, 1, [entry(SCHEDULE, CHARACTER)]);

        let before = UnixMillis(BEGIN.0 - 1);
        assert!(open(&world, before, 60).is_empty());
        assert_eq!(open(&world, BEGIN, 60), [(SCHEDULE, CHARACTER)]);
        assert!(open(&world, END, 60).is_empty());
    }

    #[test]
    fn a_permanent_banner_is_open_at_any_time_without_a_calendar_entry() {
        let world = world_over(permanent_pack());

        let permanent = [(NEWBIE_SCHEDULE, NEWBIE), (STANDARD_SCHEDULE, STANDARD)];
        assert_eq!(open(&world, UnixMillis(0), 1), permanent);
        assert_eq!(open(&world, UnixMillis(u64::MAX), 1), permanent);
    }

    #[test]
    fn a_rotating_banner_beside_permanent_ones_is_open_only_inside_its_window() {
        let mut world = world_over(permanent_pack());

        apply_banner_windows(&mut world, 1, [entry(SCHEDULE, CHARACTER)]);

        let permanent = [(NEWBIE_SCHEDULE, NEWBIE), (STANDARD_SCHEDULE, STANDARD)];
        let inside = [
            (SCHEDULE, CHARACTER),
            (NEWBIE_SCHEDULE, NEWBIE),
            (STANDARD_SCHEDULE, STANDARD),
        ];
        assert_eq!(open(&world, UnixMillis(BEGIN.0 - 1), 60), permanent);
        assert_eq!(open(&world, BEGIN, 60), inside);
        assert_eq!(open(&world, END, 60), permanent);
    }

    #[test]
    fn a_calendar_entry_on_a_permanent_schedule_id_replaces_its_default() {
        let mut world = world_over(permanent_pack());

        apply_banner_windows(&mut world, 1, [entry(STANDARD_SCHEDULE, STANDARD)]);

        let newbie_only = [(NEWBIE_SCHEDULE, NEWBIE)];
        let both = [(NEWBIE_SCHEDULE, NEWBIE), (STANDARD_SCHEDULE, STANDARD)];
        assert_eq!(open(&world, UnixMillis(BEGIN.0 - 1), 60), newbie_only);
        assert_eq!(open(&world, BEGIN, 60), both);
        assert_eq!(open(&world, END, 60), newbie_only);

        let set = world.resource::<BannerSet>();
        let windows = world.resource::<BannerWindows>();
        let standard = set.get(windows, STANDARD_SCHEDULE).unwrap();
        assert_eq!(standard.entry.end, END);
    }

    #[test]
    fn an_ended_entry_closes_a_permanent_banner_until_the_entry_is_removed() {
        let mut world = world_over(permanent_pack());
        let ended = RawBannerEntry {
            begin: UnixMillis(0),
            end: BEGIN,
            ..entry(NEWBIE_SCHEDULE, NEWBIE)
        };

        apply_banner_windows(&mut world, 1, [ended]);
        assert_eq!(open(&world, NOW, 60), [(STANDARD_SCHEDULE, STANDARD)]);

        apply_banner_windows(&mut world, 2, []);
        let both = [(NEWBIE_SCHEDULE, NEWBIE), (STANDARD_SCHEDULE, STANDARD)];
        assert_eq!(open(&world, NOW, 60), both);
    }

    #[test]
    fn an_entry_that_fails_its_checks_leaves_its_permanent_default_open() {
        let mut world = world_over(permanent_pack());

        apply_banner_windows(&mut world, 1, [entry(STANDARD_SCHEDULE, BROKEN)]);

        let both = [(NEWBIE_SCHEDULE, NEWBIE), (STANDARD_SCHEDULE, STANDARD)];
        assert_eq!(open(&world, NOW, 60), both);
        let set = world.resource::<BannerSet>();
        let windows = world.resource::<BannerWindows>();
        let standard = set.get(windows, STANDARD_SCHEDULE).unwrap();
        assert_eq!(standard.entry.end, PERMANENT_END);
    }

    #[test]
    fn an_ended_entry_closes_its_permanent_schedule_without_the_row_checks() {
        let mut world = world_over(permanent_pack());
        let ended = RawBannerEntry {
            begin: UnixMillis(0),
            end: BEGIN,
            ..entry(NEWBIE_SCHEDULE, BROKEN)
        };

        apply_banner_windows(&mut world, 1, [ended]);

        assert_eq!(open(&world, NOW, 60), [(STANDARD_SCHEDULE, STANDARD)]);
    }

    #[test]
    fn an_entry_on_a_permanent_schedule_id_keeps_the_row_s_sort_id() {
        let mut world = world_over(permanent_pack());

        let entries = [entry(NEWBIE_SCHEDULE, NEWBIE), entry(12, WEAPON)];
        apply_banner_windows(&mut world, 1, entries);

        let set = world.resource::<BannerSet>();
        let windows = world.resource::<BannerWindows>();
        let newbie = set.get(windows, NEWBIE_SCHEDULE).unwrap();
        assert_eq!(newbie.sort_id, newbie.row.sort_id);
        assert_eq!(
            open(&world, NOW, 60),
            [
                (NEWBIE_SCHEDULE, NEWBIE),
                (12, WEAPON),
                (STANDARD_SCHEDULE, STANDARD)
            ]
        );
    }

    #[test]
    fn a_second_permanent_row_on_a_taken_schedule_id_stays_closed() {
        let data = pack_with(|row| {
            make_permanent(row);
            if row.id == WEAPON {
                row.permanent_schedule_id = Some(NEWBIE_SCHEDULE);
            }
        });

        let world = world_over(data);

        let open = open(&world, NOW, 60);
        assert_eq!(
            open,
            [(NEWBIE_SCHEDULE, NEWBIE), (STANDARD_SCHEDULE, STANDARD)]
        );
    }

    #[test]
    fn an_older_window_revision_is_ignored() {
        let mut world = world();
        apply_banner_windows(&mut world, 5, [entry(SCHEDULE, CHARACTER)]);

        apply_banner_windows(&mut world, 4, []);

        assert_eq!(open(&world, NOW, 60), [(SCHEDULE, CHARACTER)]);
        apply_banner_windows(&mut world, 6, []);
        assert!(open(&world, NOW, 60).is_empty());
    }

    #[test]
    fn two_entries_of_one_row_are_two_banners() {
        let mut world = world();

        apply_banner_windows(&mut world, 1, [entry(11, CHARACTER), entry(12, CHARACTER)]);

        assert_eq!(open(&world, NOW, 60), [(11, CHARACTER), (12, CHARACTER)]);
    }

    #[test]
    fn a_banner_with_a_level_condition_is_hidden_below_that_level() {
        let mut world = world();
        let gated = RawBannerEntry {
            conditions: vec![(COND_PLAYER_LEVEL_GREAT_EQUAL, vec![20])],
            ..entry(SCHEDULE, CHARACTER)
        };

        apply_banner_windows(&mut world, 1, [gated]);

        assert!(open(&world, NOW, 19).is_empty());
        assert_eq!(open(&world, NOW, 20), [(SCHEDULE, CHARACTER)]);
    }

    #[test]
    fn an_entry_with_an_unknown_condition_kind_is_skipped() {
        let mut world = world();
        let unknown = RawBannerEntry {
            conditions: vec![(3, vec![20])],
            ..entry(SCHEDULE, CHARACTER)
        };

        let wrong_count = RawBannerEntry {
            conditions: vec![(COND_QUEST_FINISH, vec![1, 2])],
            ..entry(12, CHARACTER)
        };

        apply_banner_windows(&mut world, 1, [unknown, wrong_count, entry(13, WEAPON)]);

        assert_eq!(open(&world, NOW, 60), [(13, WEAPON)]);
    }

    #[test]
    fn an_override_up_item_outside_the_pool_skips_the_entry() {
        let mut world = world();
        let outside = RawBannerEntry {
            payload: overrides(BannerOverridesBin {
                up5_items: vec![WEAPON_UP[0].0],
                ..BannerOverridesBin::default()
            }),
            ..entry(SCHEDULE, CHARACTER)
        };

        apply_banner_windows(&mut world, 1, [outside]);

        assert!(open(&world, NOW, 60).is_empty());
    }

    #[test]
    fn overrides_replace_only_the_fields_they_set() {
        let mut world = world();
        let rerun = RawBannerEntry {
            payload: overrides(BannerOverridesBin {
                up5_items: vec![STANDARD_FIVE.0],
                sort_id: 5,
                ..BannerOverridesBin::default()
            }),
            ..entry(SCHEDULE, CHARACTER)
        };

        apply_banner_windows(&mut world, 1, [rerun]);

        let set = world.resource::<BannerSet>();
        let banner = set
            .get(world.resource::<BannerWindows>(), SCHEDULE)
            .unwrap();
        assert_eq!(banner.up_items(Rarity::S5), [STANDARD_FIVE]);
        assert_eq!(banner.up_items(Rarity::S4), [FOUR_UP]);
        assert_eq!(banner.display_up5, [STANDARD_FIVE]);
        assert_eq!(banner.sort_id, 5);
    }

    #[test]
    fn an_up4_override_without_a_display_override_shows_as_display_up4() {
        let mut world = world();
        let rerun = RawBannerEntry {
            payload: overrides(BannerOverridesBin {
                up4_items: vec![FOUR.0],
                ..BannerOverridesBin::default()
            }),
            ..entry(SCHEDULE, CHARACTER)
        };

        apply_banner_windows(&mut world, 1, [rerun]);

        let set = world.resource::<BannerSet>();
        let windows = world.resource::<BannerWindows>();
        let banner = set.get(windows, SCHEDULE).unwrap();
        assert_eq!(banner.display_up4, [FOUR]);
    }

    fn retitled(row: &mut GachaBannerRow) {
        if row.id == CHARACTER {
            row.title_textmap = "UI_GACHA_RETITLED".to_owned();
        }
    }

    fn untyped(row: &mut GachaBannerRow) {
        if row.id == CHARACTER {
            row.gacha_type = GachaType::Unknown;
        }
    }

    #[test]
    fn a_reload_keeps_the_open_windows_and_overrides_and_picks_up_a_changed_row() {
        let mut world = world();
        let rerun = RawBannerEntry {
            payload: overrides(BannerOverridesBin {
                up4_items: vec![FOUR.0],
                sort_id: 5,
                ..BannerOverridesBin::default()
            }),
            ..entry(SCHEDULE, CHARACTER)
        };

        apply_banner_windows(&mut world, 3, [rerun, entry(12, STANDARD)]);

        let reloaded = reload_banners(&mut world, Arc::new(tables_with(retitled)));

        assert!(reloaded);
        assert_eq!(
            open(&world, NOW, 60),
            [(SCHEDULE, CHARACTER), (12, STANDARD)]
        );
        let set = world.resource::<BannerSet>();
        let windows = world.resource::<BannerWindows>();
        let banner = set.get(windows, SCHEDULE).unwrap();
        assert_eq!(banner.row.title_textmap, "UI_GACHA_RETITLED");
        assert_eq!(banner.up_items(Rarity::S4), [FOUR]);
        assert_eq!(banner.sort_id, 5);
        assert_eq!(windows.revision, 3);
    }

    #[test]
    fn a_reload_closes_an_entry_whose_row_the_new_tables_drop() {
        let mut world = world();
        apply_banner_windows(
            &mut world,
            1,
            [entry(SCHEDULE, CHARACTER), entry(12, STANDARD)],
        );

        reload_banners(&mut world, Arc::new(tables_with(untyped)));

        assert_eq!(open(&world, NOW, 60), [(12, STANDARD)]);
    }

    #[test]
    fn a_reload_opens_an_entry_the_old_rows_refused() {
        let mut world = world_over(pack_with(untyped));
        apply_banner_windows(&mut world, 1, [entry(SCHEDULE, CHARACTER)]);
        assert!(open(&world, NOW, 60).is_empty());

        reload_banners(&mut world, Arc::new(tables_with(|_| {})));

        assert_eq!(open(&world, NOW, 60), [(SCHEDULE, CHARACTER)]);
    }

    #[test]
    fn a_reload_of_the_tables_already_held_changes_nothing() {
        let mut world = world();
        let tables = Arc::new(tables_with(retitled));

        assert!(reload_banners(&mut world, tables.clone()));
        assert!(!reload_banners(&mut world, tables));
    }

    #[test]
    fn a_reload_check_counts_the_rows_of_tables_that_all_pass() {
        let mut tables = tables_with(|_| {});
        let refused = [BROKEN, UNKNOWN_TYPE];
        let sound = tables
            .banners
            .iter()
            .filter(|row| !refused.contains(&row.id));
        tables.banners = Table::from_rows("banners", sound.cloned().collect()).unwrap();

        let checked = check_reload(&test_pack(), &tables);

        assert_eq!(checked.unwrap(), tables.banners.len());
    }

    #[test]
    fn reload_refuses_invalid_or_conflicting_default_schedules() {
        use open_shen_resources::GachaSchedule;

        for (id, begin, end) in [
            (0, 1, 2),
            (SCHEDULE, 2, 2),
            (SCHEDULE, 3, 2),
            (NEWBIE_SCHEDULE, 1, 2),
        ] {
            let tables = tables_with(|row| {
                make_permanent(row);
                if row.id == CHARACTER {
                    row.default_schedule = Some(GachaSchedule { id, begin, end });
                }
            });
            let Err(ReloadError::BadRows(rows)) = check_reload(&test_pack(), &tables) else {
                panic!("expected refused rows");
            };
            assert!(rows.iter().any(|(banner, error)| *banner == CHARACTER
                && matches!(error, BannerError::InvalidSchedule(value) if *value == id)));
        }
    }

    #[test]
    fn a_reload_check_refuses_naming_each_failing_row() {
        let checked = check_reload(&test_pack(), &tables_with(|_| {}));

        let error = checked.unwrap_err();
        assert_eq!(
            error.to_string(),
            "banner rows refused: 9001 (up item 11501 is not a pool item of the up rarity), \
             9002 (its gacha type has no 3.4 code)"
        );
    }

    #[test]
    fn a_reload_check_refuses_an_empty_banner_schedule() {
        let checked = check_reload(&test_pack(), &GachaTables::default());

        assert!(matches!(checked, Err(ReloadError::NoBanners)));
    }

    #[test]
    fn a_world_without_gacha_ignores_a_reload() {
        let mut world = World::new();

        assert!(!reload_banners(&mut world, Arc::new(tables_with(|_| {}))));
    }

    /// Every pull a five-star avatar.
    fn five_star_rule() -> GachaProbRuleRow {
        GachaProbRuleRow {
            id: 1,
            item_types: vec![GachaProbRow {
                item_type: GachaItemType::AvatarS5,
                priority: 1,
                base: PROB_TOTAL,
                guaranteed: false,
                start: 0,
                inc: 0,
            }],
            radiance: None,
        }
    }

    fn pooled(item: ItemId, weight: u32) -> GachaPoolRow {
        GachaPoolRow {
            pool_id: 1,
            item_id: item,
            item_type: GachaItemType::AvatarS5,
            weight,
            flash_card_prob: 0,
        }
    }

    fn up5(items: &[ItemId]) -> Vec<UpConfig> {
        vec![UpConfig {
            rarity: Rarity::S5,
            prob: 500,
            items: items.to_vec(),
        }]
    }

    fn guarantee(kind: GuaranteeKind) -> GuaranteeRule {
        GuaranteeRule {
            id: 3,
            priority: 3,
            kind,
            times: 10,
            item: None,
            rarity: None,
            item_types: Vec::new(),
            parent_type_weights: Vec::new(),
            reset: GuaranteeReset::Never,
        }
    }

    fn weight(rarity: Rarity, item_types: &[GachaItemType]) -> GachaRuleWeight {
        GachaRuleWeight { rarity, weight: 1, item_types: item_types.to_vec() }
    }

    #[test]
    fn draws_need_a_filled_up_list() {
        let rule = five_star_rule();
        let pool = [pooled(PROMO, 1), pooled(STANDARD_FIVE, 1)];

        let checked = check_draws(&rule, &pool, &up5(&[]));

        assert!(matches!(checked, Err(BannerError::EmptyUp(Rarity::S5))));
    }

    #[test]
    fn draws_need_a_weighted_item_outside_the_up_lists_for_each_item_type() {
        let rule = five_star_rule();
        let all_up = [pooled(PROMO, 1)];
        let unweighted = [pooled(PROMO, 1), pooled(STANDARD_FIVE, 0)];

        let none = check_draws(&rule, &all_up, &up5(&[PROMO]));
        let zero = check_draws(&rule, &unweighted, &up5(&[PROMO]));

        let avatar = GachaItemType::AvatarS5;
        assert!(
            matches!(none, Err(BannerError::NothingBesideUp(item_type)) if item_type == avatar)
        );
        assert!(matches!(zero, Err(BannerError::ZeroWeight(item_type)) if item_type == avatar));
    }

    #[test]
    fn draws_need_each_item_type_weight_sum_to_fit_u32() {
        let rule = five_star_rule();
        let pool = [pooled(PROMO, u32::MAX), pooled(STANDARD_FIVE, 1)];

        let checked = check_draws(&rule, &pool, &[]);

        assert!(matches!(checked, Err(BannerError::WeightsPastLimit(_))));
    }

    #[test]
    fn a_banner_listing_one_guarantee_rule_id_twice_is_refused() {
        let data = test_pack();
        let mut row = data.gacha().banners.get(CHARACTER).unwrap().clone();
        row.rules = vec![FIVE_STAR_RULE, FIVE_STAR_RULE];

        let checked = check_row(&data, data.gacha(), &row);

        assert!(matches!(
            checked,
            Err(BannerError::DuplicateGuarantee(FIVE_STAR_RULE))
        ));
    }

    #[test]
    fn a_banner_naming_a_missing_guarantee_rule_is_refused() {
        let data = test_pack();
        let mut row = data.gacha().banners.get(CHARACTER).unwrap().clone();
        row.rules = vec![99];

        let checked = check_row(&data, data.gacha(), &row);

        assert!(matches!(checked, Err(BannerError::MissingGuarantee(99))));
    }

    #[test]
    fn only_the_beginner_row_carries_the_newbie_costs() {
        let data = test_pack();
        let mut newbie = data.gacha().banners.get(NEWBIE).unwrap().clone();
        let mut character = data.gacha().banners.get(CHARACTER).unwrap().clone();
        character.newbie = newbie.newbie;
        newbie.newbie = None;

        let without = check_row(&data, data.gacha(), &newbie);
        let with = check_row(&data, data.gacha(), &character);

        assert!(matches!(without, Err(BannerError::NewbieCost)));
        assert!(matches!(with, Err(BannerError::NewbieCost)));
    }

    #[test]
    fn no_banner_loads_without_the_gacha_constants() {
        let mut data = test_pack();
        data.set_item(ItemTables::default());

        let world = world_over(data);

        assert!(world.resource::<BannerSet>().valid.is_empty());
    }

    #[test]
    fn a_guarantee_rule_needs_the_param_its_kind_reads() {
        let rule = five_star_rule();
        let pool = [pooled(PROMO, 1)];
        let mut specified = guarantee(GuaranteeKind::SpecifiedCount);
        let n_count = guarantee(GuaranteeKind::NCount);
        let n_childs = GuaranteeRule {
            rarity: Some(Rarity::S5),
            ..guarantee(GuaranteeKind::NCountWithChilds)
        };

        let looped = guarantee(GuaranteeKind::LoopCount);

        let unset = [&specified, &n_count, &n_childs, &looped];
        assert!(unset.iter().all(|bare| !rule_drawable(bare, &rule, &pool)));
        specified.item = Some(PROMO);
        assert!(rule_drawable(&specified, &rule, &pool));
    }

    #[test]
    fn a_guarantee_rule_must_land_on_an_item_type_its_prob_rule_draws() {
        let rule = five_star_rule();
        let pool = [pooled(PROMO, 1)];
        let four = GuaranteeRule {
            rarity: Some(Rarity::S4),
            ..guarantee(GuaranteeKind::NCount)
        };

        let weapon = GuaranteeRule {
            parent_type_weights: vec![weight(Rarity::S5, &[GachaItemType::WeaponS5])],
            ..guarantee(GuaranteeKind::LoopCountWithChilds)
        };

        let avatar = GuaranteeRule {
            parent_type_weights: vec![weight(Rarity::S5, &[GachaItemType::AvatarS5])],
            ..guarantee(GuaranteeKind::LoopCountWithChilds)
        };

        let childless = GuaranteeRule {
            parent_type_weights: vec![weight(Rarity::S5, &[])],
            ..guarantee(GuaranteeKind::LoopCountWithChilds)
        };

        assert!(!rule_drawable(&four, &rule, &pool));
        assert!(!rule_drawable(&weapon, &rule, &pool));
        assert!(!rule_drawable(&childless, &rule, &pool));
        assert!(rule_drawable(&avatar, &rule, &pool));
    }

    #[test]
    fn a_banner_rolls_with_the_rules_the_record_counts_by_priority() {
        let world = world_over(test_pack());
        let set = world.resource::<BannerSet>();

        let rules = set.rules_of([SPECIAL_RULE, 99, FIVE_STAR_RULE]);

        let ids: Vec<u32> = rules.iter().map(|rule| rule.id).collect();
        assert_eq!(ids, [FIVE_STAR_RULE, SPECIAL_RULE]);
    }

    #[test]
    fn condition_codes_match_the_3_4_new_activity_cond_type() {
        assert_eq!(
            BannerCond::read(14, &[30]),
            Some(BannerCond::PlayerLevelAtLeast(30))
        );
        assert_eq!(
            BannerCond::read(4, &[35104]),
            Some(BannerCond::QuestFinished(QuestId(35104)))
        );
    }
}
