//! Official `TreasureMapActivity`, reduced to the spot tokens and bonus solutions it draws at start.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_resources::{NewActivityType, TreasureMapRegionRow, TreasureMapTables};
use open_shen_types::GroupId;

use crate::dungeon_context::opening_of_type;
use crate::ids::ActivityId;
use crate::kind::ActivityKind;
use crate::proto::TreasureMapDetailBin;
use crate::record::{read_detail, write_detail};

pub(crate) const KIND: ActivityKind = ActivityKind {
    on_start,
    ..ActivityKind::base(NewActivityType::TreasureMap)
};

/// The misc drop roll is out of this, official `RandomUtils::rand(1, 10000)`.
const MISC_DROP_ROLL: u32 = 10_000;

/// What official `queryGeneralRewardAddTokens` pays a spot group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpotReward {
    pub tokens: u32,
    pub misc_drop: Option<u32>,
}

/// Official `findOpenningActivity<TreasureMapActivity>`.
pub fn opening_treasure_map(world: &World, player: Entity) -> Option<ActivityId> {
    opening_of_type(world, player, NewActivityType::TreasureMap).map(|(activity, _)| activity)
}

/// Official `getBonusTreasureMapSolution`: `None` for a group no solution was drawn for.
pub fn bonus_solution(
    world: &World,
    player: Entity,
    activity: ActivityId,
    group: GroupId,
) -> Option<Vec<u32>> {
    let detail = read_detail::<TreasureMapDetailBin>(world, player, activity)?;
    let solution_id = detail.bonus_solutions.get(&group.0)?;
    let data = world.resource::<GameData>().0.clone();
    let row = data
        .activity()
        .treasure_map
        .bonus_solutions
        .get(*solution_id)?;

    Some(row.solution.clone())
}

/// `None` for a group the start gave no tokens; the misc drop is rolled on each call, as official.
pub fn spot_reward(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    group: GroupId,
) -> Option<SpotReward> {
    let detail = read_detail::<TreasureMapDetailBin>(world, player, activity)?;
    let tokens = *detail.spot_tokens.get(&group.0)?;
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().treasure_map;
    let region = tables
        .regions
        .iter()
        .find(|row| row.group_list.contains(&group));
    let roll = world.resource_mut::<WorldRng>().below(MISC_DROP_ROLL) + 1;

    Some(SpotReward {
        tokens,
        misc_drop: region.and_then(|region| misc_drop(region, tokens, roll)),
    })
}

/// Official `initAllRegionGroups` without the mp groups and fragments.
fn on_start(world: &mut World, player: Entity, activity: ActivityId) {
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().treasure_map;
    let mut rng = world.resource_mut::<WorldRng>();
    let mut below = |bound: u32| rng.below(bound);
    let detail = TreasureMapDetailBin {
        spot_tokens: draw_spot_tokens(tables, &mut below),
        bonus_solutions: draw_bonus_solutions(tables, &mut below),
        ..TreasureMapDetailBin::default()
    };

    write_detail(world, player, activity, &detail);
}

/// Each region's `sum(spot_num_list)` distinct groups in drawn order, tier by tier.
pub(crate) fn draw_spot_tokens(
    tables: &TreasureMapTables,
    below: &mut dyn FnMut(u32) -> u32,
) -> BTreeMap<u32, u32> {
    let mut tokens = BTreeMap::new();
    for region in tables.regions.iter() {
        let needed: u32 = region.spot_num_list.iter().sum();
        let drawn = draw_distinct(&region.group_list, needed, below);
        let mut drawn = drawn.into_iter();
        let tiers = region.spot_num_list.iter().zip(&region.token_num_list);
        for (&spots, &token_num) in tiers {
            for group in drawn.by_ref().take(spots as usize) {
                tokens.insert(group.0, token_num);
            }
        }
    }
    tokens
}

/// One distinct solution per bonus spot, by bonus id; spots past the solutions get none.
pub(crate) fn draw_bonus_solutions(
    tables: &TreasureMapTables,
    below: &mut dyn FnMut(u32) -> u32,
) -> BTreeMap<u32, u32> {
    let ids: Vec<u32> = tables.bonus_solutions.iter().map(|row| row.id).collect();
    let wanted = u32::try_from(tables.bonus_regions.len()).unwrap_or(u32::MAX);
    let drawn = draw_distinct(&ids, wanted, below);

    let spots = tables.bonus_regions.iter();
    spots
        .zip(drawn)
        .map(|(spot, id)| (spot.group_id.0, id))
        .collect()
}

