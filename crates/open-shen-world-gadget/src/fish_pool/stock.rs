//! The pure half of a pool's fish refresh and fish selection.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_resources::{FishPoolRow, FishStockRow, FishStockType, Table};

use super::{FishPoolSave, FishStock};

/// Every other hour is a night hour.
const DAY_HOURS: std::ops::RangeInclusive<u32> = 6..=17;

/// A fish of the pool in its refresh: hooked fish (bite or QTE) stay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct LiveFish {
    pub(super) entity: Entity,
    pub(super) fish_id: u32,
    pub(super) hooked: bool,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct RefreshPlan {
    pub(super) leave: Vec<Entity>,
    /// Fish id to the count to spawn.
    pub(super) add: BTreeMap<u32, u32>,
}

/// Whether the stock is valid at the scene owner's game hour.
fn valid_stock(stock_type: FishStockType, hour: u32) -> bool {
    match stock_type {
        FishStockType::Any => true,
        FishStockType::Day => DAY_HOURS.contains(&hour),
        FishStockType::Night => !DAY_HOURS.contains(&hour),
        FishStockType::None => false,
    }
}

/// Plans a refresh: which fish leave and which spawn, owing and spending stock.
pub(super) fn plan_refresh(
    row: &FishPoolRow,
    stocks: &Table<FishStockRow>,
    hour: u32,
    save: &mut FishPoolSave,
    live: &[LiveFish],
    below: &mut impl FnMut(u32) -> u32,
) -> RefreshPlan {
    let valid = valid_stocks(row, stocks, hour);
    let mut refill = Refill {
        owed: owed_fish(&valid, stocks, save),
        plan: RefreshPlan::default(),
        cur: 0,
    };
    let (kept, staying) = refill.keep_live(live);

    refill.top_up_guaranteed(row, stocks, &valid, &kept, save, below);
    refill.trim_and_refill(row, stocks, &valid, &staying, save, below);
    refill.plan.add.retain(|_, count| *count != 0);

    refill.plan
}

/// The pool's stocks that are in season at the hour.
fn valid_stocks(row: &FishPoolRow, stocks: &Table<FishStockRow>, hour: u32) -> BTreeSet<u32> {
    let stock_ids: BTreeSet<u32> = row
        .stock_list
        .iter()
        .chain(row.stock_guarantee.keys())
        .copied()
        .collect();

    stock_ids
        .into_iter()
        .filter(|id| {
            stocks
                .get(*id)
                .is_some_and(|stock| valid_stock(stock.stock_type, hour))
        })
        .collect()
}

/// The fish the cache owes, among those of the valid stocks.
fn owed_fish(
    valid: &BTreeSet<u32>,
    stocks: &Table<FishStockRow>,
    save: &FishPoolSave,
) -> BTreeMap<u32, u32> {
    let valid_fish: BTreeSet<u32> = valid
        .iter()
        .filter_map(|id| stocks.get(*id))
        .flat_map(|stock| stock.fish_weight.keys().copied())
        .collect();

    save.cached
        .iter()
        .filter(|(fish_id, _)| valid_fish.contains(fish_id))
        .map(|(fish_id, count)| (*fish_id, *count))
        .collect()
}

/// A refresh in progress: the fish still owed, the plan so far and the fish count it leads to.
struct Refill {
    owed: BTreeMap<u32, u32>,
    plan: RefreshPlan,
    cur: u32,
}

impl Refill {
    /// Keeps the live fish the cache or a hook holds and drops the rest.
    ///
    /// Answers the kept count per fish id and the fish that stay.
    fn keep_live(&mut self, live: &[LiveFish]) -> (BTreeMap<u32, u32>, Vec<LiveFish>) {
        let mut kept: BTreeMap<u32, u32> = BTreeMap::new();
        let mut staying = Vec::new();
        for fish in live {
            match self.owed.get_mut(&fish.fish_id) {
                Some(count) if *count > 0 => *count -= 1,
                _ if fish.hooked => {}
                _ => {
                    self.plan.leave.push(fish.entity);
                    continue;
                }
            }

            *kept.entry(fish.fish_id).or_default() += 1;
            staying.push(*fish);
        }

        self.cur = kept.values().sum();

        (kept, staying)
    }

