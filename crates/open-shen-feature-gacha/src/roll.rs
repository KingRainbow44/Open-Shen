//! One pull as a pure function of the tables, the pity and a scripted or real random source.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

use open_shen_resources::{
    ConstValues, GachaPoolRow, GachaProbRow, GachaRadianceRow, GachaRuleRow, GachaUpRow,
    GachaWishRow, GuaranteeKind,
};
use open_shen_types::ItemId;

use crate::types::{GachaItemType, Rarity};

pub type ProbRow = GachaProbRow;
pub type UpConfig = GachaUpRow;
pub type GuaranteeRule = GachaRuleRow;
pub type RadianceRule = GachaRadianceRow;
pub type WishConfig = GachaWishRow;

/// Rarity and item type weights are ten-thousandths.
pub const PROB_TOTAL: u32 = 10_000;
/// Official draws the up chance as `rand(0, 999)`.
pub const UP_TOTAL: u32 = 1000;
const FLASH_TOTAL: u32 = 100;
/// Past this many lost ups in a row the up chance is long capped; keeps `powi` finite.
const MAX_UP_EXPONENT: u32 = 64;

const START_COEF: &str = "CONST_VALUE_GACHA_GUARANTEE_START_COEFFICIENT";
const INC_COEF: &str = "CONST_VALUE_GACHA_GUARANTEE_INCREASE_COEFFICIENT";
const DYNAMIC_UP_BASE: &str = "CONST_VALUE_GACHA_DYNAMIC_UP_BASE";

/// The client constants official derives rarity pity and the up chance from (7.2: 0.44, 10, 3).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GachaConsts {
    pub start_coef: f32,
    pub inc_coef: f32,
    pub dynamic_up_base: f32,
}

impl GachaConsts {
    /// `None` when the pack lacks one of the three; no banner can roll then.
    pub fn from_consts(values: &ConstValues) -> Option<Self> {
        let read = |name| values.get(name)?.first()?.parse().ok();
        Some(Self {
            start_coef: read(START_COEF)?,
            inc_coef: read(INC_COEF)?,
            dynamic_up_base: read(DYNAMIC_UP_BASE)?,
        })
    }
}

/// Official `GachaParentProbRuleConfig`: summed from the item type rows of one rarity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParentRow {
    pub rarity: Rarity,
    pub priority: u32,
    pub base: u32,
    pub guaranteed: bool,
    pub start: u32,
    pub inc: u32,
}

