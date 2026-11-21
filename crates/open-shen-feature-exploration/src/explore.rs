//! Area exploration points, official `SceneAreaComp` and `Area` of the owner's big world.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{GetAreaExplorePointReq, GetAreaExplorePointRsp};
use open_shen_resources::ExplorationTables;

use crate::CityId;

/// Level 1 area id to its points; an area has a record once it earned any, as official `getArea`.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct AreaExplore(pub BTreeMap<u32, AreaPoints>);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AreaPoints {
    pub points: u32,
    /// Official `explore_num`: how many events added points.
    pub events: u32,
}

/// Official `Area::addExplorePoint`; zero points add nothing, not even the event count.
pub fn add_points(world: &mut World, owner: Entity, area_id: u32, points: u32) {
    if points == 0 {
        return;
    }

    let mut entity = world.entity_mut(owner);
    let mut explore = entity.entry::<AreaExplore>().or_default().into_mut();
    let area = explore.0.entry(area_id).or_default();
    area.points = area.points.saturating_add(points);
    area.events = area.events.saturating_add(1);
}

pub fn area_points(world: &World, owner: Entity, area_id: u32) -> Option<u32> {
    let explore = world.get::<AreaExplore>(owner)?;
    explore.0.get(&area_id).map(|area| area.points)
}

/// Official `CityReputation::calculateCityExplorePercent` over the player's own world.
pub fn city_explore_percent(world: &World, player: Entity, city: CityId) -> u32 {
    let data = world.resource::<GameData>().0.clone();
    let tables = data.exploration();
    let Some(row) = tables.reputation_cities.get(city.0) else {
        return 0;
    };
    let empty = AreaExplore::default();
    let explore = world.get::<AreaExplore>(player).unwrap_or(&empty);

    percent(tables, explore, &row.explore_area_vec)
}

/// The first area's `reputationRatio` decides the formula for the whole city, as official.
pub(crate) fn percent(tables: &ExplorationTables, explore: &AreaExplore, areas: &[u32]) -> u32 {
    let sectional = areas
        .first()
        .and_then(|area| tables.explore_totals.get(*area))
        .is_some_and(|total| total.reputation_ratio != 0.0);
    if sectional {
        sectional_percent(tables, explore, areas)
    } else {
        pooled_percent(tables, explore, areas)
    }
}

/// Each area's own percent, truncated, weighted by its ratio and truncated again.
fn sectional_percent(tables: &ExplorationTables, explore: &AreaExplore, areas: &[u32]) -> u32 {
    let mut sum = 0u32;
    for area in areas {
        let Some(total) = tables.explore_totals.get(*area) else {
            continue;
        };
        let Some(record) = explore.0.get(area) else {
            continue;
        };
        if total.total_exp == 0 || total.reputation_ratio == 0.0 {
            continue;
        }
        let area_percent = record.points.saturating_mul(100) as f32 / total.total_exp as f32;
        sum = sum.saturating_add((area_percent * total.reputation_ratio) as u32);
    }

    sum.min(100)
}

fn pooled_percent(tables: &ExplorationTables, explore: &AreaExplore, areas: &[u32]) -> u32 {
    let mut limit = 0u64;
    let mut sum = 0u64;
    for area in areas {
        let Some(total) = tables.explore_totals.get(*area) else {
            continue;
        };
        limit += u64::from(total.total_exp);
        sum += explore
            .0
            .get(area)
            .map_or(0, |record| u64::from(record.points));
    }
    if limit == 0 {
        return 0;
    }

    (sum * 100 / limit).min(100) as u32
}

/// Official `onGetAreaExplorePointReq`: the world owner's raw points of the areas it has.
pub(crate) fn on_get_area_explore_point(
    world: &mut World,
    ctx: &HandlerCtx,
    req: GetAreaExplorePointReq,
) -> GetAreaExplorePointRsp {
    let mut rsp = GetAreaExplorePointRsp::default();
    let Some(owner) = records_owner(world, ctx.player) else {
        return rsp;
    };
    for area_id in req.area_id_list {
        if let Some(points) = area_points(world, owner, area_id) {
            rsp.area_id_list.push(area_id);
            rsp.explore_point_list.push(points);
        }
    }

    rsp
}