    /// Tops up each guaranteed stock from the owed fish, then from fresh draws.
    fn top_up_guaranteed(
        &mut self,
        row: &FishPoolRow,
        stocks: &Table<FishStockRow>,
        valid: &BTreeSet<u32>,
        kept: &BTreeMap<u32, u32>,
        save: &mut FishPoolSave,
        below: &mut impl FnMut(u32) -> u32,
    ) {
        for (&stock_id, &wanted) in &row.stock_guarantee {
            let Some(stock) = stocks.get(stock_id).filter(|_| valid.contains(&stock_id)) else {
                continue;
            };

            let mut have: u32 = stock
                .fish_weight
                .keys()
                .filter_map(|fish_id| kept.get(fish_id))
                .sum();
            if have >= wanted {
                continue;
            }

            for fish_id in stock.fish_weight.keys() {
                let Some(count) = self.owed.get_mut(fish_id) else {
                    continue;
                };

                // Subtracts the wrong way round, so this wraps and takes every owed fish.
                let taken = have.wrapping_sub(wanted).min(*count);
                *count -= taken;
                *self.plan.add.entry(*fish_id).or_default() += taken;
                have += taken;
                self.cur += taken;
                if have >= wanted {
                    break;
                }
            }

            if have < wanted {
                for fish_id in draw(&stock.fish_weight, wanted - have, below) {
                    *self.plan.add.entry(fish_id).or_default() += 1;
                    *save.cached.entry(fish_id).or_default() += 1;
                    self.cur += 1;
                }
            }
        }
    }

    /// Trims to the pool's cap, then refills with the owed and drawn fish.
    fn trim_and_refill(
        &mut self,
        row: &FishPoolRow,
        stocks: &Table<FishStockRow>,
        valid: &BTreeSet<u32>,
        staying: &[LiveFish],
        save: &mut FishPoolSave,
        below: &mut impl FnMut(u32) -> u32,
    ) {
        for fish in staying {
            if self.cur <= row.max_num {
                break;
            }

            if fish.fish_id == 0 || !fish.hooked {
                self.plan.leave.push(fish.entity);
                self.cur -= 1;
            }
        }

        for (&fish_id, &count) in &self.owed {
            if self.cur >= row.max_num {
                break;
            }

            let taken = (row.max_num - self.cur).min(count);
            *self.plan.add.entry(fish_id).or_default() += taken;
            self.cur += taken;
        }

        if row.max_num > self.cur {
            for fish_id in select_fish(row, stocks, valid, row.max_num - self.cur, save, below) {
                *self.plan.add.entry(fish_id).or_default() += 1;
            }
        }
    }
}

/// Selects the fish per stock type, within that type's stock.
fn select_fish(
    row: &FishPoolRow,
    stocks: &Table<FishStockRow>,
    valid: &BTreeSet<u32>,
    wanted: u32,
    save: &mut FishPoolSave,
    below: &mut impl FnMut(u32) -> u32,
) -> Vec<u32> {
    if wanted == 0 {
        return Vec::new();
    }

    let mut by_type: BTreeMap<FishStockType, BTreeMap<u32, u32>> = BTreeMap::new();
    for stock in row
        .stock_list
        .iter()
        .filter(|id| valid.contains(id))
        .filter_map(|id| stocks.get(*id))
    {
        let weights = by_type.entry(stock.stock_type).or_default();
        for (&fish_id, &weight) in &stock.fish_weight {
            *weights.entry(fish_id).or_default() += weight;
        }

        save.stocks.entry(stock.stock_type).or_insert_with(|| {
            let limit = row
                .stock_limit_list
                .iter()
                .find(|limit| limit.stock_type == stock.stock_type);
            let max_num = limit.map_or(0, |limit| {
                let span = limit.max_num.saturating_sub(limit.min_num);
                limit.min_num + below(span + 1)
            });

            FishStock { gen_num: 0, max_num }
        });
    }

    let mut left = wanted;
    let mut picked = Vec::new();
    for (stock_type, weights) in &by_type {
        let Some(stock) = save.stocks.get_mut(stock_type) else {
            continue;
        };

        let take = stock.left(left);
        if take == 0 {
            continue;
        }

        let drawn = draw(weights, take, below);
        let count = u32::try_from(drawn.len()).unwrap_or(u32::MAX);
        left = left.saturating_sub(count);
        stock.gen_num += count;
        picked.extend(drawn);
        // Owes every pick so far again for each type, not only this type's.
        for fish_id in &picked {
            *save.cached.entry(*fish_id).or_default() += 1;
        }
    }

    picked
}

