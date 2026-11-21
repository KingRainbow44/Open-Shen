//! One pull as a pure function of the tables, the pity and a scripted or real random source.

use std::collections::BTreeMap;

use open_shen_resources::{
    GachaGuaranteeRow, GachaPoolRow, GachaProbRow, GachaRadianceRow, GachaUpRow, GuaranteeKind,
};
use open_shen_types::ItemId;

use crate::types::{GachaItemType, Rarity};

pub type ProbRow<T> = GachaProbRow<T>;
pub type UpConfig = GachaUpRow;
pub type GuaranteeRule = GachaGuaranteeRow;
pub type RadianceRule = GachaRadianceRow;

/// Every draw is out of this many: probabilities are ten-thousandths.
pub const PROB_TOTAL: u32 = 10_000;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PityState {
    /// Official `GachaItemParentTypeData.last_gacha_times`.
    pub since_rarity: BTreeMap<Rarity, u32>,
    /// Official `GachaItemTypeData.last_gacha_times`.
    pub since_item_type: BTreeMap<GachaItemType, u32>,
    /// Official `GachaUpData.gacha_no_up_times`.
    pub up_lost: BTreeMap<Rarity, u32>,
    /// Guarantee rule id to pulls since it last fired or its rarity came.
    pub guarantees: BTreeMap<u32, u32>,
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
    /// Priority order, highest first.
    pub rarities: &'a [ProbRow<Rarity>],
    pub item_types: &'a [ProbRow<GachaItemType>],
    pub pool: &'a [GachaPoolRow],
    pub up: &'a [UpConfig],
    pub guarantees: &'a [GuaranteeRule],
    /// 0 is a banner without a wish.
    pub wish_max: u32,
    /// Character event banners only.
    pub radiance: Option<&'a RadianceRule>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pulled {
    pub item: ItemId,
    pub item_type: GachaItemType,
    pub up: UpResult,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpResult {
    NoUp,
    Won,
    Lost,
    Guaranteed,
    Wished,
    Radiance,
}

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

/// Official `base_prob + inc_guarantee_prob * (times - start_guarantee_count)`.
pub(crate) fn chance<T>(row: &ProbRow<T>, times: u32) -> u32 {
    if times <= row.start {
        return row.base;
    }
    row.base
        .saturating_add(row.inc.saturating_mul(times - row.start))
}

/// Official `times` (`total - last + 2`, read before the pull counts): k + 1 on the k-th pull.
fn times_of<T: Ord>(counts: &BTreeMap<T, u32>, key: T) -> u32 {
    counts.get(&key).copied().unwrap_or(0) + 1
}

/// `below(n)` is a uniform value in `0..n`; the draw order is rarity, up, radiance, type, item.
pub fn roll_one(
    tables: &RollTables,
    pity: &mut PityState,
    below: &mut dyn FnMut(u32) -> u32,
) -> Result<Pulled, RollError> {
    pity.total += 1;
    for row in tables.rarities {
        *pity.since_rarity.entry(row.key).or_default() += 1;
    }
    for row in tables.item_types {
        *pity.since_item_type.entry(row.key).or_default() += 1;
    }
    for rule in tables.guarantees {
        *pity.guarantees.entry(rule.id).or_default() += 1;
    }

    let rarity = match fired_guarantee(tables, pity) {
        Some(rarity) => rarity,
        None => {
            let times = |rarity| times_of(&pity.since_rarity, rarity);
            pick_by_chance(tables.rarities, times, below(PROB_TOTAL)).ok_or(RollError::NoRarity)?
        }
    };
    pity.since_rarity.insert(rarity, 0);
    for rule in tables.guarantees {
        if rule.rarity == rarity {
            pity.guarantees.insert(rule.id, 0);
        }
    }

    let up = tables.up.iter().find(|config| config.rarity == rarity);
    let result = up.map_or(UpResult::NoUp, |config| {
        up_result(tables, pity, config, below)
    });
    let pulled = match (result, up) {
        (UpResult::Wished, _) => {
            let item = pity.wish.map_or(ItemId(0), |wish| wish.item);
            in_pool(tables, item, result)?
        }
        (UpResult::Won | UpResult::Guaranteed | UpResult::Radiance, Some(config)) => {
            pick_up(tables, config, result, below)?
        }
        _ => pick_rest(tables, pity, rarity, up, result, below)?,
    };

    record_outcome(pity, rarity, &pulled);
    Ok(pulled)
}

/// The first rule that fires sets the rarity and skips its draw.
fn fired_guarantee(tables: &RollTables, pity: &PityState) -> Option<Rarity> {
    tables
        .guarantees
        .iter()
        .find(|rule| {
            let counter = pity.guarantees.get(&rule.id).copied().unwrap_or(0);
            match rule.kind {
                GuaranteeKind::SpecifiedCount => pity.total == rule.count,
                GuaranteeKind::LoopCount | GuaranteeKind::NCount => counter >= rule.count,
            }
        })
        .map(|rule| rule.rarity)
}

/// Each row takes `min(chance, what is left)`, the last whatever is left; `None` without rows.
fn pick_by_chance<T: Copy>(rows: &[ProbRow<T>], times: impl Fn(T) -> u32, draw: u32) -> Option<T> {
    let mut sum = 0;
    for (index, row) in rows.iter().enumerate() {
        let left = PROB_TOTAL.saturating_sub(sum);
        let take = if index + 1 == rows.len() {
            left
        } else {
            chance(row, times(row.key)).min(left)
        };
        if draw < sum + take {
            return Some(row.key);
        }
        sum += take;
    }

    rows.last().map(|row| row.key)
}

fn up_result(
    tables: &RollTables,
    pity: &PityState,
    config: &UpConfig,
    below: &mut dyn FnMut(u32) -> u32,
) -> UpResult {
    let five_star = config.rarity == Rarity::S5;
    let wished = pity.wish.is_some_and(|wish| {
        tables.wish_max > 0 && wish.progress >= tables.wish_max && config.items.contains(&wish.item)
    });
    if five_star && wished {
        return UpResult::Wished;
    }
    if pity.up_lost.get(&config.rarity).copied().unwrap_or(0) >= 1 {
        return UpResult::Guaranteed;
    }
    if below(PROB_TOTAL) < config.prob {
        return UpResult::Won;
    }

    let radiance = tables.radiance.filter(|_| five_star);
    let radiance = radiance.and_then(|rule| radiance_chance(rule, pity.radiance_streak));
    match radiance {
        Some(chance) if below(PROB_TOTAL) < chance => UpResult::Radiance,
        _ => UpResult::Lost,
    }
}

/// The last entry covers every longer streak; `None` for an empty table.
fn radiance_chance(rule: &RadianceRule, streak: u32) -> Option<u32> {
    let last = rule.chance_by_streak.len().checked_sub(1)?;
    Some(rule.chance_by_streak[(streak as usize).min(last)])
}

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
    })
}

