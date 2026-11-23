//! Banner definitions from the overlay, permanent or run by operator `GachaBanner` entries.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use open_shen_ecs::prelude::*;
use open_shen_protobuf::{DecodeError, Message};
use open_shen_resources::{GachaBannerRow, GachaPoolRow, GachaProbRuleRow, ResourcePack};
use open_shen_types::{ItemId, QuestId, UnixMillis};
use tracing::{debug, warn};

use crate::card::avatar_card;
use crate::proto::BannerOverridesBin;
use crate::roll::{PROB_TOTAL, RollTables, UpConfig};
use crate::types::{GachaItemType, GachaType, Rarity};

/// 3.4 `NEW_ACTIVITY_COND_QUEST_FINISH`, the code activity entries use too.
const COND_QUEST_FINISH: u32 = 4;
/// 3.4 `NEW_ACTIVITY_COND_PLAYER_LEVEL_GREAT_EQUAL`.
const COND_PLAYER_LEVEL_GREAT_EQUAL: u32 = 14;
/// Grasscutter's end time for its permanent banners, 2031-01-01 UTC.
const PERMANENT_END: UnixMillis = UnixMillis(1_924_992_000_000);

/// One open banner: a calendar or permanent entry over its validated row, overrides applied.
pub struct Banner<'a> {
    /// The entry's id, the `gacha_schedule_id` on the wire.
    pub schedule_id: u32,
    pub entry: &'a BannerEntry,
    pub row: &'a GachaBannerRow,
    pub rule: &'a GachaProbRuleRow,
    pub pool: &'a [GachaPoolRow],
    pub up: Vec<UpConfig>,
    pub display_up4: &'a [ItemId],
    pub display_up5: &'a [ItemId],
    pub sort_id: u32,
}

impl Banner<'_> {
    pub fn gacha_type(&self) -> GachaType {
        self.row.gacha_type
    }

    pub fn tables(&self) -> RollTables<'_> {
        RollTables {
            rarities: &self.rule.rarities,
            item_types: &self.rule.item_types,
            pool: self.pool,
            up: &self.up,
            guarantees: &self.row.guarantees,
            wish_max: self.row.wish_max_progress,
            radiance: self.rule.radiance.as_ref(),
        }
    }

    /// The up items of `rarity` after overrides; empty when the banner has none.
    pub fn up_items(&self, rarity: Rarity) -> &[ItemId] {
        self.up
            .iter()
            .find(|config| config.rarity == rarity)
            .map_or(&[], |config| &config.items)
    }
}

/// The overlay's banner rows that passed validation; one per world.
#[derive(Resource, Clone)]
pub struct BannerSet {
    data: Arc<ResourcePack>,
    valid: BTreeSet<u32>,
    /// By schedule id; an operator entry on the same id replaces the default, window and all.
    permanent: BTreeMap<u32, BannerEntry>,
}

impl BannerSet {
    /// Each row that fails validation is dropped with `warn!`.
    pub fn build(data: Arc<ResourcePack>) -> Self {
        let valid: BTreeSet<u32> = data
            .gacha()
            .banners
            .iter()
            .filter(|row| match check_row(&data, row) {
                Ok(()) => true,
                Err(error) => {
                    warn!("gacha banner {} dropped: {error}", row.id);
                    false
                }
            })
            .map(|row| row.id)
            .collect();
        let permanent = permanent_entries(&data, &valid);
        Self {
            data,
            valid,
            permanent,
        }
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
            .filter(|(schedule_id, _)| !windows.by_schedule.contains_key(*schedule_id));
        let mut open: Vec<Banner> = defaults
            .chain(windowed)
            .filter_map(|(&schedule_id, entry)| self.banner(schedule_id, entry))
            .collect();
        open.sort_by_key(|banner| (banner.sort_id, banner.schedule_id));
        open
    }

    pub fn get<'a>(&'a self, windows: &'a BannerWindows, schedule_id: u32) -> Option<Banner<'a>> {
        let entry = windows.by_schedule.get(&schedule_id);
        let entry = entry.or_else(|| self.permanent.get(&schedule_id))?;
        self.banner(schedule_id, entry)
    }