/// Draws `count` fish by weight, with replacement.
fn draw(weights: &BTreeMap<u32, u32>, count: u32, below: &mut impl FnMut(u32) -> u32) -> Vec<u32> {
    let total: u32 = weights.values().sum();
    if total == 0 {
        return Vec::new();
    }

    let mut drawn = Vec::new();
    for _ in 0..count {
        let mut roll = below(total);
        for (&fish_id, &weight) in weights {
            if roll < weight {
                drawn.push(fish_id);
                break;
            }
            roll -= weight;
        }
    }

    drawn
}

#[cfg(test)]
mod tests {
    use open_shen_resources::FishStockLimit;

    use super::*;

    fn stock(id: u32, stock_type: FishStockType, weights: &[(u32, u32)]) -> FishStockRow {
        FishStockRow {
            id,
            stock_type,
            fish_weight: weights.iter().copied().collect(),
        }
    }

    fn stocks(rows: Vec<FishStockRow>) -> Table<FishStockRow> {
        Table::from_rows("FishStockExcelConfigData.json", rows).unwrap()
    }

    fn pool(max_num: u32, stock_list: &[u32]) -> FishPoolRow {
        FishPoolRow {
            id: 10001,
            max_num,
            stock_list: stock_list.to_vec(),
            ..FishPoolRow::default()
        }
    }

    fn live(world: &mut World, fish: &[(u32, bool)]) -> Vec<LiveFish> {
        fish.iter()
            .map(|&(fish_id, hooked)| LiveFish {
                entity: world.spawn_empty().id(),
                fish_id,
                hooked,
            })
            .collect()
    }

    /// Rolls 0 every time: the first fish of a weight map, a stock limit's minimum.
    fn lowest(_: u32) -> u32 {
        0
    }

    #[test]
    fn a_day_stock_is_valid_from_six_to_seventeen_and_a_night_stock_otherwise() {
        assert!(valid_stock(FishStockType::Day, 6) && valid_stock(FishStockType::Day, 17));
        assert!(!valid_stock(FishStockType::Day, 5) && !valid_stock(FishStockType::Day, 18));
        assert!(valid_stock(FishStockType::Night, 18) && valid_stock(FishStockType::Night, 5));
        assert!(!valid_stock(FishStockType::Night, 12));
        assert!(valid_stock(FishStockType::Any, 0));
        assert!(!valid_stock(FishStockType::None, 12));
    }

    #[test]
    fn select_fish_draws_per_type_within_its_stock_and_owes_every_pick_so_far_again() {
        let table = stocks(vec![
            stock(1, FishStockType::Day, &[(11, 1)]),
            stock(2, FishStockType::Night, &[(22, 1)]),
            stock(3, FishStockType::Any, &[(33, 1)]),
        ]);
        let mut row = pool(5, &[1, 2, 3]);
        row.stock_limit_list = vec![FishStockLimit {
            stock_type: FishStockType::Any,
            min_num: 2,
            max_num: 2,
        }];

        let valid = BTreeSet::from([1, 3]);
        let mut save = FishPoolSave::default();

        let picked = select_fish(&row, &table, &valid, 5, &mut save, &mut lowest);

        assert_eq!(picked, [33, 33, 11, 11, 11]);
        let any = FishStock { gen_num: 2, max_num: 2 };
        let day = FishStock { gen_num: 3, max_num: 0 };
        assert_eq!(
            save.stocks,
            BTreeMap::from([(FishStockType::Any, any), (FishStockType::Day, day)])
        );
        assert_eq!(save.cached, BTreeMap::from([(11, 3), (33, 4)]));
    }

