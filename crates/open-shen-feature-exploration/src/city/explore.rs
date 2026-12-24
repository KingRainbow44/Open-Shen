//! Area exploration points of the owner's big world.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
use open_shen_player_core::item::ActionReason;
use open_shen_player_core::scene_progress;
use open_shen_player_core::team::facts::WorldFacts;
use open_shen_proto::game::{
    ActionReasonType, GetAreaExplorePointReq, GetAreaExplorePointRsp,
    GetMultiAreaExplorePercentReq, GetMultiAreaExplorePercentRsp,
};
use open_shen_resources::{
    ExplorationTables, ResourcePack, ScenePoint, ScenePointKind, TransPointType,
};
use open_shen_types::{ConfigId, GroupId, ItemId, ItemLimitType, PointId, RewardId, SceneId, Uid};

use crate::events::NotifyTransPointGroup;
use crate::{CityId, reward};

/// Matched by name: 7.2 has no other explore const.
const UNLOCK_POINT_CONST: &str = "CONST_VALUE_EXPLORE";

/// Level 1 area id to its points.
///
/// An area has a record once it earned any.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct AreaExplore(pub BTreeMap<u32, AreaPoints>);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AreaPoints {
    pub points: u32,
    /// How many events added points.
    pub events: u32,
    /// Waypoints already paid.
    pub unlocked_points: BTreeSet<PointId>,
    /// Temple gadgets already paid.
    pub temples: BTreeSet<(GroupId, ConfigId)>,
}

/// What an area pays for only once.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaidOnce {
    Waypoint(PointId),
    Temple(GroupId, ConfigId),
}

/// Adds points to an area.
///
/// Zero points add nothing, not even the event count.
pub fn add_points(world: &mut World, owner: Entity, area_id: u32, points: u32) {
    if points == 0 {
        return;
    }

    let mut entity = world.entity_mut(owner);
    let mut explore = entity.entry::<AreaExplore>().or_default().into_mut();
    let area = explore.0.entry(area_id).or_default();
    area.points = area.points.saturating_add(points);
    area.events = area.events.saturating_add(1);

    crate::watchers::on_explore_points_added(world, owner);
}

/// Adds a waypoint's or temple's points once.
///
/// False if already paid or worth 0.
pub fn add_points_once(
    world: &mut World,
    owner: Entity,
    area_id: u32,
    points: u32,
    once: PaidOnce,
) -> bool {
    let paid = world
        .get::<AreaExplore>(owner)
        .and_then(|explore| explore.0.get(&area_id))
        .is_some_and(|area| match once {
            PaidOnce::Waypoint(point) => area.unlocked_points.contains(&point),
            PaidOnce::Temple(group, config) => area.temples.contains(&(group, config)),
        });
    if paid || points == 0 {
        return false;
    }

    add_points(world, owner, area_id, points);
    let mut explore = world
        .get_mut::<AreaExplore>(owner)
        .expect("add_points made the record");
    let area = explore.0.entry(area_id).or_default();
    match once {
        PaidOnce::Waypoint(point) => area.unlocked_points.insert(point),
        PaidOnce::Temple(group, config) => area.temples.insert((group, config)),
    };

    true
}

/// Points a waypoint pays on unlock.
///
/// Other kinds of point pay nothing.
pub fn waypoint_points(point: &ScenePoint, unlock_point: u32) -> u32 {
    let normal = point.trans_type == TransPointType::Normal;
    if point.kind != ScenePointKind::SceneTransPoint || !normal {
        return 0;
    }

    unlock_point.saturating_mul(point.explore_ratio)
}

/// Pays a waypoint unlock's points, reward and groups, for the owner's own unlocks only.
pub(crate) fn on_player_event(world: &mut World, event: &PlayerEvent) {
    let PlayerEventKind::PointUnlocked { scene_id, point_id } = &event.kind else {
        return;
    };

    if event.uid != world.resource::<WorldOwner>().uid {
        return;
    }

    on_waypoint_unlocked(world, event.player, *scene_id, *point_id);
    grant_unlock_reward(world, event.player, *scene_id, *point_id);
    apply_reward_row(world, event.player, event.uid, *scene_id, *point_id);
}