/// A pool item outside the up list, by item type then weight; a `Lost` with none takes an up item.
fn pick_rest(
    tables: &RollTables,
    pity: &PityState,
    rarity: Rarity,
    up: Option<&UpConfig>,
    result: UpResult,
    below: &mut dyn FnMut(u32) -> u32,
) -> Result<Pulled, RollError> {
    let excluded: &[ItemId] = up.map_or(&[], |config| &config.items);
    let candidates = |item_type: GachaItemType| {
        let rows = tables.pool.iter();
        rows.filter(move |row| row.item_type == item_type && !excluded.contains(&row.item_id))
    };
    let eligible: Vec<ProbRow<GachaItemType>> = tables
        .item_types
        .iter()
        .filter(|row| row.key.rarity() == rarity && candidates(row.key).next().is_some())
        .copied()
        .collect();
    if eligible.is_empty() {
        return match up {
            Some(config) if result == UpResult::Lost => pick_up(tables, config, result, below),
            _ => Err(RollError::EmptyRarity(rarity)),
        };
    }

    let times = |item_type| times_of(&pity.since_item_type, item_type);
    let item_type = pick_by_chance(&eligible, times, below(PROB_TOTAL))
        .expect("eligible holds at least one row");

    let total_weight: u32 = candidates(item_type).map(|row| row.weight).sum();
    if total_weight == 0 {
        return Err(RollError::EmptyItemType(item_type));
    }
    let mut draw = below(total_weight);
    for row in candidates(item_type) {
        if draw < row.weight {
            return Ok(Pulled {
                item: row.item_id,
                item_type,
                up: result,
            });
        }
        draw -= row.weight;
    }

    Err(RollError::EmptyItemType(item_type))
}