    #[test]
    fn a_refresh_keeps_owed_and_hooked_fish_and_lets_the_rest_go() {
        let mut world = World::new();
        let table = stocks(vec![stock(1, FishStockType::Any, &[(11, 1), (12, 1)])]);
        let row = pool(2, &[1]);
        let mut save = FishPoolSave {
            cached: BTreeMap::from([(11, 1), (99, 4)]),
            ..FishPoolSave::default()
        };

        let fish = live(
            &mut world,
            &[(11, false), (11, false), (12, true), (12, false)],
        );

        let plan = plan_refresh(&row, &table, 12, &mut save, &fish, &mut lowest);

        assert_eq!(plan.leave, [fish[1].entity, fish[3].entity]);
        assert!(plan.add.is_empty());
    }

    #[test]
    fn a_guarantee_takes_every_owed_fish_of_its_stock_then_draws_the_rest() {
        let mut world = World::new();
        let table = stocks(vec![
            stock(1, FishStockType::Any, &[(11, 1)]),
            stock(9, FishStockType::Any, &[(91, 1), (92, 1)]),
        ]);
        let mut row = pool(4, &[1]);
        row.stock_guarantee = BTreeMap::from([(9, 3)]);
        let mut save = FishPoolSave {
            cached: BTreeMap::from([(91, 2)]),
            ..FishPoolSave::default()
        };

        let fish = live(&mut world, &[(91, false)]);

        let plan = plan_refresh(&row, &table, 12, &mut save, &fish, &mut lowest);

        // One owed 91 stays, the other spawns, a third is drawn, then stock 1 fills the max.
        assert!(plan.leave.is_empty());
        assert_eq!(plan.add, BTreeMap::from([(11, 1), (91, 2)]));
        assert_eq!(save.cached, BTreeMap::from([(11, 1), (91, 3)]));
    }

    #[test]
    fn a_short_guarantee_draws_from_its_stock_and_owes_the_draws() {
        let table = stocks(vec![stock(9, FishStockType::Any, &[(91, 1)])]);
        let mut row = pool(5, &[]);
        row.stock_guarantee = BTreeMap::from([(9, 2)]);
        let mut save = FishPoolSave::default();

        let plan = plan_refresh(&row, &table, 12, &mut save, &[], &mut lowest);

        assert_eq!(plan.add, BTreeMap::from([(91, 2)]));
        assert_eq!(save.cached, BTreeMap::from([(91, 2)]));
    }

    #[test]
    fn a_refresh_over_the_pool_max_lets_unhooked_fish_go_first() {
        let mut world = World::new();
        let table = stocks(vec![stock(1, FishStockType::Any, &[(11, 1)])]);
        let row = pool(1, &[1]);
        let mut save = FishPoolSave {
            cached: BTreeMap::from([(11, 3)]),
            ..FishPoolSave::default()
        };

        let fish = live(&mut world, &[(11, true), (11, false), (11, false)]);

        let plan = plan_refresh(&row, &table, 12, &mut save, &fish, &mut lowest);

        assert_eq!(plan.leave, [fish[1].entity, fish[2].entity]);
        assert!(plan.add.is_empty());
    }

    #[test]
    fn a_refresh_fills_from_owed_fish_then_selects_up_to_the_max() {
        let table = stocks(vec![stock(1, FishStockType::Day, &[(11, 1)])]);
        let row = pool(3, &[1]);
        let mut save = FishPoolSave {
            cached: BTreeMap::from([(11, 1)]),
            ..FishPoolSave::default()
        };

        let plan = plan_refresh(&row, &table, 12, &mut save, &[], &mut lowest);
        assert_eq!(plan.add, BTreeMap::from([(11, 3)]));
        assert_eq!(save.cached, BTreeMap::from([(11, 3)]));

        let mut night = FishPoolSave::default();
        let plan = plan_refresh(&row, &table, 22, &mut night, &[], &mut lowest);
        assert!(plan.add.is_empty());
    }
}