fn on_waypoint_unlocked(world: &mut World, owner: Entity, scene: SceneId, point: PointId) {
    let data = world.resource::<GameData>().0.clone();
    let scene_points = data.scene().points.get(&scene);
    let Some(config) = scene_points.and_then(|points| points.get(point)) else {
        return;
    };

    let unlock_point = data.item().const_values.u32(UNLOCK_POINT_CONST);
    let points = waypoint_points(config, unlock_point.unwrap_or(0));
    add_points_once(
        world,
        owner,
        config.area_id,
        points,
        PaidOnce::Waypoint(point),
    );
}

/// The reward of the point's own row, else of its dungeon entrance.
fn unlock_reward(
    data: &ResourcePack,
    scene: SceneId,
    point: PointId,
) -> Option<(RewardId, ItemLimitType)> {
    if let Some(row) = data.scene().trans_point_rewards.get((scene, point)) {
        let reward = (row.reward_id, ItemLimitType::UNLOCK_TRANS_POINT);
        return (row.reward_id != RewardId(0)).then_some(reward);
    }

    let entry = data.try_dungeon()?.entry_at(scene, point)?;
    let reward = (entry.reward_data_id, ItemLimitType::UNLOCK_DUNGEON);

    (entry.reward_data_id != RewardId(0)).then_some(reward)
}

/// Grants the unlock reward.
///
/// Player-core emits `PointUnlocked` only on a fresh unlock.
fn grant_unlock_reward(world: &mut World, owner: Entity, scene: SceneId, point: PointId) {
    let data = world.resource::<GameData>().0.clone();
    let Some((reward_id, item_limit)) = unlock_reward(&data, scene, point) else {
        return;
    };
    let reason = ActionReason::limited(ActionReasonType::UNLOCK_POINT_REWARD, item_limit);
    reward::grant(world, owner, reward_id, reason);
}

/// Raises the point's group requests and unlocks its areas.
///
/// A row with reward 0 still applies.
fn apply_reward_row(world: &mut World, owner: Entity, uid: Uid, scene: SceneId, point: PointId) {
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.scene().trans_point_rewards.get((scene, point)) else {
        return;
    };

    for &group_id in &row.group_id_vec {
        let notify = NotifyTransPointGroup { uid, scene_id: scene, point_id: point, group_id };
        request(world, notify);
    }

    for &area in &row.unlock_area_id_vec {
        scene_progress::unlock_area(world, owner, scene, area);
    }
}

/// Adds the exp the explore materials table gives the item.
pub fn add_item_points(world: &mut World, owner: Entity, area_id: u32, item: ItemId) {
    let data = world.resource::<GameData>().0.clone();
    let exp = data
        .exploration()
        .explore_materials
        .get(item)
        .map(|row| row.exp);
    add_points(world, owner, area_id, exp.unwrap_or(0));
}

pub fn area_points(world: &World, owner: Entity, area_id: u32) -> Option<u32> {
    let explore = world.get::<AreaExplore>(owner)?;
    explore.0.get(&area_id).map(|area| area.points)
}

/// A city's explore percent over the player's own world.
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

/// The areas' points over their totals together, as a city with no ratios reads them.
pub(crate) fn pooled_areas_percent(world: &World, player: Entity, areas: &[u32]) -> u32 {
    let data = world.resource::<GameData>().0.clone();
    let empty = AreaExplore::default();
    let explore = world.get::<AreaExplore>(player).unwrap_or(&empty);

    pooled_percent(data.exploration(), explore, areas)
}

/// The first area's `reputationRatio` decides the formula for the whole city.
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

/// The world owner's raw points of the asked areas it has or unlocked.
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
        if let Some(points) = shown_points(world, owner, area_id) {
            rsp.area_id_list.push(area_id);
            rsp.explore_point_list.push(points);
        }
    }

    rsp
}

/// An unlocked area reads 0 before its first points, as the map draws no percent without any.
fn shown_points(world: &World, owner: Entity, area_id: u32) -> Option<u32> {
    area_points(world, owner, area_id).or_else(|| {
        let data = &world.resource::<GameData>().0;
        let scene = crate::city::scene_of_area(data, area_id)?;

        scene_progress::is_area_unlocked(world, owner, scene, area_id).then_some(0)
    })
}

/// 7.2's bag and map ask: the world owner's pooled percent of the asked areas, as the watcher's.
pub(crate) fn on_get_multi_area_explore_percent(
    world: &mut World,
    ctx: &HandlerCtx,
    req: GetMultiAreaExplorePercentReq,
) -> GetMultiAreaExplorePercentRsp {
    let percent = records_owner(world, ctx.player).map_or(0, |owner| {
        pooled_areas_percent(world, owner, &req.area_id_list)
    });

    GetMultiAreaExplorePercentRsp {
        area_id_list: req.area_id_list,
        area_explore_percent: percent,
        ..GetMultiAreaExplorePercentRsp::default()
    }
}