    fn banner<'a>(&'a self, schedule_id: u32, entry: &'a BannerEntry) -> Option<Banner<'a>> {
        if !self.valid.contains(&entry.banner) {
            return None;
        }
        let tables = self.data.gacha();
        let row = tables.banners.get(entry.banner)?;
        let rule = tables.prob_rules.get(row.prob_rule_id)?;
        let overrides = &entry.overrides;
        let up = with_overrides(&row.up, overrides).ok()?;
        let or_row = |set: &'a [ItemId], row: &'a [ItemId]| if set.is_empty() { row } else { set };

        Some(Banner {
            schedule_id,
            entry,
            row,
            rule,
            pool: tables.pools.get(row.pool_id),
            up,
            display_up4: or_row(&overrides.display_up4, &row.display_up4),
            display_up5: or_row(&overrides.display_up5, &row.display_up5),
            sort_id: if overrides.sort_id == 0 {
                row.sort_id
            } else {
                overrides.sort_id
            },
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
    /// Every one must hold; empty is everyone.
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

/// From `BannerOverridesBin`; an empty list or 0 keeps the row's value.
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

/// The calendar's `GachaBanner` entries, by banner schedule id; one copy per world.
#[derive(Resource, Clone, Debug, Default)]
pub struct BannerWindows {
    revision: u64,
    by_schedule: BTreeMap<u32, BannerEntry>,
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
    #[error("its gacha type has no 3.4 code")]
    UnknownType,
    #[error("prob rule {0} does not exist")]
    MissingRule(u32),
    #[error("prob rule {0} has no rarity row")]
    NoRarity(u32),
    #[error("prob rule {rule}'s rarity rows sum to {sum}, past 10000")]
    RaritiesPastTotal { rule: u32, sum: u64 },
    #[error("pool item {0} is not in the item tables")]
    UnknownPoolItem(ItemId),
    #[error("up item {0} is not a pool item of the up rarity")]
    UpOutsidePool(ItemId),
    #[error("the {0:?} up list is empty")]
    EmptyUp(Rarity),
    #[error("no pool item of {0:?} is outside the up list")]
    NothingBesideUp(Rarity),
    #[error("every pool item of {0:?} outside the up list weighs 0")]
    ZeroWeight(GachaItemType),
    #[error("the pool weights of {0:?} sum past u32")]
    WeightsPastLimit(GachaItemType),
    #[error("guarantee rule id {0} is listed twice")]
    DuplicateGuarantee(u32),
    #[error("guarantee rule id {0} names a rarity its prob rule does not draw")]
    UndrawnGuarantee(u32),
    #[error("the row has no {0:?} up list to override")]
    NoUpToOverride(Rarity),
    #[error("banner row {0} does not exist or was dropped")]
    MissingRow(u32),
    #[error("condition kind {kind} with params {params:?} is not a level or quest condition")]
    Condition { kind: u32, params: Vec<u32> },
    #[error("payload: {0}")]
    Payload(#[from] DecodeError),
}

/// Replaces the copy unless `revision` is older; each unusable entry is skipped with `warn!`.
pub fn apply_banner_windows(
    world: &mut World,
    revision: u64,
    entries: impl IntoIterator<Item = RawBannerEntry>,
) {
    let current = world.resource::<BannerWindows>().revision;
    if revision < current {
        return debug!("banner windows revision {revision} dropped, {current} is newer");
    }

    let set = world.resource::<BannerSet>();
    let mut by_schedule = BTreeMap::new();
    for raw in entries {
        let id = raw.id;
        match read_entry(set, raw) {
            Ok(entry) => {
                by_schedule.insert(id, entry);
            }
            Err(error) => warn!("gacha banner entry {id} skipped: {error}"),
        }
    }

    *world.resource_mut::<BannerWindows>() = BannerWindows {
        revision,
        by_schedule,
    };
}

fn read_entry(set: &BannerSet, raw: RawBannerEntry) -> Result<BannerEntry, BannerError> {
    let tables = set.data.gacha();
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

/// One entry per permanent schedule id; a later row on a taken id is left out with `warn!`.
fn permanent_entries(data: &ResourcePack, valid: &BTreeSet<u32>) -> BTreeMap<u32, BannerEntry> {
    let mut permanent: BTreeMap<u32, BannerEntry> = BTreeMap::new();
    for row in data.gacha().banners.iter() {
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

/// Every rarity of `rule` can finish a pull, so a loaded banner never fails a wish at random.
fn check_draws(
    rule: &GachaProbRuleRow,
    pool: &[GachaPoolRow],
    up: &[UpConfig],
) -> Result<(), BannerError> {
    check_up(pool, up)?;
    for rarity in rule.rarities.iter().map(|row| row.key) {
        let up_items = up.iter().find(|config| config.rarity == rarity);
        let up_items = up_items.map_or(&[][..], |config| &config.items);
        let mut drawable = false;
        for item_type in rule.item_types.iter().map(|row| row.key) {
            if item_type.rarity() != rarity {
                continue;
            }
            let rest = pool
                .iter()
                .filter(|row| row.item_type == item_type && !up_items.contains(&row.item_id));
            let (count, weight) = rest.fold((0, 0), |(count, weight), row| {
                (count + 1, weight + u64::from(row.weight))
            });
            if weight > u64::from(u32::MAX) {
                return Err(BannerError::WeightsPastLimit(item_type));
            }
            if count > 0 && weight == 0 {
                return Err(BannerError::ZeroWeight(item_type));
            }
            drawable |= count > 0;
        }
        if !drawable {
            return Err(BannerError::NothingBesideUp(rarity));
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

fn check_row(data: &ResourcePack, row: &GachaBannerRow) -> Result<(), BannerError> {
    if row.gacha_type == GachaType::Unknown {
        return Err(BannerError::UnknownType);
    }
    let tables = data.gacha();
    let rule = tables.prob_rules.get(row.prob_rule_id);
    let rule = rule.ok_or(BannerError::MissingRule(row.prob_rule_id))?;
    let Some((_, before_last)) = rule.rarities.split_last() else {
        return Err(BannerError::NoRarity(rule.id));
    };
    let sum: u64 = before_last.iter().map(|row| u64::from(row.base)).sum();
    if sum > u64::from(PROB_TOTAL) {
        return Err(BannerError::RaritiesPastTotal { rule: rule.id, sum });
    }

    let mut ids = BTreeSet::new();
    if let Some(twice) = row.guarantees.iter().find(|rule| !ids.insert(rule.id)) {
        return Err(BannerError::DuplicateGuarantee(twice.id));
    }
    let drawn = |rarity| rule.rarities.iter().any(|at| at.key == rarity);
    if let Some(undrawn) = row
        .guarantees
        .iter()
        .find(|guarantee| !drawn(guarantee.rarity))
    {
        return Err(BannerError::UndrawnGuarantee(undrawn.id));
    }

    let pool = tables.pools.get(row.pool_id);
    if let Some(unknown) = pool.iter().find(|pooled| !item_exists(data, pooled)) {
        return Err(BannerError::UnknownPoolItem(unknown.item_id));
    }
    check_draws(rule, pool, &row.up)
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
    use open_shen_resources::{GachaProbRow, GuaranteeKind, GuaranteeReset};

    use super::*;
    use crate::roll::GuaranteeRule;
    use crate::testing::*;

    fn world() -> World {
        world_over(test_pack())
    }

    fn world_over(data: ResourcePack) -> World {
        let mut world = World::new();
        world.insert_resource(BannerSet::build(Arc::new(data)));
        world.insert_resource(BannerWindows::default());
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
        assert_eq!(banner.display_up5, [PROMO]);
        assert_eq!(banner.sort_id, 5);
    }

    fn always<T>(key: T) -> GachaProbRow<T> {
        GachaProbRow {
            key,
            base: 10_000,
            start: 0,
            inc: 0,
        }
    }

    /// Every pull a five-star avatar.
    fn five_star_rule() -> GachaProbRuleRow {
        GachaProbRuleRow {
            id: 1,
            rarities: vec![always(Rarity::S5)],
            item_types: vec![always(GachaItemType::AvatarS5)],
            radiance: None,
        }
    }

    fn pooled(item: ItemId, weight: u32) -> GachaPoolRow {
        GachaPoolRow {
            pool_id: 1,
            item_id: item,
            item_type: GachaItemType::AvatarS5,
            weight,
        }
    }

    fn up5(items: &[ItemId]) -> Vec<UpConfig> {
        vec![UpConfig {
            rarity: Rarity::S5,
            prob: 5000,
            items: items.to_vec(),
        }]
    }

    #[test]
    fn draws_need_a_filled_up_list() {
        let rule = five_star_rule();
        let pool = [pooled(PROMO, 1), pooled(STANDARD_FIVE, 1)];

        let checked = check_draws(&rule, &pool, &up5(&[]));

        assert!(matches!(checked, Err(BannerError::EmptyUp(Rarity::S5))));
    }

    #[test]
    fn draws_need_a_weighted_item_outside_the_up_list_for_each_rarity() {
        let rule = five_star_rule();
        let all_up = [pooled(PROMO, 1)];
        let unweighted = [pooled(PROMO, 1), pooled(STANDARD_FIVE, 0)];

        let none = check_draws(&rule, &all_up, &up5(&[PROMO]));
        let zero = check_draws(&rule, &unweighted, &up5(&[PROMO]));

        assert!(matches!(
            none,
            Err(BannerError::NothingBesideUp(Rarity::S5))
        ));
        let zero_type = GachaItemType::AvatarS5;
        assert!(matches!(zero, Err(BannerError::ZeroWeight(item_type)) if item_type == zero_type));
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
        let rule = GuaranteeRule {
            id: 3,
            kind: GuaranteeKind::NCount,
            count: 10,
            rarity: Rarity::S4,
            reset: GuaranteeReset::Never,
        };
        row.guarantees = vec![rule, rule];

        let checked = check_row(&data, &row);

        assert!(matches!(checked, Err(BannerError::DuplicateGuarantee(3))));
    }

    #[test]
    fn a_guarantee_on_a_rarity_its_prob_rule_never_draws_is_refused() {
        let data = test_pack();
        let mut row = data.gacha().banners.get(SURE_PROMO).unwrap().clone();
        row.guarantees = vec![GuaranteeRule {
            id: 3,
            kind: GuaranteeKind::NCount,
            count: 10,
            rarity: Rarity::S4,
            reset: GuaranteeReset::Never,
        }];

        let checked = check_row(&data, &row);

        assert!(matches!(checked, Err(BannerError::UndrawnGuarantee(3))));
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