/// Official `rewriteGachaProbRuleConfig`, in walk order: lowest summed priority first.
pub fn parent_rows(item_types: &[ProbRow], consts: &GachaConsts) -> Vec<ParentRow> {
    let mut parents: Vec<ParentRow> = Vec::new();
    for row in item_types {
        let rarity = row.item_type.rarity();
        match parents.iter_mut().find(|parent| parent.rarity == rarity) {
            Some(parent) => {
                parent.priority += row.priority;
                parent.base += row.base;
                parent.guaranteed |= row.guaranteed;
            }
            None => parents.push(ParentRow {
                rarity,
                priority: row.priority,
                base: row.base,
                guaranteed: row.guaranteed,
                start: 0,
                inc: 0,
            }),
        }
    }

    for parent in &mut parents {
        if parent.base == 0 {
            continue;
        }
        let base = parent.base as f32;
        parent.start = (PROB_TOTAL as f32 * consts.start_coef / base + 1.0) as u32;
        parent.inc = (base * consts.inc_coef) as u32;
    }
    parents.sort_by_key(|parent| parent.priority);
    parents
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PityState {
    /// Pulls since the last of each rarity: official `total_gacha_times - last_gacha_times`.
    pub since_rarity: BTreeMap<Rarity, u32>,
    pub since_item_type: BTreeMap<GachaItemType, u32>,
    /// Official `GachaUpData.gacha_no_up_times`: lost ups in a row.
    pub up_lost: BTreeMap<Rarity, u32>,
    /// Guarantee rule id to pulls since it last fired or was met.
    pub guarantees: BTreeMap<u32, u32>,
    /// Official `is_cur_schedule_triggered`: these fire no more until the schedule changes.
    pub triggered: BTreeSet<u32>,
    pub wish: Option<Wish>,
    pub total: u32,
    /// Lost five-star 50/50s since the last Capturing Radiance.
    pub radiance_streak: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wish {
    pub item: ItemId,
    pub progress: u32,
}

pub struct RollTables<'a> {
    /// Walk order, as `parent_rows` gives it.
    pub parents: &'a [ParentRow],
    pub item_types: &'a [ProbRow],
    pub pool: &'a [GachaPoolRow],
    pub up: &'a [UpConfig],
    /// The rules the record counts; the lowest priority of those that fire decides.
    pub rules: &'a [GuaranteeRule],
    /// The banner type's Epitomized Path, if it has one.
    pub wish: Option<&'a WishConfig>,
    pub dynamic_up_base: f32,
    /// Character event banners only.
    pub radiance: Option<&'a RadianceRule>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pulled {
    pub item: ItemId,
    pub item_type: GachaItemType,
    pub up: UpResult,
    /// Official `is_flash_card`.
    pub flash: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpResult {
    /// The rarity has no up list.
    NoUp,
    Won,
    Lost,
    Wished,
    Radiance,
    /// A `SPECIFIED_COUNT` rule's item; official counts it as a lost up.
    Specified,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum RollError {
    #[error("no rarity has weight")]
    NoRarity,
    #[error("no pool item of {0:?}")]
    EmptyItemType(GachaItemType),
    #[error("no item type has weight for {0:?}")]
    EmptyRarity(Rarity),
    #[error("item {0} is up, wished or guaranteed but not in the pool")]
    OutsidePool(ItemId),
    #[error("guarantee rule {0} lacks the param its kind needs")]
    BadRule(u32),
}

/// Official `base_prob + inc_guarantee_prob * (times - start_guarantee_count)`.
pub(crate) fn chance(base: u32, guaranteed: bool, start: u32, inc: u32, times: u32) -> u32 {
    if !guaranteed || times <= start {
        return base;
    }
    base.saturating_add(inc.saturating_mul(times - start))
}

/// Official `times` is `total - last + 2` before the pull counts: k + 1 on the k-th pull since.
fn times_of<T: Ord>(since: &BTreeMap<T, u32>, key: T) -> u32 {
    since.get(&key).copied().unwrap_or(0).saturating_add(2)
}

/// Official `std::pow(dynamic_up_base, gacha_no_up_times) * prob`, capped at 1000.
pub(crate) fn up_chance(prob: u32, lost: u32, dynamic_up_base: f32) -> u32 {
    let exponent = lost.min(MAX_UP_EXPONENT) as i32;
    let scaled = dynamic_up_base.powi(exponent) * prob as f32;
    scaled.min(UP_TOTAL as f32).round() as u32
}

/// `below(n)` is a uniform value in `0..n`; draws go rarity, up, radiance, type, item, flash.
pub fn roll_one(
    tables: &RollTables,
    pity: &mut PityState,
    below: &mut dyn FnMut(u32) -> u32,
) -> Result<Pulled, RollError> {
    let rule = fired_rule(tables, pity);
    let mut pulled = match rule {
        Some(rule) if rule.kind == GuaranteeKind::SpecifiedCount => {
            let item = rule.item.ok_or(RollError::BadRule(rule.id))?;
            in_pool(tables, item, UpResult::Specified)?
        }
        _ => drop_by_rarity(tables, pity, rule, below)?,
    };

    pulled.flash = flash(tables, pulled.item, below);
    record_pull(tables, pity, &pulled);
    Ok(pulled)
}

/// Official `doGacha`'s rule walk: `last + times <= total + 1`, once per schedule where marked.
fn fired_rule<'a>(tables: &RollTables<'a>, pity: &PityState) -> Option<&'a GuaranteeRule> {
    let fires = |rule: &&GuaranteeRule| {
        let since = pity.guarantees.get(&rule.id).copied().unwrap_or(0);
        let spent = pity.triggered.contains(&rule.id);
        match rule.kind {
            GuaranteeKind::SpecifiedCount => rule.times == pity.total + 1 && !spent,
            GuaranteeKind::LoopCount | GuaranteeKind::LoopCountWithChilds => {
                rule.times <= since + 1
            }
            GuaranteeKind::NCount | GuaranteeKind::NCountWithChilds => {
                rule.times <= since + 1 && !spent
            }
        }
    };
    tables
        .rules
        .iter()
        .filter(fires)
        .min_by_key(|rule| rule.priority)
}

/// Official `calcGachaDrop` past the specified item: rarity, wish, up, then item type and item.
fn drop_by_rarity(
    tables: &RollTables,
    pity: &PityState,
    rule: Option<&GuaranteeRule>,
    below: &mut dyn FnMut(u32) -> u32,
) -> Result<Pulled, RollError> {
    let (rarity, children) = pick_rarity(tables, pity, rule, below)?;
    if let Some(item) = wished_item(tables, pity, rarity) {
        return in_pool(tables, item, UpResult::Wished);
    }

    let up = tables.up.iter().find(|config| config.rarity == rarity);
    let Some(up) = up.filter(|config| !config.items.is_empty()) else {
        return pick_rest(tables, pity, rarity, children, UpResult::NoUp, below);
    };
    let lost = pity.up_lost.get(&rarity).copied().unwrap_or(0);
    if below(UP_TOTAL) < up_chance(up.prob, lost, tables.dynamic_up_base) {
        return pick_up(tables, up, UpResult::Won, below);
    }

    let radiance = tables.radiance.filter(|_| rarity == Rarity::S5);
    let radiance = radiance.and_then(|rule| radiance_chance(rule, pity.radiance_streak));
    match radiance {
        Some(chance) if below(PROB_TOTAL) < chance => {
            pick_up(tables, up, UpResult::Radiance, below)
        }
        _ => pick_rest(tables, pity, rarity, children, UpResult::Lost, below),
    }
}

/// The rarity and, for a `_WITH_CHILDS` rule, the item types its pull may draw.
fn pick_rarity<'a>(
    tables: &RollTables,
    pity: &PityState,
    rule: Option<&'a GuaranteeRule>,
    below: &mut dyn FnMut(u32) -> u32,
) -> Result<(Rarity, &'a [GachaItemType]), RollError> {
    let Some(rule) = rule else {
        let weights = rarity_weights(tables.parents, pity);
        let rarity = pick_weighted(&weights, below).ok_or(RollError::NoRarity)?;
        return Ok((rarity, &[]));
    };

    match rule.kind {
        GuaranteeKind::NCount | GuaranteeKind::NCountWithChilds => {
            let rarity = rule.rarity.ok_or(RollError::BadRule(rule.id))?;
            Ok((rarity, &rule.item_types))
        }
        _ => {
            let weights: Vec<(usize, u32)> = rule
                .parent_type_weights
                .iter()
                .enumerate()
                .map(|(index, entry)| (index, entry.weight))
                .collect();
            let index = pick_weighted(&weights, below).ok_or(RollError::BadRule(rule.id))?;
            let entry = &rule.parent_type_weights[index];
            Ok((entry.rarity, &entry.item_types))
        }
    }
}

/// Official `getGachaParentTypeWeight`: each row takes at most what the earlier ones left.
fn rarity_weights(parents: &[ParentRow], pity: &PityState) -> Vec<(Rarity, u32)> {
    let weights = parents.iter().map(|parent| {
        let times = times_of(&pity.since_rarity, parent.rarity);
        let weight = chance(
            parent.base,
            parent.guaranteed,
            parent.start,
            parent.inc,
            times,
        );
        (parent.rarity, weight)
    });
    capped(weights)
}

/// Official `getGachaTypeWeight`: the rarity's rows, heaviest first, each capped like rarities.
fn item_type_weights(
    item_types: &[ProbRow],
    pity: &PityState,
    rarity: Rarity,
    children: &[GachaItemType],
) -> Vec<(GachaItemType, u32)> {
    let mut weights: Vec<(GachaItemType, u32)> = item_types
        .iter()
        .filter(|row| row.item_type.rarity() == rarity)
        .filter(|row| children.is_empty() || children.contains(&row.item_type))
        .map(|row| {
            let times = times_of(&pity.since_item_type, row.item_type);
            let weight = chance(row.base, row.guaranteed, row.start, row.inc, times);
            (row.item_type, weight)
        })
        .collect();
    weights.sort_by_key(|&(_, weight)| Reverse(weight));
    capped(weights)
}

/// Stops once the weights reach `PROB_TOTAL`; official logs, but rolls, a shorter sum.
fn capped<T>(weights: impl IntoIterator<Item = (T, u32)>) -> Vec<(T, u32)> {
    let mut sum = 0;
    let mut kept = Vec::new();
    for (key, weight) in weights {
        let take = weight.min(PROB_TOTAL - sum);
        kept.push((key, take));
        sum += take;
        if sum >= PROB_TOTAL {
            break;
        }
    }

    kept
}