/// What the console's `areaexplore` sets an area to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GmExplore {
    Points(u32),
    Percent(u32),
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum GmExploreError {
    #[error("{0} is no level 1 area of the current scene")]
    NotHere(u32),
    #[error("area {0} has no explore total")]
    NoTotal(u32),
    #[error("the player's world keeps no explore records here")]
    NoRecords,
}

/// Sets an area's points for the console, with no watchers and no notify.
///
/// A percent is of the area's total.
pub fn set_points_by_gm(
    world: &mut World,
    player: Entity,
    area_id: u32,
    to: GmExplore,
) -> Result<u32, GmExploreError> {
    let data = world.resource::<GameData>().0.clone();
    let scene = WorldFacts::of(world, player).scene_id;
    if crate::city::scene_of_area(&data, area_id) != Some(scene) {
        return Err(GmExploreError::NotHere(area_id));
    }

    let points = match to {
        GmExplore::Points(points) => points,
        GmExplore::Percent(percent) => {
            let total = data.exploration().explore_totals.get(area_id);
            let total = total.ok_or(GmExploreError::NoTotal(area_id))?;
            percent_points(total.total_exp, percent)
        }
    };

    let owner = records_owner(world, player).ok_or(GmExploreError::NoRecords)?;
    let mut entity = world.entity_mut(owner);
    let mut explore = entity.entry::<AreaExplore>().or_default().into_mut();
    explore.0.entry(area_id).or_default().points = points;

    Ok(points)
}

/// Rounded up, so the area's percent reaches at least `percent`.
fn percent_points(total_exp: u32, percent: u32) -> u32 {
    let points = (u64::from(total_exp) * u64::from(percent)).div_ceil(100);
    u32::try_from(points).unwrap_or(u32::MAX)
}