/// The big world's owner; in a home world only the owner, whose records came along.
fn records_owner(world: &World, player: Entity) -> Option<Entity> {
    let owner = *world.resource::<WorldOwner>();
    let entity = world.resource::<PlayerIndex>().get(owner.uid)?;
    if owner.kind == WorldKind::Home && entity != player {
        return None;
    }

    Some(entity)
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{ExploreAreaTotalRow, Table};

    use super::*;
    use crate::testing::*;

    fn total(area_id: u32, total_exp: u32, reputation_ratio: f32) -> ExploreAreaTotalRow {
        ExploreAreaTotalRow {
            area_id,
            total_exp,
            reputation_ratio,
        }
    }

    fn tables(totals: Vec<ExploreAreaTotalRow>) -> ExplorationTables {
        ExplorationTables {
            explore_totals: Table::from_rows("totals", totals).unwrap(),
            ..ExplorationTables::default()
        }
    }

    fn explore(points: &[(u32, u32)]) -> AreaExplore {
        let areas = points.iter().map(|&(area, points)| {
            let record = AreaPoints { points, events: 1 };
            (area, record)
        });
        AreaExplore(areas.collect())
    }

    #[test]
    fn points_add_up_per_area_and_zero_adds_nothing() {
        let mut harness = Harness::new();
        let player = harness.player;

        add_points(&mut harness.world, player, 1, 10);
        add_points(&mut harness.world, player, 1, 5);
        add_points(&mut harness.world, player, 2, 0);

        let explore = harness.world.get::<AreaExplore>(player).unwrap();
        assert_eq!(
            explore.0[&1],
            AreaPoints {
                points: 15,
                events: 2
            }
        );
        assert!(!explore.0.contains_key(&2));
    }

    #[test]
    fn a_pooled_city_divides_its_points_by_every_area_total() {
        let tables = tables(vec![total(1, 100, 0.0), total(2, 50, 0.0)]);

        assert_eq!(percent(&tables, &explore(&[(1, 30)]), &[1, 2]), 20);
        assert_eq!(percent(&tables, &explore(&[(1, 30), (2, 14)]), &[1, 2]), 29);
        assert_eq!(percent(&tables, &explore(&[(1, 900)]), &[1, 2]), 100);
        assert_eq!(percent(&tables, &explore(&[(1, 30)]), &[7]), 0);
    }

    #[test]
    fn a_sectional_city_weights_each_area_percent_by_its_ratio() {
        let tables = tables(vec![total(11, 333, 0.23), total(12, 247, 0.17)]);
        let points = explore(&[(11, 333), (12, 100)]);

        // 100% of 11 at 0.23 is 23; 40.48% of 12 at 0.17 truncates to 6.
        assert_eq!(percent(&tables, &points, &[11, 12]), 29);
        assert_eq!(percent(&tables, &explore(&[(12, 100)]), &[11, 12]), 6);
    }

    #[test]
    fn the_explore_point_request_answers_only_areas_with_points() {
        let mut harness = Harness::new();
        let player = harness.player;
        add_points(&mut harness.world, player, 2, 12);

        let req = GetAreaExplorePointReq {
            area_id_list: vec![1, 2],
            ..GetAreaExplorePointReq::default()
        };
        let rsp = harness.call(on_get_area_explore_point, req);

        assert_eq!(rsp.area_id_list, [2]);
        assert_eq!(rsp.explore_point_list, [12]);
        assert_eq!(rsp.retcode, 0);
    }

    #[test]
    fn the_city_percent_reads_the_players_own_points() {
        let mut harness = Harness::new();
        let player = harness.player;
        add_points(&mut harness.world, player, AREA_1, 25);

        let percent = city_explore_percent(&harness.world, player, CityId(CITY));

        assert_eq!(percent, 20);
    }
}