/// Official `weightSelectOne`; `None` when every weight is 0 or they overflow.
fn pick_weighted<T: Copy>(weights: &[(T, u32)], below: &mut dyn FnMut(u32) -> u32) -> Option<T> {
    let total = weights
        .iter()
        .try_fold(0u32, |sum, (_, weight)| sum.checked_add(*weight))?;
    if total == 0 {
        return None;
    }

    let mut draw = below(total);
    for &(key, weight) in weights {
        if draw < weight {
            return Some(key);
        }
        draw -= weight;
    }
    None
}

/// Official `gachaWishItem`: progress full, the rarity the wish's, the item in pool and up list.
fn wished_item(tables: &RollTables, pity: &PityState, rarity: Rarity) -> Option<ItemId> {
    let wish = pity.wish?;
    let config = tables.wish?;
    let full = config.wish_max_progress > 0 && wish.progress >= config.wish_max_progress;
    let up = tables
        .up
        .iter()
        .find(|up| up.rarity == config.wish_parent_type)?;
    let pooled = tables.pool.iter().any(|row| row.item_id == wish.item);
    let wished =
        config.wish_parent_type == rarity && full && pooled && up.items.contains(&wish.item);
    wished.then_some(wish.item)
}

/// The last entry covers every longer streak; `None` for an empty table.
fn radiance_chance(rule: &RadianceRule, streak: u32) -> Option<u32> {
    let last = rule.chance_by_streak.len().checked_sub(1)?;
    Some(rule.chance_by_streak[(streak as usize).min(last)])
}

/// Official gives each up item weight 10, so the pick is uniform.
fn pick_up(
    tables: &RollTables,
    config: &UpConfig,
    result: UpResult,
    below: &mut dyn FnMut(u32) -> u32,
) -> Result<Pulled, RollError> {
    if config.items.is_empty() {
        return Err(RollError::EmptyRarity(config.rarity));
    }
    let item = config.items[below(config.items.len() as u32) as usize];
    in_pool(tables, item, result)
}

fn in_pool(tables: &RollTables, item: ItemId, up: UpResult) -> Result<Pulled, RollError> {
    let row = tables.pool.iter().find(|row| row.item_id == item);
    let row = row.ok_or(RollError::OutsidePool(item))?;
    Ok(Pulled {
        item,
        item_type: row.item_type,
        up,
        flash: false,
    })
}

/// Official `excludeUpItems` leaves out the up items of every rarity before the weighted pick.
fn pick_rest(
    tables: &RollTables,
    pity: &PityState,
    rarity: Rarity,
    children: &[GachaItemType],
    result: UpResult,
    below: &mut dyn FnMut(u32) -> u32,
) -> Result<Pulled, RollError> {
    let weights = item_type_weights(tables.item_types, pity, rarity, children);
    let item_type = pick_weighted(&weights, below).ok_or(RollError::EmptyRarity(rarity))?;

    let is_up = |item: &ItemId| tables.up.iter().any(|config| config.items.contains(item));
    let candidates: Vec<(ItemId, u32)> = tables
        .pool
        .iter()
        .filter(|row| row.item_type == item_type && !is_up(&row.item_id))
        .map(|row| (row.item_id, row.weight))
        .collect();
    let item = pick_weighted(&candidates, below).ok_or(RollError::EmptyItemType(item_type))?;

    Ok(Pulled {
        item,
        item_type,
        up: result,
        flash: false,
    })
}

/// Official `rand(0, 99) < flash_card_prob`; a 0 chance skips the draw.
fn flash(tables: &RollTables, item: ItemId, below: &mut dyn FnMut(u32) -> u32) -> bool {
    let row = tables.pool.iter().find(|row| row.item_id == item);
    let prob = row.map_or(0, |row| row.flash_card_prob);
    prob > 0 && below(FLASH_TOTAL) < prob
}

/// Official `doGacha` after the drop: counters, the up streak, wish progress and the rules.
fn record_pull(tables: &RollTables, pity: &mut PityState, pulled: &Pulled) {
    let rarity = pulled.item_type.rarity();
    advance(pity, tables);
    pity.since_rarity.insert(rarity, 0);
    pity.since_item_type.insert(pulled.item_type, 0);

    if tables.up.iter().any(|config| config.rarity == rarity) {
        match pulled.up {
            UpResult::Won | UpResult::Wished | UpResult::Radiance => {
                pity.up_lost.insert(rarity, 0);
            }
            _ => *pity.up_lost.entry(rarity).or_default() += 1,
        }
    }
    if rarity == Rarity::S5 {
        match pulled.up {
            UpResult::Lost => pity.radiance_streak += 1,
            UpResult::Radiance => pity.radiance_streak = 0,
            _ => {}
        }
    }

    if let Some(wish) = &mut pity.wish {
        let wish_rarity = tables.wish.map(|config| config.wish_parent_type);
        if pulled.item == wish.item {
            wish.progress = 0;
        } else if wish_rarity == Some(rarity) {
            wish.progress += 1;
        }
    }

    for rule in tables.rules {
        let (met, once) = rule_met(rule, rarity, pulled);
        if met {
            pity.guarantees.insert(rule.id, 0);
        }
        if met && once {
            pity.triggered.insert(rule.id);
        }
    }
}

/// Every counter moves on, as official's snapshots fall one more pull behind `total`.
fn advance(pity: &mut PityState, tables: &RollTables) {
    pity.total += 1;
    for parent in tables.parents {
        pity.since_rarity.entry(parent.rarity).or_default();
    }
    for row in tables.item_types {
        pity.since_item_type.entry(row.item_type).or_default();
    }
    for rule in tables.rules {
        pity.guarantees.entry(rule.id).or_default();
    }

    let counters = pity.since_rarity.values_mut();
    let counters = counters.chain(pity.since_item_type.values_mut());
    for counter in counters.chain(pity.guarantees.values_mut()) {
        *counter += 1;
    }
}