/// The big world's owner.
///
/// In a home world only the owner, whose records came along.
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
    use open_shen_proto::game::ItemAddHintNotify;
    use open_shen_resources::{
        DungeonEntryRow, DungeonTables, ExploreAreaTotalRow, SceneTables, Table,
        TransPointRewardRow,
    };

    use super::*;
    use crate::testing::*;

    fn total(area_id: u32, total_exp: u32, reputation_ratio: f32) -> ExploreAreaTotalRow {
        ExploreAreaTotalRow { area_id, total_exp, reputation_ratio }
    }

    fn tables(totals: Vec<ExploreAreaTotalRow>) -> ExplorationTables {
        ExplorationTables {
            explore_totals: Table::from_rows("totals", totals).unwrap(),
            ..ExplorationTables::default()
        }
    }

    fn explore(points: &[(u32, u32)]) -> AreaExplore {
        let areas = points.iter().map(|&(area, points)| {
            let record = AreaPoints { points, events: 1, ..AreaPoints::default() };
            (area, record)
        });
        AreaExplore(areas.collect())
    }

    fn trans_point(kind: ScenePointKind, trans_type: TransPointType, ratio: u32) -> ScenePoint {
        ScenePoint {
            kind,
            trans_type,
            explore_ratio: ratio,
            area_id: AREA_1,
            ..ScenePoint::default()
        }
    }

    #[test]
    fn a_percent_is_rounded_up_to_whole_points_of_the_total() {
        assert_eq!(percent_points(25, 10), 3);
        assert_eq!(percent_points(100, 10), 10);
        assert_eq!(percent_points(100, 0), 0);
        assert_eq!(percent_points(u32::MAX, 200), u32::MAX);
    }

    #[test]
    fn a_gm_set_overwrites_the_points_of_an_area_in_the_current_scene_only() {
        let mut harness = Harness::new();
        let player = harness.player;
        add_points(&mut harness.world, player, AREA_1, 40);
        let facts = WorldFacts {
            scene_id: SceneId(CITY_SCENE),
            ..WorldFacts::default()
        };
        harness.world.entity_mut(player).insert(facts);
        let mut set = |area, to| set_points_by_gm(&mut harness.world, player, area, to);

        assert_eq!(set(AREA_1, GmExplore::Points(7)), Ok(7));
        assert_eq!(set(AREA_2, GmExplore::Percent(10)), Ok(3));
        assert_eq!(
            set(99, GmExplore::Points(1)),
            Err(GmExploreError::NotHere(99))
        );
        assert_eq!(area_points(&harness.world, player, AREA_1), Some(7));
        assert_eq!(area_points(&harness.world, player, AREA_2), Some(3));
        let elsewhere = WorldFacts::default();
        harness.world.entity_mut(player).insert(elsewhere);
        let moved = set_points_by_gm(&mut harness.world, player, AREA_1, GmExplore::Points(1));
        assert_eq!(moved, Err(GmExploreError::NotHere(AREA_1)));
    }

    #[test]
    fn points_add_up_per_area_and_zero_adds_nothing() {
        let mut harness = Harness::new();
        let player = harness.player;

        add_points(&mut harness.world, player, 1, 10);
        add_points(&mut harness.world, player, 1, 5);
        add_points(&mut harness.world, player, 2, 0);

        let explore = harness.world.get::<AreaExplore>(player).unwrap();
        assert_eq!((explore.0[&1].points, explore.0[&1].events), (15, 2));
        assert!(!explore.0.contains_key(&2));
    }

    #[test]
    fn a_waypoint_or_temple_pays_its_area_once() {
        let mut harness = Harness::new();
        let player = harness.player;
        let waypoint = PaidOnce::Waypoint(PointId(7));
        let temple = PaidOnce::Temple(GroupId(133003001), ConfigId(328001));

        let first = add_points_once(&mut harness.world, player, AREA_1, 40, waypoint);
        let again = add_points_once(&mut harness.world, player, AREA_1, 40, waypoint);
        add_points_once(&mut harness.world, player, AREA_1, 14, temple);
        add_points_once(&mut harness.world, player, AREA_1, 14, temple);

        assert!(first && !again);
        let area = &harness.world.get::<AreaExplore>(player).unwrap().0[&AREA_1];
        assert_eq!((area.points, area.events), (54, 2));
        assert!(area.unlocked_points.contains(&PointId(7)));
        assert!(
            area.temples
                .contains(&(GroupId(133003001), ConfigId(328001)))
        );
    }

    #[test]
    fn an_unpaid_waypoint_is_not_remembered() {
        let mut harness = Harness::new();
        let player = harness.player;
        let waypoint = PaidOnce::Waypoint(PointId(8));

        let unpaid = add_points_once(&mut harness.world, player, AREA_1, 0, waypoint);
        let paid = add_points_once(&mut harness.world, player, AREA_1, 40, waypoint);

        assert!(!unpaid && paid);
        assert_eq!(area_points(&harness.world, player, AREA_1), Some(40));
    }

    #[test]
    fn only_a_normal_scene_trans_point_pays_its_ratio_times_the_const() {
        let normal = ScenePointKind::SceneTransPoint;
        let waypoint = trans_point(normal, TransPointType::Normal, 10);
        let statue = trans_point(normal, TransPointType::Tower, 10);
        let entry = trans_point(ScenePointKind::DungeonEntry, TransPointType::Normal, 10);
        let unrated = trans_point(normal, TransPointType::Normal, 0);

        assert_eq!(waypoint_points(&waypoint, 4), 40);
        assert_eq!(waypoint_points(&statue, 4), 0);
        assert_eq!(waypoint_points(&entry, 4), 0);
        assert_eq!(waypoint_points(&unrated, 4), 0);
    }

    #[test]
    fn the_unlock_reward_is_the_waypoint_row_s_else_the_entrance_s() {
        let row = |point, reward| TransPointRewardRow {
            scene_id: SceneId(3),
            point_id: PointId(point),
            reward_id: RewardId(reward),
            ..TransPointRewardRow::default()
        };
        let entry = |id, point, reward| DungeonEntryRow {
            id,
            dungeon_entry_id: PointId(point),
            scene_id: SceneId(3),
            reward_data_id: RewardId(reward),
            ..DungeonEntryRow::default()
        };
        let mut data = ResourcePack::for_tests("7.2.0");
        data.set_scene(SceneTables {
            trans_point_rewards: Table::from_rows("rewards", vec![row(6, 220310), row(7, 0)])
                .unwrap(),
            ..SceneTables::default()
        });
        let entries = vec![entry(1, 48, 220404), entry(2, 7, 220405), entry(3, 49, 0)];
        data.set_dungeon(DungeonTables {
            entries: Table::from_rows("entries", entries).unwrap(),
            ..DungeonTables::default()
        });
        let reward = |point| unlock_reward(&data, SceneId(3), PointId(point));

        let waypoint = (RewardId(220310), ItemLimitType::UNLOCK_TRANS_POINT);
        let entrance = (RewardId(220404), ItemLimitType::UNLOCK_DUNGEON);
        assert_eq!(reward(6), Some(waypoint));
        assert_eq!(reward(48), Some(entrance));
        assert_eq!(reward(7), None);
        assert_eq!(reward(49), None);
        assert_eq!(reward(50), None);
    }

    #[test]
    fn unlocking_a_waypoint_grants_its_reward_once_with_the_unlock_reason() {
        let mut harness = Harness::new();
        let player = harness.player;
        let gems = harness.count(GEM);
        let (scene, point) = (SceneId(CITY_SCENE), PointId(REWARD_POINT));

        scene_progress::unlock_point(&mut harness.world, player, scene, point);
        harness.settle();
        let hints = harness.sent_of::<ItemAddHintNotify>();
        scene_progress::unlock_point(&mut harness.world, player, scene, point);
        harness.settle();

        assert_eq!(harness.count(GEM), gems + WAYPOINT_GEMS);
        let reason = ActionReasonType::UNLOCK_POINT_REWARD.0 as u32;
        assert!(hints.iter().any(|hint| hint.reason == reason));
    }

    #[test]
    fn a_waypoint_row_tells_its_groups_and_unlocks_its_areas_once() {
        let mut harness = Harness::new();
        let player = harness.player;
        let (scene, point) = (SceneId(CITY_SCENE), PointId(REWARD_POINT));
        let unlocked =
            |world: &World| scene_progress::is_area_unlocked(world, player, scene, AREA_2);
        let locked_before = !unlocked(&harness.world);

        scene_progress::unlock_point(&mut harness.world, player, scene, point);
        harness.settle();
        scene_progress::unlock_point(&mut harness.world, player, scene, point);
        harness.settle();

        let notify = NotifyTransPointGroup {
            uid: UID,
            scene_id: scene,
            point_id: point,
            group_id: WAYPOINT_GROUP,
        };
        assert_eq!(harness.intents_of::<NotifyTransPointGroup>(), [notify]);
        assert!(locked_before && unlocked(&harness.world));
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
    fn the_explore_point_request_answers_areas_with_points_and_unlocked_ones_at_zero() {
        let mut harness = Harness::new();
        let player = harness.player;
        let scene = SceneId(CITY_SCENE);
        add_points(&mut harness.world, player, AREA_2, 12);
        let ask = |harness: &mut Harness| {
            let req = GetAreaExplorePointReq {
                area_id_list: vec![AREA_1, AREA_2, 99],
                ..GetAreaExplorePointReq::default()
            };
            let rsp = harness.call(on_get_area_explore_point, req);
            assert_eq!(rsp.retcode, 0);
            (rsp.area_id_list, rsp.explore_point_list)
        };

        let locked = ask(&mut harness);
        scene_progress::unlock_area(&mut harness.world, player, scene, AREA_1);
        let unlocked = ask(&mut harness);

        assert_eq!(locked, (vec![AREA_2], vec![12]));
        assert_eq!(unlocked, (vec![AREA_1, AREA_2], vec![0, 12]));
    }

    #[test]
    fn the_multi_area_percent_request_answers_each_asked_list_pooled() {
        let mut harness = Harness::new();
        let player = harness.player;
        add_points(&mut harness.world, player, AREA_1, 30);
        add_points(&mut harness.world, player, AREA_2, 20);
        let mut ask = |areas: &[u32]| {
            let req = GetMultiAreaExplorePercentReq {
                area_id_list: areas.to_vec(),
                ..GetMultiAreaExplorePercentReq::default()
            };
            let rsp = harness.call(on_get_multi_area_explore_percent, req);
            assert_eq!((rsp.area_id_list.as_slice(), rsp.retcode), (areas, 0));
            rsp.area_explore_percent
        };

        // 30 of 100, then 50 of 125 together; an area with no total pools nothing.
        assert_eq!(ask(&[AREA_1]), 30);
        assert_eq!(ask(&[AREA_2]), 80);
        assert_eq!(ask(&[AREA_1, AREA_2]), 40);
        assert_eq!(ask(&[7]), 0);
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