/// The tier whose token count is `tokens` drops its misc drop when `roll` is at most its chance.
fn misc_drop(region: &TreasureMapRegionRow, tokens: u32, roll: u32) -> Option<u32> {
    let mut tiers = region
        .token_num_list
        .iter()
        .zip(&region.misc_drop_prob_list);
    let (_, &chance) = tiers.find(|(tier, _)| **tier == tokens)?;

    (roll <= chance).then_some(region.misc_drop_id)
}

/// Up to `count` items of `items`, distinct, in drawn order.
fn draw_distinct<T: Copy>(items: &[T], count: u32, below: &mut dyn FnMut(u32) -> u32) -> Vec<T> {
    let mut left = items.to_vec();
    let mut drawn = Vec::new();
    while !left.is_empty() && drawn.len() < count as usize {
        let bound = u32::try_from(left.len()).unwrap_or(u32::MAX);
        let index = below(bound) as usize;
        drawn.push(left.swap_remove(index));
    }
    drawn
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{BonusTreasureSolutionRow, Table, TreasureMapBonusRegionRow};

    use super::*;
    use crate::testing::*;

    fn region(groups: &[u32]) -> TreasureMapRegionRow {
        TreasureMapRegionRow {
            id: 1,
            group_list: groups.iter().copied().map(GroupId).collect(),
            spot_num_list: vec![1, 2],
            token_num_list: vec![20, 8],
            misc_drop_id: 200_020_004,
            misc_drop_prob_list: vec![250, 2500],
        }
    }

    #[test]
    fn spot_tokens_split_by_tier_over_distinct_groups() {
        let tables = TreasureMapTables {
            regions: Table::from_rows("regions", vec![region(&[1, 2, 3, 4])]).unwrap(),
            ..TreasureMapTables::default()
        };
        let mut first = |_: u32| 0;

        let tokens = draw_spot_tokens(&tables, &mut first);

        // Index 0 then swap_remove's tail each time: 1, 4, 3.
        assert_eq!(tokens, BTreeMap::from([(1, 20), (4, 8), (3, 8)]));
    }

    #[test]
    fn bonus_solutions_are_distinct_and_keyed_by_group() {
        let spot = |id, group| TreasureMapBonusRegionRow {
            id,
            group_id: GroupId(group),
        };
        let solution = |id| BonusTreasureSolutionRow {
            id,
            solution: vec![id],
        };
        let spots = vec![spot(1, 70), spot(2, 71), spot(3, 72)];
        let tables = TreasureMapTables {
            bonus_regions: Table::from_rows("spots", spots).unwrap(),
            bonus_solutions: Table::from_rows("solutions", vec![solution(5), solution(6)]).unwrap(),
            ..TreasureMapTables::default()
        };
        let mut last = |bound: u32| bound - 1;

        let drawn = draw_bonus_solutions(&tables, &mut last);

        assert_eq!(drawn, BTreeMap::from([(70, 6), (71, 5)]));
    }

    #[test]
    fn a_spot_rolls_its_tier_misc_drop() {
        let row = region(&[1, 2, 3]);

        assert_eq!(misc_drop(&row, 8, 2500), Some(200_020_004));
        assert_eq!(misc_drop(&row, 8, 2501), None);
        assert_eq!(misc_drop(&row, 20, 251), None);
        assert_eq!(misc_drop(&row, 5, 1), None);
    }

    #[test]
    fn the_start_draws_the_tokens_and_solutions_a_spot_then_reads() {
        let mut harness = Harness::open(TREASURE_MAP);
        let player = harness.player;
        let activity = opening_treasure_map(&harness.world, player).unwrap();
        assert_eq!(activity, ActivityId(TREASURE_MAP));

        let solution = bonus_solution(&harness.world, player, activity, TREASURE_BONUS_GROUP);
        assert_eq!(solution, Some(TREASURE_SOLUTION.to_vec()));
        assert_eq!(
            bonus_solution(&harness.world, player, activity, GroupId(1)),
            None
        );

        let reward = spot_reward(&mut harness.world, player, activity, TREASURE_SPOT_GROUP);
        assert_eq!(
            reward.map(|reward| reward.tokens),
            Some(TREASURE_SPOT_TOKENS)
        );
        assert_eq!(
            spot_reward(&mut harness.world, player, activity, GroupId(1)),
            None
        );
    }
}