/// Whether the pull meets `rule`, and whether meeting it spends the rule for the schedule.
fn rule_met(rule: &GuaranteeRule, rarity: Rarity, pulled: &Pulled) -> (bool, bool) {
    let weight = rule
        .parent_type_weights
        .iter()
        .find(|entry| entry.rarity == rarity);
    match rule.kind {
        GuaranteeKind::SpecifiedCount => (rule.item == Some(pulled.item), true),
        GuaranteeKind::LoopCount => (weight.is_some(), false),
        GuaranteeKind::LoopCountWithChilds => {
            let met = weight.is_some_and(|entry| entry.item_types.contains(&pulled.item_type));
            (met, false)
        }
        GuaranteeKind::NCount => (rule.rarity == Some(rarity), true),
        GuaranteeKind::NCountWithChilds => {
            let met = rule.rarity == Some(rarity) && rule.item_types.contains(&pulled.item_type);
            (met, true)
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::collections::VecDeque;

    use open_shen_ecs::prelude::WorldRng;
    use open_shen_resources::{GachaRuleWeight, GachaType, GuaranteeReset};

    use super::*;

    pub(crate) const PROMO: ItemId = ItemId(1089);
    const STANDARD_FIVE: [ItemId; 2] = [ItemId(1003), ItemId(1016)];
    const UP_FOURS: [ItemId; 3] = [ItemId(1050), ItemId(1051), ItemId(1052)];
    const OTHER_FOUR: ItemId = ItemId(1031);
    const FOUR_WEAPON: ItemId = ItemId(11401);
    const THREE_WEAPONS: [ItemId; 2] = [ItemId(11301), ItemId(11302)];
    const UP_WEAPONS: [ItemId; 2] = [ItemId(11501), ItemId(11502)];
    const OTHER_FIVE_WEAPON: ItemId = ItemId(11503);

    /// The 7.2 client's `CONST_VALUE_GACHA_*` values.
    pub(crate) const CONSTS: GachaConsts = GachaConsts {
        start_coef: 0.44,
        inc_coef: 10.0,
        dynamic_up_base: 3.0,
    };

    /// Five-stars walk first, then four-stars, then three-stars.
    fn priority(item_type: GachaItemType) -> u32 {
        match item_type.rarity() {
            Rarity::S5 => 1,
            Rarity::S4 => 10,
            Rarity::S3 => 100,
        }
    }

    fn prob(item_type: GachaItemType, base: u32) -> ProbRow {
        ProbRow {
            item_type,
            priority: priority(item_type),
            base,
            guaranteed: item_type.rarity() != Rarity::S3,
            start: 0,
            inc: 0,
        }
    }

    fn parent(rarity: Rarity, base: u32, guaranteed: bool, start: u32, inc: u32) -> ParentRow {
        ParentRow {
            rarity,
            priority: 0,
            base,
            guaranteed,
            start,
            inc,
        }
    }

    fn pool_row(item: ItemId, item_type: GachaItemType) -> GachaPoolRow {
        GachaPoolRow {
            pool_id: 1,
            item_id: item,
            item_type,
            weight: 1,
            flash_card_prob: 0,
        }
    }

    fn up(rarity: Rarity, prob: u32, items: &[ItemId]) -> UpConfig {
        UpConfig {
            rarity,
            prob,
            items: items.to_vec(),
        }
    }

    fn rule(id: u32, kind: GuaranteeKind, times: u32) -> GuaranteeRule {
        GuaranteeRule {
            id,
            priority: id,
            kind,
            times,
            item: None,
            rarity: None,
            item_types: Vec::new(),
            parent_type_weights: Vec::new(),
            reset: GuaranteeReset::Never,
        }
    }

    /// Owned tables; `tables()` borrows them as a banner would.
    pub(crate) struct Fixture {
        pub parents: Vec<ParentRow>,
        pub item_types: Vec<ProbRow>,
        pub pool: Vec<GachaPoolRow>,
        pub up: Vec<UpConfig>,
        pub rules: Vec<GuaranteeRule>,
        pub wish: Option<WishConfig>,
        pub radiance: Option<RadianceRule>,
    }

    impl Fixture {
        pub(crate) fn tables(&self) -> RollTables<'_> {
            RollTables {
                parents: &self.parents,
                item_types: &self.item_types,
                pool: &self.pool,
                up: &self.up,
                rules: &self.rules,
                wish: self.wish.as_ref(),
                dynamic_up_base: CONSTS.dynamic_up_base,
                radiance: self.radiance.as_ref(),
            }
        }
    }

    /// The published character event rates, fan-made seed values for radiance.
    pub(crate) fn character() -> Fixture {
        let item_types = vec![
            prob(GachaItemType::AvatarS5, 60),
            prob(GachaItemType::AvatarS4, 255),
            prob(GachaItemType::WeaponS4, 255),
            prob(GachaItemType::WeaponS3, 9430),
        ];
        let mut pool = vec![pool_row(PROMO, GachaItemType::AvatarS5)];
        pool.extend(STANDARD_FIVE.map(|item| pool_row(item, GachaItemType::AvatarS5)));
        pool.extend(UP_FOURS.map(|item| pool_row(item, GachaItemType::AvatarS4)));
        pool.push(pool_row(OTHER_FOUR, GachaItemType::AvatarS4));
        pool.push(pool_row(FOUR_WEAPON, GachaItemType::WeaponS4));
        pool.extend(THREE_WEAPONS.map(|item| pool_row(item, GachaItemType::WeaponS3)));
        Fixture {
            parents: parent_rows(&item_types, &CONSTS),
            item_types,
            pool,
            up: vec![
                up(Rarity::S5, 500, &[PROMO]),
                up(Rarity::S4, 500, &UP_FOURS),
            ],
            rules: Vec::new(),
            wish: None,
            radiance: Some(RadianceRule {
                chance_by_streak: vec![1000],
                source: "Recovered".to_owned(),
            }),
        }
    }

    fn standard() -> Fixture {
        let mut fixture = character();
        fixture.up.clear();
        fixture.radiance = None;
        fixture.item_types[0] = prob(GachaItemType::AvatarS5, 30);
        fixture
            .item_types
            .insert(1, prob(GachaItemType::WeaponS5, 30));
        fixture
            .pool
            .push(pool_row(OTHER_FIVE_WEAPON, GachaItemType::WeaponS5));
        fixture.parents = parent_rows(&fixture.item_types, &CONSTS);
        fixture
    }

    fn weapon() -> Fixture {
        let item_types = vec![
            prob(GachaItemType::WeaponS5, 70),
            prob(GachaItemType::WeaponS4, 600),
            prob(GachaItemType::WeaponS3, 9330),
        ];
        let mut pool: Vec<_> = UP_WEAPONS
            .iter()
            .chain([&OTHER_FIVE_WEAPON])
            .map(|&item| pool_row(item, GachaItemType::WeaponS5))
            .collect();
        pool.push(pool_row(FOUR_WEAPON, GachaItemType::WeaponS4));
        pool.extend(THREE_WEAPONS.map(|item| pool_row(item, GachaItemType::WeaponS3)));
        Fixture {
            parents: parent_rows(&item_types, &CONSTS),
            item_types,
            pool,
            up: vec![up(Rarity::S5, 750, &UP_WEAPONS)],
            rules: Vec::new(),
            wish: Some(WishConfig {
                gacha_type: GachaType::ActivityWeapon,
                wish_parent_type: Rarity::S5,
                wish_max_progress: 1,
            }),
            radiance: None,
        }
    }

    fn only(mut fixture: Fixture, rarity: Rarity) -> Fixture {
        fixture.parents = vec![parent(rarity, PROB_TOTAL, false, 0, 0)];
        fixture
    }

    /// Hands out `values` in order and checks each is in range; `done` says all were used.
    struct Script(VecDeque<u32>);

    impl Script {
        fn new(values: &[u32]) -> Self {
            Self(values.iter().copied().collect())
        }

        fn below(&mut self) -> impl FnMut(u32) -> u32 + '_ {
            |bound| {
                let value = self.0.pop_front().expect("the script ran out of draws");
                assert!(value < bound, "scripted {value} is not below {bound}");
                value
            }
        }

        fn done(&self) -> bool {
            self.0.is_empty()
        }
    }

    fn roll(fixture: &Fixture, pity: &mut PityState, script: &mut Script) -> Pulled {
        roll_one(&fixture.tables(), pity, &mut script.below()).unwrap()
    }

    fn high(bound: u32) -> u32 {
        bound - 1
    }

    fn rarities_of(fixture: &Fixture, pity: &mut PityState, pulls: usize) -> Vec<Rarity> {
        (0..pulls)
            .map(|_| roll_one(&fixture.tables(), pity, &mut high).unwrap())
            .map(|pulled| pulled.item_type.rarity())
            .collect()
    }

    #[test]
    fn parent_rows_sum_the_item_types_and_take_their_pity_from_the_client_consts() {
        let parents = character().parents;
        let weapon = weapon().parents;

        let expected = [
            ParentRow {
                rarity: Rarity::S5,
                priority: 1,
                base: 60,
                guaranteed: true,
                start: 74,
                inc: 600,
            },
            ParentRow {
                rarity: Rarity::S4,
                priority: 20,
                base: 510,
                guaranteed: true,
                start: 9,
                inc: 5100,
            },
            ParentRow {
                rarity: Rarity::S3,
                priority: 100,
                base: 9430,
                guaranteed: false,
                start: 1,
                inc: 94_300,
            },
        ];
        assert_eq!(parents, expected);
        let pity: Vec<(u32, u32)> = weapon.iter().map(|row| (row.start, row.inc)).collect();
        assert_eq!(pity[..2], [(63, 700), (8, 6000)]);
    }

    #[test]
    fn parent_rows_walk_by_their_summed_priority() {
        let mut item_types = character().item_types;
        item_types[3].priority = 0;

        let parents = parent_rows(&item_types, &CONSTS);

        let order: Vec<Rarity> = parents.iter().map(|row| row.rarity).collect();
        assert_eq!(order, [Rarity::S3, Rarity::S5, Rarity::S4]);
    }

    #[test]
    fn the_consts_read_the_three_gacha_values() {
        let row = |name: &str, value: &str| open_shen_resources::ConstValueRow {
            name: name.to_owned(),
            value: vec![value.to_owned()],
        };
        let rows = vec![
            row(START_COEF, "0.44"),
            row(INC_COEF, "10"),
            row(DYNAMIC_UP_BASE, "3"),
        ];
        let values = ConstValues::from_rows("consts", rows).unwrap();

        assert_eq!(GachaConsts::from_consts(&values), Some(CONSTS));
        assert_eq!(GachaConsts::from_consts(&ConstValues::default()), None);
    }

    #[test]
    fn chance_stays_at_base_until_the_start_count() {
        assert_eq!(chance(60, true, 74, 600, 1), 60);
        assert_eq!(chance(60, true, 74, 600, 74), 60);
        assert_eq!(chance(60, false, 74, 600, 90), 60);
    }

    #[test]
    fn chance_grows_by_inc_per_pull_after_start() {
        assert_eq!(chance(60, true, 74, 600, 75), 660);
        assert_eq!(chance(60, true, 74, 600, 91), 60 + 600 * 17);
    }

    #[test]
    fn a_lost_up_triples_the_up_chance_up_to_a_thousand() {
        assert_eq!(up_chance(500, 0, 3.0), 500);
        assert_eq!(up_chance(500, 1, 3.0), 1000);
        assert_eq!(up_chance(200, 1, 3.0), 600);
        assert_eq!(up_chance(200, 2, 3.0), 1000);
        assert_eq!(up_chance(333, 1, 3.0), 999);
        assert_eq!(up_chance(500, u32::MAX, 3.0), 1000);
    }

    #[test]
    fn the_raised_rarity_chance_starts_on_the_start_count_pull() {
        let mut fixture = character();
        fixture.parents = vec![
            parent(Rarity::S5, 0, true, 3, PROB_TOTAL),
            parent(Rarity::S3, PROB_TOTAL, false, 0, 0),
        ];

        let rarities = rarities_of(&fixture, &mut PityState::default(), 3);

        assert_eq!(rarities, [Rarity::S3, Rarity::S3, Rarity::S5]);
    }

    #[test]
    fn the_raised_item_type_chance_starts_on_the_start_count_pull() {
        let mut fixture = only(character(), Rarity::S4);
        fixture.up.clear();
        fixture.item_types = vec![
            ProbRow {
                start: 2,
                inc: PROB_TOTAL,
                ..prob(GachaItemType::AvatarS4, 0)
            },
            prob(GachaItemType::WeaponS4, PROB_TOTAL),
        ];
        let mut pity = PityState::default();

        let item_types: Vec<GachaItemType> = (0..2)
            .map(|_| roll_one(&fixture.tables(), &mut pity, &mut high).unwrap())
            .map(|pulled| pulled.item_type)
            .collect();

        assert_eq!(
            item_types,
            [GachaItemType::WeaponS4, GachaItemType::AvatarS4]
        );
    }

    #[test]
    fn rarity_weights_below_ten_thousand_are_drawn_in_proportion() {
        let mut fixture = character();
        fixture.parents = vec![
            parent(Rarity::S5, 100, false, 0, 0),
            parent(Rarity::S4, 100, false, 0, 0),
        ];
        let mut pity = PityState::default();

        let pulled = roll(&fixture, &mut pity, &mut Script::new(&[150, 999, 0, 0]));

        assert_eq!(pulled.item_type.rarity(), Rarity::S4);
    }

    #[test]
    fn a_rarity_past_ten_thousand_leaves_nothing_to_the_rows_after_it() {
        let mut fixture = character();
        fixture.parents = vec![
            parent(Rarity::S4, 9000, false, 0, 0),
            parent(Rarity::S5, 5000, false, 0, 0),
            parent(Rarity::S3, 5000, false, 0, 0),
        ];

        let weights = rarity_weights(&fixture.parents, &PityState::default());

        assert_eq!(weights, [(Rarity::S4, 9000), (Rarity::S5, 1000)]);
    }

    #[test]
    fn item_type_weights_walk_heaviest_first() {
        let item_types = [
            prob(GachaItemType::AvatarS4, 100),
            prob(GachaItemType::WeaponS4, 9950),
        ];

        let weights = item_type_weights(&item_types, &PityState::default(), Rarity::S4, &[]);

        let expected = [
            (GachaItemType::WeaponS4, 9950),
            (GachaItemType::AvatarS4, 50),
        ];
        assert_eq!(weights, expected);
    }

    #[test]
    fn the_ninetieth_pull_without_a_five_star_is_a_five_star_when_every_draw_is_high() {
        let fixture = character();
        let mut pity = PityState::default();

        let first = rarities_of(&fixture, &mut pity, 89);
        let ninetieth = rarities_of(&fixture, &mut pity, 1);

        assert!(!first.contains(&Rarity::S5));
        assert_eq!(ninetieth, [Rarity::S5]);
    }

    #[test]
    fn the_tenth_pull_without_a_four_star_is_a_four_star_when_every_draw_is_high() {
        let fixture = character();
        let mut pity = PityState::default();

        let first_nine = rarities_of(&fixture, &mut pity, 9);
        let tenth = rarities_of(&fixture, &mut pity, 1);

        assert_eq!(first_nine, [Rarity::S3; 9]);
        assert_eq!(tenth, [Rarity::S4]);
    }

    #[test]
    fn a_lost_up_makes_the_next_same_rarity_pull_win() {
        let mut fixture = only(character(), Rarity::S5);
        fixture.radiance = None;
        let mut pity = PityState::default();
        let mut script = Script::new(&[0, 500, 0, 0, 0, 999, 0]);

        let lost = roll(&fixture, &mut pity, &mut script);
        let lost_count = pity.up_lost[&Rarity::S5];
        let next = roll(&fixture, &mut pity, &mut script);

        assert_eq!(lost.up, UpResult::Lost);
        assert_eq!(lost_count, 1);
        assert_eq!((next.up, next.item), (UpResult::Won, PROMO));
        assert_eq!(pity.up_lost[&Rarity::S5], 0);
        assert!(script.done());
    }

    #[test]
    fn a_won_up_picks_only_from_the_up_items() {
        let fixture = character();

        for index in 0..3 {
            let mut pity = PityState::default();
            let pulled = roll(&fixture, &mut pity, &mut Script::new(&[100, 499, index]));

            assert_eq!(pulled.up, UpResult::Won);
            assert_eq!(pulled.item, UP_FOURS[index as usize]);
        }
    }

    #[test]
    fn a_lost_up_never_picks_an_up_item() {
        let fixture = character();

        for (type_draw, item) in [(0, OTHER_FOUR), (509, FOUR_WEAPON)] {
            let mut pity = PityState::default();
            let script = &mut Script::new(&[100, 999, type_draw, 0]);
            let pulled = roll(&fixture, &mut pity, script);

            assert_eq!((pulled.up, pulled.item), (UpResult::Lost, item));
            assert_eq!(pity.up_lost[&Rarity::S4], 1);
        }
    }

    #[test]
    fn item_type_counters_advance_on_every_pull_and_reset_on_any_pull_of_that_type() {
        let fixture = character();
        let mut pity = PityState::default();
        let mut script = Script::new(&[9999, 0, 0, 100, 0, 0]);

        roll(&fixture, &mut pity, &mut script);
        let won = roll(&fixture, &mut pity, &mut script);

        assert_eq!(
            (won.up, won.item_type),
            (UpResult::Won, GachaItemType::AvatarS4)
        );
        let expected = BTreeMap::from([
            (GachaItemType::AvatarS5, 2),
            (GachaItemType::AvatarS4, 0),
            (GachaItemType::WeaponS4, 2),
            (GachaItemType::WeaponS3, 1),
        ]);
        assert_eq!(pity.since_item_type, expected);
    }

    #[test]
    fn the_wish_item_comes_when_progress_reaches_the_max() {
        let fixture = only(weapon(), Rarity::S5);
        let wish = Wish {
            item: UP_WEAPONS[1],
            progress: 1,
        };
        let mut pity = PityState {
            wish: Some(wish),
            ..PityState::default()
        };
        let mut script = Script::new(&[0]);

        let pulled = roll(&fixture, &mut pity, &mut script);

        assert_eq!((pulled.up, pulled.item), (UpResult::Wished, UP_WEAPONS[1]));
        assert_eq!(pity.wish.unwrap().progress, 0);
        assert!(script.done());
    }

    #[test]
    fn getting_the_wish_item_resets_progress_and_other_pulls_of_its_rarity_add_one() {
        let mut fixture = weapon();
        fixture.wish.as_mut().unwrap().wish_max_progress = 2;
        let wish = Wish {
            item: UP_WEAPONS[1],
            progress: 0,
        };
        let mut pity = PityState {
            wish: Some(wish),
            ..PityState::default()
        };
        let mut script = Script::new(&[9999, 0, 0, 0, 0, 0, 0, 0, 1]);

        roll(&fixture, &mut pity, &mut script);
        let after_three_star = pity.wish.unwrap().progress;
        let other = roll(&fixture, &mut pity, &mut script);
        let after_other = pity.wish.unwrap().progress;
        let wished = roll(&fixture, &mut pity, &mut script);

        assert_eq!(after_three_star, 0);
        assert_eq!((other.item, after_other), (UP_WEAPONS[0], 1));
        assert_eq!(wished.item, UP_WEAPONS[1]);
        assert_eq!(pity.wish.unwrap().progress, 0);
        assert!(script.done());
    }

    #[test]
    fn a_wish_for_an_item_no_longer_up_is_not_granted() {
        let fixture = only(weapon(), Rarity::S5);
        let wish = Wish {
            item: OTHER_FIVE_WEAPON,
            progress: 1,
        };
        let mut pity = PityState {
            wish: Some(wish),
            ..PityState::default()
        };
        let mut script = Script::new(&[0, 0, 0]);

        let pulled = roll(&fixture, &mut pity, &mut script);

        assert_eq!((pulled.up, pulled.item), (UpResult::Won, UP_WEAPONS[0]));
        assert!(script.done());
    }

    #[test]
    fn guarantee_counters_are_keyed_by_the_rule_id() {
        let mut fixture = character();
        let five_star = GuaranteeRule {
            rarity: Some(Rarity::S5),
            ..rule(7, GuaranteeKind::NCount, 90)
        };
        fixture.rules = vec![five_star];
        let mut pity = PityState::default();

        roll(&fixture, &mut pity, &mut Script::new(&[9999, 0, 0]));

        assert_eq!(pity.guarantees, BTreeMap::from([(7, 1)]));
    }

    #[test]
    fn a_specified_count_rule_hands_out_its_item_once_at_its_count() {
        let mut fixture = only(character(), Rarity::S3);
        let noelle = GuaranteeRule {
            item: Some(OTHER_FOUR),
            ..rule(1, GuaranteeKind::SpecifiedCount, 10)
        };
        fixture.rules = vec![noelle];
        let mut pity = PityState::default();

        let pulls: Vec<Pulled> = (0..20)
            .map(|_| roll_one(&fixture.tables(), &mut pity, &mut high).unwrap())
            .collect();

        let specified: Vec<usize> = (0..20).filter(|&at| pulls[at].item == OTHER_FOUR).collect();
        assert_eq!(specified, [9]);
        assert_eq!(pulls[9].up, UpResult::Specified);
        assert!(pity.triggered.contains(&1));
        assert_eq!(pity.up_lost[&Rarity::S4], 1);
    }

    #[test]
    fn a_loop_count_rule_draws_its_rarity_weights_every_count_pulls() {
        let mut fixture = only(character(), Rarity::S3);
        let ten = GuaranteeRule {
            parent_type_weights: vec![GachaRuleWeight {
                rarity: Rarity::S4,
                weight: 1,
                item_types: Vec::new(),
            }],
            ..rule(1, GuaranteeKind::LoopCount, 10)
        };
        fixture.rules = vec![ten];

        let rarities = rarities_of(&fixture, &mut PityState::default(), 20);

        let fours: Vec<usize> = (0..20).filter(|&at| rarities[at] == Rarity::S4).collect();
        assert_eq!(fours, [9, 19]);
    }

    #[test]
    fn an_n_count_rule_fires_once_until_the_schedule_changes() {
        let mut fixture = only(character(), Rarity::S3);
        let five = GuaranteeRule {
            rarity: Some(Rarity::S4),
            ..rule(1, GuaranteeKind::NCount, 5)
        };
        fixture.rules = vec![five];

        let rarities = rarities_of(&fixture, &mut PityState::default(), 20);

        let fours: Vec<usize> = (0..20).filter(|&at| rarities[at] == Rarity::S4).collect();
        assert_eq!(fours, [4]);
    }

    #[test]
    fn the_lowest_priority_of_the_rules_that_fire_decides() {
        let mut fixture = only(character(), Rarity::S3);
        let specified = GuaranteeRule {
            priority: 2,
            item: Some(OTHER_FOUR),
            ..rule(1, GuaranteeKind::SpecifiedCount, 1)
        };
        let five_star = GuaranteeRule {
            priority: 1,
            rarity: Some(Rarity::S5),
            ..rule(2, GuaranteeKind::NCount, 1)
        };
        fixture.rules = vec![specified, five_star];

        let rarities = rarities_of(&fixture, &mut PityState::default(), 1);

        assert_eq!(rarities, [Rarity::S5]);
    }

    #[test]
    fn a_with_childs_rule_draws_only_its_item_types() {
        let mut fixture = only(character(), Rarity::S3);
        let weapon_four = GuaranteeRule {
            rarity: Some(Rarity::S4),
            item_types: vec![GachaItemType::WeaponS4],
            ..rule(1, GuaranteeKind::NCountWithChilds, 1)
        };
        fixture.rules = vec![weapon_four];
        let mut pity = PityState::default();

        let pulled = roll(&fixture, &mut pity, &mut Script::new(&[999, 0, 0]));

        assert_eq!(pulled.item, FOUR_WEAPON);
        assert!(pity.triggered.contains(&1));
    }

    #[test]
    fn a_pool_row_with_a_flash_chance_flashes_on_a_low_draw() {
        let mut fixture = only(character(), Rarity::S3);
        for row in &mut fixture.pool {
            row.flash_card_prob = 50;
        }

        let low = roll(
            &fixture,
            &mut PityState::default(),
            &mut Script::new(&[0, 0, 0, 49]),
        );
        let high = roll(
            &fixture,
            &mut PityState::default(),
            &mut Script::new(&[0, 0, 0, 50]),
        );

        assert!(low.flash);
        assert!(!high.flash);
    }

    #[test]
    fn a_scripted_sequence_gives_the_golden_ten_pull() {
        let fixture = character();
        let mut pity = PityState::default();
        let s3_second_weapon = [9999, 0, 1];
        let s4_up_won = [100, 499, 2];
        let s3_first_weapon = [9999, 0, 0];
        let s5_lost_then_radiance = [30, 500, 999, 0];
        let s5_lost = [59, 700, 1000, 0, 1];
        let s5_won_at_three_times_the_chance = [10, 0, 0];
        let s4_lost_to_the_weapon = [500, 500, 300, 0];
        let s4_won_at_three_times_the_chance = [200, 0, 0];
        let draws = [
            &s3_second_weapon[..],
            &s4_up_won,
            &s3_first_weapon,
            &s5_lost_then_radiance,
            &s5_lost,
            &s5_won_at_three_times_the_chance,
            &s4_lost_to_the_weapon,
            &s4_won_at_three_times_the_chance,
            &s3_second_weapon,
            &s3_first_weapon,
        ];
        let mut script = Script::new(&draws.concat());

        let pulls: Vec<Pulled> = (0..10)
            .map(|_| roll(&fixture, &mut pity, &mut script))
            .collect();

        let pulled = |item, item_type, up| Pulled {
            item,
            item_type,
            up,
            flash: false,
        };
        let golden = [
            pulled(THREE_WEAPONS[1], GachaItemType::WeaponS3, UpResult::NoUp),
            pulled(UP_FOURS[2], GachaItemType::AvatarS4, UpResult::Won),
            pulled(THREE_WEAPONS[0], GachaItemType::WeaponS3, UpResult::NoUp),
            pulled(PROMO, GachaItemType::AvatarS5, UpResult::Radiance),
            pulled(STANDARD_FIVE[1], GachaItemType::AvatarS5, UpResult::Lost),
            pulled(PROMO, GachaItemType::AvatarS5, UpResult::Won),
            pulled(FOUR_WEAPON, GachaItemType::WeaponS4, UpResult::Lost),
            pulled(UP_FOURS[0], GachaItemType::AvatarS4, UpResult::Won),
            pulled(THREE_WEAPONS[1], GachaItemType::WeaponS3, UpResult::NoUp),
            pulled(THREE_WEAPONS[0], GachaItemType::WeaponS3, UpResult::NoUp),
        ];
        assert_eq!(pulls, golden);
        assert!(script.done());
        assert_eq!((pity.total, pity.radiance_streak), (10, 1));
        assert_eq!(pity.since_rarity[&Rarity::S5], 4);
        assert_eq!(pity.since_rarity[&Rarity::S4], 2);
    }

    #[test]
    fn a_lost_50_50_turns_into_radiance_when_the_radiance_draw_is_low() {
        let fixture = only(character(), Rarity::S5);

        let low = roll(
            &fixture,
            &mut PityState::default(),
            &mut Script::new(&[0, 500, 999, 0]),
        );
        let missed = roll(
            &fixture,
            &mut PityState::default(),
            &mut Script::new(&[0, 500, 1000, 0, 0]),
        );

        assert_eq!((low.up, low.item), (UpResult::Radiance, PROMO));
        assert_eq!(missed.up, UpResult::Lost);
    }

    #[test]
    fn radiance_resets_the_streak_and_a_loss_raises_it() {
        let mut fixture = only(character(), Rarity::S5);
        fixture.radiance.as_mut().unwrap().chance_by_streak = vec![0, 0, PROB_TOTAL];
        let mut pity = PityState::default();
        let (lost, won, radiance) = ([0, 500, 0, 0, 0], [0, 0, 0], [0, 500, 0, 0]);
        let draws = [&lost[..], &won, &lost, &won, &radiance];
        let mut script = Script::new(&draws.concat());

        let mut streaks = Vec::new();
        for _ in 0..5 {
            roll(&fixture, &mut pity, &mut script);
            streaks.push(pity.radiance_streak);
        }

        assert_eq!(streaks, [1, 1, 2, 2, 0]);
        assert!(script.done());
    }

    #[test]
    fn a_banner_without_radiance_never_radiates() {
        let mut fixture = only(character(), Rarity::S5);
        fixture.radiance = None;
        let mut pity = PityState::default();
        let mut script = Script::new(&[0, 500, 0, 0]);

        let pulled = roll(&fixture, &mut pity, &mut script);

        assert_eq!(pulled.up, UpResult::Lost);
        assert!(script.done());
    }

    #[test]
    fn an_empty_item_type_is_an_error_not_a_panic() {
        let mut fixture = character();
        for row in &mut fixture.pool {
            row.weight = 0;
        }
        let mut pity = PityState::default();

        let result = roll_one(&fixture.tables(), &mut pity, &mut high);

        assert_eq!(
            result,
            Err(RollError::EmptyItemType(GachaItemType::WeaponS3))
        );
    }

    /// Every pull of a fixed-seed run, in order.
    fn run(fixture: &Fixture, pulls: u32) -> Vec<Pulled> {
        let mut rng = WorldRng::from_seed(72);
        let mut pity = PityState::default();
        let mut below = |n| rng.below(n);
        (0..pulls)
            .map(|_| roll_one(&fixture.tables(), &mut pity, &mut below).unwrap())
            .collect()
    }

    /// Share of pulls in percent that `counts` accepts, over a fixed-seed run.
    fn rate(fixture: &Fixture, pulls: u32, counts: impl Fn(&Pulled) -> bool) -> f64 {
        let hits = run(fixture, pulls)
            .iter()
            .filter(|pulled| counts(pulled))
            .count();
        hits as f64 * 100.0 / f64::from(pulls)
    }

    /// Share of five-stars that are `PROMO`, over a fixed-seed run.
    fn promo_share(fixture: &Fixture, pulls: u32) -> f64 {
        let pulled = run(fixture, pulls);
        let fives = pulled
            .iter()
            .filter(|pulled| pulled.item_type.rarity() == Rarity::S5);
        let (fives, promos) = fives.fold((0, 0), |(fives, promos), pulled| {
            (fives + 1, promos + u32::from(pulled.item == PROMO))
        });
        f64::from(promos) / f64::from(fives)
    }

    #[test]
    fn the_seeded_radiance_table_gives_the_fitted_promotional_share() {
        let pulls = 1_200_000;
        let fitted = 1.0 / 1.45;
        let mut without = character();
        without.radiance = None;

        let seeded = promo_share(&character(), pulls);
        let without = promo_share(&without, pulls);

        assert!((seeded - fitted).abs() < 0.01, "seeded: {seeded:.4}");
        assert!((without - fitted).abs() >= 0.01, "without: {without:.4}");
    }

    #[test]
    fn the_seeded_rules_give_the_client_stated_consolidated_rates() {
        let pulls = 600_000;
        let five_star = |pulled: &Pulled| pulled.item_type.rarity() == Rarity::S5;

        let promo_character = rate(&character(), pulls, |pulled| pulled.item == PROMO);
        let standard = rate(&standard(), pulls, five_star);
        let promo_weapon = rate(&weapon(), pulls, |pulled| UP_WEAPONS.contains(&pulled.item));

        for (name, got, stated) in [
            ("promotional character", promo_character, 1.103),
            ("standard", standard, 1.600),
            ("promotional weapon", promo_weapon, 1.480),
        ] {
            assert!(
                (got - stated).abs() < 0.04,
                "{name}: {got:.3}% for {stated}%"
            );
        }
    }
}