fn record_outcome(pity: &mut PityState, rarity: Rarity, pulled: &Pulled) {
    pity.since_item_type.insert(pulled.item_type, 0);
    match pulled.up {
        UpResult::NoUp => {}
        UpResult::Lost => *pity.up_lost.entry(rarity).or_default() += 1,
        UpResult::Won | UpResult::Guaranteed | UpResult::Wished | UpResult::Radiance => {
            pity.up_lost.insert(rarity, 0);
        }
    }

    if rarity != Rarity::S5 {
        return;
    }
    match pulled.up {
        UpResult::Lost => pity.radiance_streak += 1,
        UpResult::Radiance => pity.radiance_streak = 0,
        _ => {}
    }
    if let Some(wish) = &mut pity.wish {
        wish.progress = if pulled.item == wish.item {
            0
        } else {
            wish.progress + 1
        };
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::collections::VecDeque;

    use open_shen_ecs::prelude::WorldRng;
    use open_shen_resources::GuaranteeReset;

    use super::*;

    pub(crate) const PROMO: ItemId = ItemId(10000089);
    const STANDARD_FIVE: [ItemId; 2] = [ItemId(10000003), ItemId(10000016)];
    const UP_FOURS: [ItemId; 3] = [ItemId(10000050), ItemId(10000051), ItemId(10000052)];
    const OTHER_FOUR: ItemId = ItemId(10000031);
    const FOUR_WEAPON: ItemId = ItemId(11401);
    const THREE_WEAPONS: [ItemId; 2] = [ItemId(11301), ItemId(11302)];
    const UP_WEAPONS: [ItemId; 2] = [ItemId(11501), ItemId(11502)];
    const OTHER_FIVE_WEAPON: ItemId = ItemId(11503);

    fn prob<T>(key: T, base: u32, start: u32, inc: u32) -> ProbRow<T> {
        ProbRow {
            key,
            base,
            start,
            inc,
        }
    }

    fn pool_row(item: ItemId, item_type: GachaItemType, weight: u32) -> GachaPoolRow {
        GachaPoolRow {
            pool_id: 1,
            item_id: item,
            item_type,
            weight,
        }
    }

    fn up(rarity: Rarity, prob: u32, items: &[ItemId]) -> UpConfig {
        UpConfig {
            rarity,
            prob,
            items: items.to_vec(),
        }
    }

    /// Owned tables; `tables()` borrows them as a banner would.
    pub(crate) struct Fixture {
        pub rarities: Vec<ProbRow<Rarity>>,
        pub item_types: Vec<ProbRow<GachaItemType>>,
        pub pool: Vec<GachaPoolRow>,
        pub up: Vec<UpConfig>,
        pub guarantees: Vec<GuaranteeRule>,
        pub wish_max: u32,
        pub radiance: Option<RadianceRule>,
    }

    impl Fixture {
        pub(crate) fn tables(&self) -> RollTables<'_> {
            RollTables {
                rarities: &self.rarities,
                item_types: &self.item_types,
                pool: &self.pool,
                up: &self.up,
                guarantees: &self.guarantees,
                wish_max: self.wish_max,
                radiance: self.radiance.as_ref(),
            }
        }
    }

    fn character_item_types() -> Vec<ProbRow<GachaItemType>> {
        vec![
            prob(GachaItemType::AvatarS5, 10_000, 0, 0),
            prob(GachaItemType::AvatarS4, 5000, 0, 0),
            prob(GachaItemType::WeaponS4, 5000, 0, 0),
            prob(GachaItemType::WeaponS3, 10_000, 0, 0),
        ]
    }

    /// The published character event rates, fan-made seed values for radiance.
    pub(crate) fn character() -> Fixture {
        let mut pool = vec![pool_row(PROMO, GachaItemType::AvatarS5, 1)];
        pool.extend(STANDARD_FIVE.map(|item| pool_row(item, GachaItemType::AvatarS5, 1)));
        pool.extend(UP_FOURS.map(|item| pool_row(item, GachaItemType::AvatarS4, 1)));
        pool.push(pool_row(OTHER_FOUR, GachaItemType::AvatarS4, 1));
        pool.push(pool_row(FOUR_WEAPON, GachaItemType::WeaponS4, 1));
        pool.extend(THREE_WEAPONS.map(|item| pool_row(item, GachaItemType::WeaponS3, 1)));
        Fixture {
            rarities: vec![
                prob(Rarity::S5, 60, 74, 600),
                prob(Rarity::S4, 510, 9, 5100),
                prob(Rarity::S3, 9430, 0, 0),
            ],
            item_types: character_item_types(),
            pool,
            up: vec![
                up(Rarity::S5, 5000, &[PROMO]),
                up(Rarity::S4, 5000, &UP_FOURS),
            ],
            guarantees: Vec::new(),
            wish_max: 0,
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
        fixture.item_types[0] = prob(GachaItemType::AvatarS5, 5000, 0, 0);
        fixture
            .item_types
            .insert(1, prob(GachaItemType::WeaponS5, 5000, 0, 0));
        fixture
            .pool
            .push(pool_row(OTHER_FIVE_WEAPON, GachaItemType::WeaponS5, 1));
        fixture
    }

    fn weapon() -> Fixture {
        let mut pool: Vec<_> = UP_WEAPONS
            .iter()
            .chain([&OTHER_FIVE_WEAPON])
            .map(|&item| pool_row(item, GachaItemType::WeaponS5, 1))
            .collect();
        pool.push(pool_row(FOUR_WEAPON, GachaItemType::WeaponS4, 1));
        pool.extend(THREE_WEAPONS.map(|item| pool_row(item, GachaItemType::WeaponS3, 1)));
        Fixture {
            rarities: vec![
                prob(Rarity::S5, 70, 63, 700),
                prob(Rarity::S4, 600, 8, 6000),
                prob(Rarity::S3, 9330, 0, 0),
            ],
            item_types: vec![
                prob(GachaItemType::WeaponS5, 10_000, 0, 0),
                prob(GachaItemType::WeaponS4, 10_000, 0, 0),
                prob(GachaItemType::WeaponS3, 10_000, 0, 0),
            ],
            pool,
            up: vec![up(Rarity::S5, 7500, &UP_WEAPONS)],
            guarantees: Vec::new(),
            wish_max: 1,
            radiance: None,
        }
    }

    fn five_star_only(mut fixture: Fixture) -> Fixture {
        fixture.rarities = vec![prob(Rarity::S5, 10_000, 0, 0)];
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

    #[test]
    fn chance_stays_at_base_until_the_start_count() {
        let row = prob(Rarity::S5, 60, 74, 600);

        assert_eq!(chance(&row, 1), 60);
        assert_eq!(chance(&row, 74), 60);
    }

    #[test]
    fn chance_grows_by_inc_per_pull_after_start() {
        let row = prob(Rarity::S5, 60, 74, 600);

        assert_eq!(chance(&row, 75), 660);
        assert_eq!(chance(&row, 91), 60 + 600 * 17);
    }

    #[test]
    fn the_raised_rarity_chance_starts_on_the_start_count_pull() {
        let mut fixture = character();
        fixture.rarities = vec![
            prob(Rarity::S5, 0, 3, 10_000),
            prob(Rarity::S3, 10_000, 0, 0),
        ];
        let mut pity = PityState::default();

        let rarities: Vec<Rarity> = (0..3)
            .map(|_| roll_one(&fixture.tables(), &mut pity, &mut high).unwrap())
            .map(|pulled| pulled.item_type.rarity())
            .collect();

        assert_eq!(rarities, [Rarity::S3, Rarity::S3, Rarity::S5]);
    }

    #[test]
    fn the_raised_item_type_chance_starts_on_the_start_count_pull() {
        let mut fixture = character();
        fixture.rarities = vec![prob(Rarity::S4, 10_000, 0, 0)];
        fixture.up.clear();
        fixture.item_types = vec![
            prob(GachaItemType::AvatarS4, 0, 2, 10_000),
            prob(GachaItemType::WeaponS4, 10_000, 0, 0),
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
    fn the_last_rarity_takes_the_remainder_of_ten_thousand() {
        let mut fixture = character();
        fixture.rarities = vec![
            prob(Rarity::S5, 100, 0, 0),
            prob(Rarity::S4, 100, 0, 0),
            prob(Rarity::S3, 1, 0, 0),
        ];

        let mut pity = PityState::default();
        let pulled = roll(&fixture, &mut pity, &mut Script::new(&[9999, 0, 0]));

        assert_eq!(pulled.item_type.rarity(), Rarity::S3);
    }

    #[test]
    fn the_ninetieth_pull_without_a_five_star_is_a_five_star_when_every_draw_is_high() {
        let fixture = character();
        let mut pity = PityState::default();

        for pull in 1..90 {
            let pulled = roll_one(&fixture.tables(), &mut pity, &mut high).unwrap();
            assert_ne!(pulled.item_type.rarity(), Rarity::S5, "pull {pull}");
        }
        let ninetieth = roll_one(&fixture.tables(), &mut pity, &mut high).unwrap();

        assert_eq!(ninetieth.item_type.rarity(), Rarity::S5);
    }

    #[test]
    fn the_tenth_pull_without_a_four_star_is_a_four_star_when_every_draw_is_high() {
        let fixture = character();
        let mut pity = PityState::default();

        let first_nine: Vec<Rarity> = (0..9)
            .map(|_| roll_one(&fixture.tables(), &mut pity, &mut high).unwrap())
            .map(|pulled| pulled.item_type.rarity())
            .collect();
        let tenth = roll_one(&fixture.tables(), &mut pity, &mut high).unwrap();

        assert_eq!(first_nine, [Rarity::S3; 9]);
        assert_eq!(tenth.item_type.rarity(), Rarity::S4);
    }

    #[test]
    fn a_lost_up_makes_the_next_same_rarity_pull_a_guaranteed_up() {
        let mut fixture = five_star_only(character());
        fixture.radiance = None;
        let mut pity = PityState::default();
        let mut script = Script::new(&[0, 5000, 0, 0, 0, 0]);

        let lost = roll(&fixture, &mut pity, &mut script);
        let next = roll(&fixture, &mut pity, &mut script);

        assert_eq!(lost.up, UpResult::Lost);
        assert_eq!(pity.up_lost[&Rarity::S5], 0);
        assert_eq!((next.up, next.item), (UpResult::Guaranteed, PROMO));
        assert!(script.done());
    }

    #[test]
    fn a_won_up_picks_only_from_the_up_items() {
        let fixture = character();

        for index in 0..3 {
            let mut pity = PityState::default();
            let script = &mut Script::new(&[100, 0, index]);
            let pulled = roll(&fixture, &mut pity, script);

            assert_eq!(pulled.up, UpResult::Won);
            assert_eq!(pulled.item, UP_FOURS[index as usize]);
        }
    }

    #[test]
    fn a_lost_up_never_picks_an_up_item() {
        let fixture = character();

        for (type_draw, item_draw) in [(0, 0), (9999, 0)] {
            let mut pity = PityState::default();
            let script = &mut Script::new(&[100, 9999, type_draw, item_draw]);
            let pulled = roll(&fixture, &mut pity, script);

            assert_eq!(pulled.up, UpResult::Lost);
            assert!(!UP_FOURS.contains(&pulled.item), "{pulled:?}");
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
    fn a_wish_for_an_item_no_longer_up_is_not_granted() {
        let fixture = five_star_only(weapon());
        let mut pity = PityState {
            wish: Some(Wish {
                item: OTHER_FIVE_WEAPON,
                progress: 1,
            }),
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
        fixture.guarantees = vec![GuaranteeRule {
            id: 7,
            kind: GuaranteeKind::NCount,
            count: 90,
            rarity: Rarity::S5,
            reset: GuaranteeReset::Never,
        }];
        let mut pity = PityState::default();

        roll(&fixture, &mut pity, &mut Script::new(&[9999, 0, 0]));

        assert_eq!(pity.guarantees, BTreeMap::from([(7, 1)]));
    }

    #[test]
    fn the_wish_item_comes_when_progress_reaches_the_max() {
        let fixture = five_star_only(weapon());
        let mut pity = PityState {
            wish: Some(Wish {
                item: UP_WEAPONS[1],
                progress: 1,
            }),
            ..PityState::default()
        };
        let mut script = Script::new(&[0]);

        let pulled = roll(&fixture, &mut pity, &mut script);

        assert_eq!((pulled.up, pulled.item), (UpResult::Wished, UP_WEAPONS[1]));
        assert_eq!(pity.wish.unwrap().progress, 0);
        assert!(script.done());
    }

    #[test]
    fn getting_the_wish_item_resets_progress_and_other_five_stars_add_one() {
        let mut fixture = five_star_only(weapon());
        fixture.wish_max = 2;
        let wish = Wish {
            item: UP_WEAPONS[1],
            progress: 0,
        };
        let mut pity = PityState {
            wish: Some(wish),
            ..PityState::default()
        };
        let mut script = Script::new(&[0, 0, 0, 0, 0, 1]);

        let other = roll(&fixture, &mut pity, &mut script);
        let after_other = pity.wish.unwrap().progress;
        let wished = roll(&fixture, &mut pity, &mut script);

        assert_eq!(other.item, UP_WEAPONS[0]);
        assert_eq!(after_other, 1);
        assert_eq!(wished.item, UP_WEAPONS[1]);
        assert_eq!(pity.wish.unwrap().progress, 0);
    }

    #[test]
    fn a_specified_count_guarantee_fires_exactly_at_its_count() {
        let mut fixture = character();
        fixture.rarities = vec![
            prob(Rarity::S5, 0, 0, 0),
            prob(Rarity::S4, 0, 0, 0),
            prob(Rarity::S3, 10_000, 0, 0),
        ];
        fixture.guarantees = vec![GuaranteeRule {
            id: 1,
            kind: GuaranteeKind::SpecifiedCount,
            count: 10,
            rarity: Rarity::S4,
            reset: GuaranteeReset::Never,
        }];
        let mut pity = PityState::default();

        let rarities: Vec<Rarity> = (0..20)
            .map(|_| roll_one(&fixture.tables(), &mut pity, &mut high).unwrap())
            .map(|pulled| pulled.item_type.rarity())
            .collect();

        let fours: Vec<usize> = (0..20).filter(|&at| rarities[at] == Rarity::S4).collect();
        assert_eq!(fours, [9]);
    }

    #[test]
    fn a_scripted_sequence_gives_the_golden_ten_pull() {
        let fixture = character();
        let mut pity = PityState::default();
        let mut script = Script::new(&[
            9999, 0, 1, // S3, the second three-star weapon
            100, 4999, 2, // S4 up won
            9999, 0, 0, // S3
            30, 5000, 999, 0, // S5 lost, then radiance
            59, 7000, 1000, 0, 1, // S5 lost
            10, 0, // S5 guaranteed
            500, 5000, 7500, 0, // S4 lost to the weapon
            200, 0, // S4 guaranteed
            9999, 0, 1, // S3
            9999, 0, 0, // S3
        ]);

        let pulls: Vec<Pulled> = (0..10)
            .map(|_| roll(&fixture, &mut pity, &mut script))
            .collect();

        let pulled = |item, item_type, up| Pulled {
            item,
            item_type,
            up,
        };
        let golden = [
            pulled(THREE_WEAPONS[1], GachaItemType::WeaponS3, UpResult::NoUp),
            pulled(UP_FOURS[2], GachaItemType::AvatarS4, UpResult::Won),
            pulled(THREE_WEAPONS[0], GachaItemType::WeaponS3, UpResult::NoUp),
            pulled(PROMO, GachaItemType::AvatarS5, UpResult::Radiance),
            pulled(STANDARD_FIVE[1], GachaItemType::AvatarS5, UpResult::Lost),
            pulled(PROMO, GachaItemType::AvatarS5, UpResult::Guaranteed),
            pulled(FOUR_WEAPON, GachaItemType::WeaponS4, UpResult::Lost),
            pulled(UP_FOURS[0], GachaItemType::AvatarS4, UpResult::Guaranteed),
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
        let fixture = five_star_only(character());
        let mut pity = PityState::default();

        let low = roll(&fixture, &mut pity, &mut Script::new(&[0, 5000, 999, 0]));
        let mut pity = PityState::default();
        let missed = roll(
            &fixture,
            &mut pity,
            &mut Script::new(&[0, 5000, 1000, 0, 0]),
        );

        assert_eq!((low.up, low.item), (UpResult::Radiance, PROMO));
        assert_eq!(missed.up, UpResult::Lost);
    }

    #[test]
    fn radiance_resets_the_streak_and_a_loss_raises_it() {
        let mut fixture = five_star_only(character());
        fixture.radiance.as_mut().unwrap().chance_by_streak = vec![0, 0, 10_000];
        let mut pity = PityState::default();
        let mut script = Script::new(&[
            0, 5000, 0, 0, 0, // lost, streak 1
            0, 0, // guaranteed
            0, 5000, 0, 0, 0, // lost, streak 2
            0, 0, // guaranteed
            0, 5000, 0, 0, // radiance at streak 2
        ]);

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
        let mut fixture = five_star_only(character());
        fixture.radiance = None;
        let mut pity = PityState::default();
        let mut script = Script::new(&[0, 5000, 0, 0]);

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
