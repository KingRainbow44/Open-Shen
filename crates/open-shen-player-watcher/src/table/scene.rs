use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::props::{PlayerProp, prop};
use open_shen_player_core::scene_progress;
use open_shen_player_core::team::facts::WorldFacts;
use open_shen_resources::{
    ResourcePack, ScenePoint, ScenePointKind, TransPointType, WorldAreaType,
};
use open_shen_types::{PointId, SceneId, SceneType};

use super::{Cx, id_set};
use crate::api::Step;
use crate::input::{SceneClass, WatcherEvent};
use crate::state::WatcherConfig;

/// Official `findMainWorldScene`.
const MAIN_WORLD_SCENE: SceneId = SceneId(3);

/// Official `KillGroupMonsterWatcher`: p0 lists the groups; the killer alone gets the event.
pub(super) fn kill_group(_: &Cx, config: &WatcherConfig, event: &WatcherEvent) -> Option<Step> {
    let WatcherEvent::MonsterKilled { group_id, .. } = *event else {
        return None;
    };
    id_set(config, 0)
        .contains(&group_id.0)
        .then_some(Step::Add(1))
}

/// Official `KillGroupSpecificMonsterWatcher`: p0 the group, p1 the config id.
pub(super) fn kill_group_specific(
    _: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::MonsterKilled {
        group_id,
        config_id,
    } = *event
    else {
        return None;
    };
    let matches = config.param(0) == Some(group_id.0) && config.param(1) == Some(config_id.0);
    matches.then_some(Step::Add(1))
}

/// Official `KilledByCertainMonsterWatcher`: p0 lists monster describe ids.
pub(super) fn killed_by_monster(
    _: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::AvatarKilled { describe_id } = *event else {
        return None;
    };
    id_set(config, 0)
        .contains(&describe_id)
        .then_some(Step::Add(1))
}

/// Official `BattleForMonsterDieOrWatcher`: p0 lists monster ids; each hated kill of one counts.
pub(super) fn battle_for_monster_die_or(
    _: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::BossKilledByHate { monster_id } = *event else {
        return None;
    };
    id_set(config, 0)
        .contains(&monster_id.0)
        .then_some(Step::Add(1))
}

/// Official `BattleForMonsterDieAndWatcher`: done once every monster p0 lists fell to a hate kill.
pub(super) fn battle_for_monster_die_and(
    cx: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::BossKilledByHate { monster_id } = *event else {
        return None;
    };
    let listed = id_set(config, 0);
    let key = monster_id.0;
    let all_fell = listed
        .iter()
        .all(|id| *id == key || cx.vars.contains_key(id));
    let then = all_fell.then_some(1);

    if listed.contains(&key) {
        Some(Step::Mark { key, then })
    } else {
        then.map(Step::Set)
    }
}

/// Official `UnlockTransPointWatcher`: p0 the city, p1 plain waypoints only, p2 the areas.
pub(super) fn unlock_trans_point(
    cx: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::PointUnlocked { scene_id, point_id } = *event else {
        return None;
    };
    let data = &cx.world.resource::<GameData>().0;
    trans_point_counts(data, config, scene_id, point_id).then_some(Step::Add(1))
}

/// Official counts the recorded unlocks of the city scenes only; the live event reads no scene.
pub(super) fn unlock_trans_point_refresh(cx: &Cx, config: &WatcherConfig) -> Option<Step> {
    let data = &cx.world.resource::<GameData>().0;
    let mut count = 0;
    for scene in city_scenes(data) {
        let Some(recorded) = scene_progress::scene_points(cx.world, cx.player, scene) else {
            continue;
        };
        for &point in &recorded.points {
            count += u32::from(trans_point_counts(data, config, scene, point));
        }
    }
    (count > cx.cur).then_some(Step::Max(count))
}

fn trans_point_counts(
    data: &ResourcePack,
    config: &WatcherConfig,
    scene: SceneId,
    point: PointId,
) -> bool {
    let Some(found) = data
        .scene()
        .points
        .get(&scene)
        .and_then(|points| points.get(point))
    else {
        return false;
    };
    if !scene_progress::is_trans_point(found.kind) {
        return false;
    }
    let city = config.param(0).unwrap_or(0);
    if city != 0 && city_of_area(data, found.area_id) != Some(city) {
        return false;
    }
    let areas = id_set(config, 2);
    if !areas.is_empty() && !areas.contains(&found.area_id) {
        return false;
    }
    let normal_only = config.param(1).unwrap_or(0) != 0;
    let normal =
        found.kind == ScenePointKind::SceneTransPoint && found.trans_type == TransPointType::Normal;
    !normal_only || normal
}

/// Official `findAreaCityId`.
pub(super) fn city_of_area(data: &ResourcePack, area: u32) -> Option<u32> {
    let mut cities = data.scene().cities.iter();
    let city = cities.find(|city| city.area_id_vec.contains(&area))?;
    Some(city.city_id)
}

/// Official `city_related_scene_id_set`: the scenes of every city's level 1 areas.
fn city_scenes(data: &ResourcePack) -> BTreeSet<SceneId> {
    let scene = data.scene();
    let areas: BTreeSet<u32> = scene
        .cities
        .iter()
        .flat_map(|city| city.area_id_vec.iter().copied())
        .collect();
    let level1 = scene
        .world_areas
        .iter()
        .filter(|row| row.area_type == WorldAreaType::Level1 && areas.contains(&row.area_id1));
    level1.map(|row| row.scene_id).collect()
}

/// Official `UnlockSpecificTransPointWatcher`: p0 the scene, p1 the point.
pub(super) fn unlock_specific_trans_point(
    _: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::PointUnlocked { scene_id, point_id } = *event else {
        return None;
    };
    let matches = config.param(0) == Some(scene_id.0) && config.param(1) == Some(point_id.0);
    matches.then_some(Step::Add(1))
}

/// Official reads the saved unlocks only; no live row names a point unlocked from the start.
pub(super) fn unlock_specific_trans_point_refresh(cx: &Cx, config: &WatcherConfig) -> Option<Step> {
    let scene = SceneId(config.param(0)?);
    let point = PointId(config.param(1)?);
    let unlocked = scene_progress::is_point_unlocked(cx.world, cx.player, scene, point);
    (cx.cur == 0 && unlocked).then_some(Step::Add(1))
}

/// Official `UnlockScenePointWatcher`: p0 the scene, p1 the points; only domain entries count.
pub(super) fn unlock_scene_point(
    cx: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::PointUnlocked { scene_id, point_id } = *event else {
        return None;
    };
    if config.param(0) != Some(scene_id.0) || !id_set(config, 1).contains(&point_id.0) {
        return None;
    }
    let data = &cx.world.resource::<GameData>().0;
    let kind = scene_point(data, scene_id, point_id)?.kind;

    (kind == ScenePointKind::DungeonEntry).then_some(Step::Add(1))
}

/// Official counts the main world's recorded unlocks, a portal entry left out.
pub(super) fn unlock_scene_point_refresh(cx: &Cx, config: &WatcherConfig) -> Option<Step> {
    if config.param(0) != Some(MAIN_WORLD_SCENE.0) {
        return None;
    }
    let data = &cx.world.resource::<GameData>().0;
    let recorded = scene_progress::scene_points(cx.world, cx.player, MAIN_WORLD_SCENE)?;
    let listed = id_set(config, 1);
    let mut count = 0;
    for &point in &recorded.points {
        let Some(found) = scene_point(data, MAIN_WORLD_SCENE, point) else {
            continue;
        };
        let normal_entry = found.kind == ScenePointKind::DungeonEntry
            && found.trans_type == TransPointType::Normal;
        count += u32::from(normal_entry && listed.contains(&point.0));
    }

    (count > cx.cur).then_some(Step::Max(count))
}

fn scene_point(data: &ResourcePack, scene: SceneId, point: PointId) -> Option<&ScenePoint> {
    data.scene().points.get(&scene)?.get(point)
}

/// Official `EnterSceneNotDungeonWatcher`; entering a dungeon never takes it back.
pub(super) fn enter_scene_not_dungeon(
    _: &Cx,
    _: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::SceneEntered { scene } = *event else {
        return None;
    };
    (scene == SceneClass::Other).then_some(Step::Max(1))
}

pub(super) fn enter_scene_not_dungeon_refresh(cx: &Cx, _: &WatcherConfig) -> Option<Step> {
    let in_dungeon = cx
        .world
        .get::<WorldFacts>(cx.player)
        .is_some_and(|facts| facts.in_dungeon);
    (!in_dungeon).then_some(Step::Max(1))
}

/// Official `BounceConjuringFinishCountWatcher`: p0 the gallery whose time ran out.
pub(super) fn gallery_time_up(
    _: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::GalleryTimeUp { gallery_id } = *event else {
        return None;
    };
    (config.param(0) == Some(gallery_id)).then_some(Step::Add(1))
}

/// Official `MpPlayBattleWinWatcher`: p0 the play type code, a won battle of it.
pub(super) fn mp_play_battle_win(
    _: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::ScenePlayBattleSettled {
        play_type, is_win, ..
    } = *event
    else {
        return None;
    };
    (is_win && config.param(0) == Some(play_type)).then_some(Step::Add(1))
}

/// Official `MpPlayGroupStatisticWatcher`: p0 the uid value, p1 the bound, p2 the `OrderingType`.
pub(super) fn mp_play_group_statistic(
    _: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::ScenePlayBattleSettled { values, .. } = event else {
        return None;
    };
    let bound: i64 = config.params[1].trim().parse().ok()?;
    let value = values.get(config.params[0].trim()).copied().unwrap_or(0);

    let holds = match config.param(2)? {
        0 => value < bound,
        1 => value == bound,
        2 => value > bound,
        3 => value <= bound,
        4 => value >= bound,
        _ => return None,
    };
    holds.then_some(Step::Add(1))
}

/// Official `MpPlayReachScoreWatcher`: a win scoring p1 or more in a world at least the player's.
pub(super) fn reach_mp_play_score(
    cx: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::ScenePlayBattleSettleResult {
        is_win,
        score,
        battle_world_level,
        ..
    } = *event
    else {
        return None;
    };
    let own_level = prop(cx.world, cx.player, PlayerProp::WorldLevel);

    let reached = is_win && score >= config.param(1)? && own_level <= i64::from(battle_world_level);
    reached.then_some(Step::Add(1))
}

/// Official `MpPlayReachRecordWatcher`: a win while the mp play watcher p1 is finished.
pub(super) fn reach_mp_play_record(
    _: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::ScenePlayBattleSettleResult {
        is_win,
        finished_watchers,
        ..
    } = event
    else {
        return None;
    };
    let finished = finished_watchers.contains(&config.param(1)?);

    (*is_win && finished).then_some(Step::Add(1))
}

/// Official `GadgetCruciblePlay::getPlayType`, the only play the element score counts.
const CRUCIBLE_PLAY_TYPE: u32 = 1;

/// Official `CrucibleElementScoreWatcher`: each Crucible battle adds the player's element score.
pub(super) fn crucible_element_score(
    _: &Cx,
    _: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::MpPlayBattleSettled {
        play_type, score, ..
    } = *event
    else {
        return None;
    };
    (play_type == CRUCIBLE_PLAY_TYPE).then_some(Step::Add(score))
}

/// Official `CrucibleWorldLevelScoreWatcher`: a win scoring p0 or more at the own world level.
pub(super) fn crucible_world_level_score(
    cx: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::MpPlayBattleSettled {
        is_win,
        team_score,
        battle_world_level,
        ..
    } = *event
    else {
        return None;
    };
    let own_level = prop(cx.world, cx.player, PlayerProp::WorldLevel);

    let reached = is_win
        && team_score >= config.param(0).unwrap_or(0)
        && own_level == i64::from(battle_world_level);
    reached.then_some(Step::Add(1))
}

/// Official `CrucibleMaxScoreWatcher`.
pub(super) fn crucible_max_score(_: &Cx, _: &WatcherConfig, event: &WatcherEvent) -> Option<Step> {
    matches!(event, WatcherEvent::CrucibleMaxScore).then_some(Step::Add(1))
}

/// Official `CrucibleMaxBallWatcher`.
pub(super) fn crucible_max_ball(_: &Cx, _: &WatcherConfig, event: &WatcherEvent) -> Option<Step> {
    matches!(event, WatcherEvent::CrucibleMaxBall).then_some(Step::Add(1))
}

/// Official `CrucibleSubmitBallWatcher`: p0 the element type, 0 for any.
pub(super) fn crucible_submit_ball(
    _: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::CrucibleBallSubmitted { element_type, num } = *event else {
        return None;
    };
    let wanted = config.param(0).unwrap_or(0);
    (wanted == 0 || wanted == element_type).then_some(Step::Add(num))
}

/// Official `EnterVehicleWatcher`: p0 the vehicle type.
pub(super) fn enter_vehicle(_: &Cx, config: &WatcherConfig, event: &WatcherEvent) -> Option<Step> {
    let WatcherEvent::VehicleEntered { vehicle_type } = *event else {
        return None;
    };
    (config.param(0) == Some(vehicle_type)).then_some(Step::Add(1))
}

/// Official `VehicleDurationWatcher`: p0 the vehicle type, p1 the fewest seconds seated.
pub(super) fn vehicle_duration(
    _: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::VehicleExited {
        vehicle_type,
        seated_s,
    } = *event
    else {
        return None;
    };
    let long_enough = seated_s >= config.param(1).unwrap_or(0);
    (config.param(0) == Some(vehicle_type) && long_enough).then_some(Step::Add(1))
}

/// Official `VehicleFriendsWatcher`: p0 the vehicle type; the 7.2 row's p1 is unread.
pub(super) fn vehicle_friends(
    _: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::VehicleFriends { vehicle_type } = *event else {
        return None;
    };
    (config.param(0) == Some(vehicle_type)).then_some(Step::Add(1))
}

/// Official `VehicleDashWatcher`: p0 the vehicle type, p1 the fewest seconds of one dash.
pub(super) fn vehicle_dash(_: &Cx, config: &WatcherConfig, event: &WatcherEvent) -> Option<Step> {
    let WatcherEvent::VehicleDashed {
        vehicle_type,
        dash_s,
    } = *event
    else {
        return None;
    };
    let long_enough = dash_s >= config.param(1).unwrap_or(0);
    (config.param(0) == Some(vehicle_type) && long_enough).then_some(Step::Add(1))
}

/// Official `VehicleKilledByMonsterWatcher`: p0 the vehicle type; the 7.2 row's p1 is unread.
pub(super) fn vehicle_killed_by_monster(
    _: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::VehicleKilled {
        vehicle_type,
        by_monster,
    } = *event
    else {
        return None;
    };
    (config.param(0) == Some(vehicle_type) && by_monster).then_some(Step::Add(1))
}

/// Official `UnlockAreaWatcher`: done once every area p0 lists is unlocked.
pub(super) fn unlock_area(cx: &Cx, config: &WatcherConfig, event: &WatcherEvent) -> Option<Step> {
    let WatcherEvent::AreaUnlocked { area_id, .. } = *event else {
        return None;
    };
    let listed = id_set(config, 0);
    let all_unlocked = listed
        .iter()
        .all(|&area| area == area_id || is_area_marked(cx, area));
    let then = all_unlocked.then_some(1);

    if listed.contains(&area_id) {
        Some(Step::Mark { key: area_id, then })
    } else {
        then.map(Step::Set)
    }
}

/// Official marks the listed areas the main world has unlocked, then checks them all.
pub(super) fn unlock_area_refresh(cx: &Cx, config: &WatcherConfig) -> Option<Step> {
    let listed = id_set(config, 0);
    let all_unlocked = listed.iter().all(|&area| is_area_marked(cx, area));
    all_unlocked.then_some(Step::Set(1))
}

/// A refresh steps once, so the main world's unlocks stand in for the marks official's would add.
fn is_area_marked(cx: &Cx, area: u32) -> bool {
    cx.vars.contains_key(&area)
        || scene_progress::is_area_unlocked(cx.world, cx.player, MAIN_WORLD_SCENE, area)
}

/// Recovered, assumed: `UNLOCK_AREA` with any listed area; p0 the scene, p1 the areas.
pub(super) fn unlock_any_specific_area(
    _: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::AreaUnlocked { scene_id, .. } = *event else {
        return None;
    };
    if config.param(0) != Some(scene_id.0) {
        return None;
    }

    listed_area_unlocked(&id_set(config, 1), event)
}

pub(super) fn unlock_any_specific_area_refresh(cx: &Cx, config: &WatcherConfig) -> Option<Step> {
    let scene = SceneId(config.param(0)?);
    let unlocked = |&area: &u32| scene_progress::is_area_unlocked(cx.world, cx.player, scene, area);
    id_set(config, 1)
        .iter()
        .any(unlocked)
        .then_some(Step::Set(1))
}

/// Recovered, assumed: p0 the areas, of any scene.
pub(super) fn multi_scene_unlock_any_specific_area(
    _: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    listed_area_unlocked(&id_set(config, 0), event)
}

pub(super) fn multi_scene_unlock_any_specific_area_refresh(
    cx: &Cx,
    config: &WatcherConfig,
) -> Option<Step> {
    let unlocked = |&area: &u32| {
        level1_area_scene(cx, area)
            .is_some_and(|scene| scene_progress::is_area_unlocked(cx.world, cx.player, scene, area))
    };
    id_set(config, 0)
        .iter()
        .any(unlocked)
        .then_some(Step::Set(1))
}

/// Matches the area alone, which holds while level 1 area ids are unique across scenes.
fn listed_area_unlocked(areas: &[u32], event: &WatcherEvent) -> Option<Step> {
    let WatcherEvent::AreaUnlocked { area_id, .. } = *event else {
        return None;
    };
    areas.contains(&area_id).then_some(Step::Set(1))
}

fn level1_area_scene(cx: &Cx, area: u32) -> Option<SceneId> {
    let data = &cx.world.resource::<GameData>().0;
    let row = data
        .scene()
        .world_areas
        .iter()
        .find(|row| row.area_type == WorldAreaType::Level1 && row.area_id1 == area)?;
    Some(row.scene_id)
}

/// Official `OpenWorldChestWatcher`: p0 the gadgets, p1 a city (0 any), p2 the areas (none any).
pub(super) fn open_world_chest(
    cx: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::ChestOpened {
        scene_id,
        gadget_id,
        area_id,
        ..
    } = *event
    else {
        return None;
    };
    let data = &cx.world.resource::<GameData>().0;
    let in_world = data
        .scene()
        .scenes
        .get(scene_id)
        .is_some_and(|row| row.scene_type == SceneType::World);
    let city = config.param(1).unwrap_or(0);
    let in_city = city == 0 || city_of_area(data, area_id) == Some(city);
    let areas = id_set(config, 2);
    let in_areas = areas.is_empty() || areas.contains(&area_id);
    let listed = id_set(config, 0).contains(&gadget_id.0);

    (in_world && in_city && in_areas && listed).then_some(Step::Add(1))
}

/// Official `TeleportWithCertainPortalWatcher`: p0 the point, in the player's own main scene.
pub(super) fn teleport_with_certain_portal(
    _: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::PointJumped { scene_id, point_id } = *event else {
        return None;
    };
    (scene_id == MAIN_WORLD_SCENE && point_id.0 == config.param(0)?).then_some(Step::Add(1))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use open_shen_player_core::basic::props::{PlayerProp, set_prop};
    use open_shen_resources::WatcherTriggerType;
    use open_shen_types::{ConfigId, GadgetId, GroupId, MonsterId, PointId, SceneId};

    use crate::input::{SceneClass, WatcherEvent};
    use crate::state::{WatcherId, WatcherKind};
    use crate::testing::{
        AREA, CHEST, DOMAIN, DUNGEON_SCENE, FAR_AREA, FAR_WAYPOINT, Harness, ISLAND, ISLAND_AREA,
        ISLAND_WAYPOINT, OTHER_WAYPOINT, STATUE, TEYVAT, WAYPOINT, config,
    };

    const ID: WatcherId = WatcherId::new(WatcherKind::MpPlay, 1);

    fn scene_point_watcher(scene: SceneId, points: &[PointId]) -> crate::WatcherConfig {
        let points: Vec<String> = points.iter().map(|point| point.0.to_string()).collect();
        let points = points.join(",");
        config(
            WatcherTriggerType::UnlockScenePoint,
            [&scene.0.to_string(), &points, "", "", ""],
            1,
        )
    }

    #[test]
    fn unlock_scene_point_counts_a_listed_domain_entry_of_its_scene() {
        let mut harness = Harness::new();
        harness.add(ID, &scene_point_watcher(TEYVAT, &[DOMAIN, WAYPOINT]));

        harness.unlock_point(TEYVAT, WAYPOINT);
        harness.feed(WatcherEvent::PointUnlocked {
            scene_id: ISLAND,
            point_id: DOMAIN,
        });
        assert_eq!(harness.progress(ID).unwrap().cur, 0);

        harness.unlock_point(TEYVAT, DOMAIN);
        assert_eq!(harness.progress(ID).unwrap().cur, 1);
    }

    #[test]
    fn unlock_scene_point_refreshes_from_the_main_world_s_unlocked_entries() {
        let mut harness = Harness::new();
        let island = WatcherId::new(WatcherKind::MpPlay, 2);
        harness.unlock_point(TEYVAT, DOMAIN);
        harness.unlock_point(TEYVAT, WAYPOINT);

        harness.add(ID, &scene_point_watcher(TEYVAT, &[DOMAIN, WAYPOINT]));
        harness.add(island, &scene_point_watcher(ISLAND, &[DOMAIN]));

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
        assert_eq!(harness.progress(island).unwrap().cur, 0);
    }

    fn kill(harness: &mut Harness, group: u32, config_id: u32) {
        harness.feed(WatcherEvent::MonsterKilled {
            group_id: GroupId(group),
            config_id: ConfigId(config_id),
        });
    }

    #[test]
    fn kill_group_monster_counts_kills_in_the_listed_groups() {
        let mut harness = Harness::new();
        let watcher = config(
            WatcherTriggerType::KillGroupMonster,
            ["133002418,133002419", "", "", "", ""],
            5,
        );
        harness.add(ID, &watcher);

        kill(&mut harness, 133_002_418, 1);
        kill(&mut harness, 133_002_419, 2);
        kill(&mut harness, 133_002_420, 3);

        assert_eq!(harness.progress(ID).unwrap().cur, 2);
    }

    #[test]
    fn kill_group_specific_monster_needs_group_and_config() {
        let mut harness = Harness::new();
        let watcher = config(
            WatcherTriggerType::KillGroupSpecificMonster,
            ["133002418", "418001", "", "", ""],
            1,
        );
        harness.add(ID, &watcher);

        kill(&mut harness, 133_002_418, 418_002);
        assert_eq!(harness.progress(ID).unwrap().cur, 0);
        kill(&mut harness, 133_002_418, 418_001);

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
    }

    const FIRST_BOSS: u32 = 21_020_101;
    const SECOND_BOSS: u32 = 22_010_101;

    fn hate_kill(harness: &mut Harness, monster_id: u32) {
        harness.feed(WatcherEvent::BossKilledByHate {
            monster_id: MonsterId(monster_id),
        });
    }

    #[test]
    fn battle_for_monster_die_or_counts_every_listed_kill() {
        let mut harness = Harness::new();
        let watcher = config(
            WatcherTriggerType::BattleForMonsterDieOr,
            ["21020101,22010101", "", "", "", ""],
            3,
        );
        harness.add(ID, &watcher);

        hate_kill(&mut harness, FIRST_BOSS);
        hate_kill(&mut harness, 21_010_101);
        hate_kill(&mut harness, FIRST_BOSS);
        hate_kill(&mut harness, SECOND_BOSS);

        assert_eq!(harness.progress(ID).unwrap().cur, 3);
    }

    #[test]
    fn battle_for_monster_die_and_waits_for_every_listed_monster() {
        let mut harness = Harness::new();
        let watcher = config(
            WatcherTriggerType::BattleForMonsterDieAnd,
            ["21020101,22010101", "", "", "", ""],
            1,
        );
        harness.add(ID, &watcher);

        hate_kill(&mut harness, FIRST_BOSS);
        hate_kill(&mut harness, FIRST_BOSS);
        hate_kill(&mut harness, 21_010_101);
        assert_eq!(harness.progress(ID).unwrap().cur, 0);
        hate_kill(&mut harness, SECOND_BOSS);

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
    }

    #[test]
    fn battle_for_monster_die_and_keeps_its_kills_while_dormant() {
        let mut harness = Harness::new();
        let watcher = config(
            WatcherTriggerType::BattleForMonsterDieAnd,
            ["21020101,22010101", "", "", "", ""],
            1,
        );
        harness.add(ID, &watcher);
        hate_kill(&mut harness, FIRST_BOSS);

        harness.run(|world, player| {
            let saved = crate::api::take(world, player, ID).unwrap();
            let mut watchers = world.get_mut::<crate::Watchers>(player).unwrap();
            watchers.dormant.insert(ID, saved);
        });
        harness.add(ID, &watcher);
        hate_kill(&mut harness, SECOND_BOSS);

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
    }

    fn waypoint_watcher() -> crate::WatcherConfig {
        config(
            WatcherTriggerType::UnlockSpecificTransPoint,
            ["3", "547", "", "", ""],
            1,
        )
    }

    #[test]
    fn unlock_specific_trans_point_counts_only_its_point() {
        let mut harness = Harness::new();
        harness.add(ID, &waypoint_watcher());

        harness.unlock_point(TEYVAT, OTHER_WAYPOINT);
        assert_eq!(harness.progress(ID).unwrap().cur, 0);
        harness.unlock_point(TEYVAT, WAYPOINT);

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
    }

    #[test]
    fn unlock_specific_trans_point_refreshes_from_an_unlocked_point() {
        let mut harness = Harness::new();
        harness.unlock_point(TEYVAT, WAYPOINT);

        harness.add(ID, &waypoint_watcher());

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
    }

    fn trans_point_watcher(city: &str, normal: &str, areas: &str) -> crate::WatcherConfig {
        config(
            WatcherTriggerType::UnlockTransPoint,
            [city, normal, areas, "", ""],
            10,
        )
    }

    fn unlock_all(harness: &mut Harness, points: &[PointId]) {
        for &point in points {
            harness.unlock_point(TEYVAT, point);
        }
    }

    #[test]
    fn unlock_trans_point_counts_statues_and_domains_unless_normal() {
        let mut harness = Harness::new();
        let normal = WatcherId::new(WatcherKind::MpPlay, 2);
        harness.add(ID, &trans_point_watcher("", "", ""));
        harness.add(normal, &trans_point_watcher("0", "1", ""));

        unlock_all(&mut harness, &[WAYPOINT, STATUE, DOMAIN]);

        assert_eq!(harness.progress(ID).unwrap().cur, 3);
        assert_eq!(harness.progress(normal).unwrap().cur, 1);
    }

    #[test]
    fn unlock_trans_point_reads_the_point_city() {
        let mut harness = Harness::new();
        let elsewhere = WatcherId::new(WatcherKind::MpPlay, 2);
        harness.add(ID, &trans_point_watcher("1", "1", ""));
        harness.add(elsewhere, &trans_point_watcher("2", "1", ""));

        unlock_all(&mut harness, &[WAYPOINT, FAR_WAYPOINT]);

        assert_eq!(harness.progress(ID).unwrap().cur, 2);
        assert_eq!(harness.progress(elsewhere).unwrap().cur, 0);
    }

    #[test]
    fn unlock_trans_point_counts_only_the_listed_areas() {
        let mut harness = Harness::new();
        harness.add(ID, &trans_point_watcher("1", "1", "2,3"));

        unlock_all(&mut harness, &[WAYPOINT, FAR_WAYPOINT]);

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
    }

    #[test]
    fn unlock_trans_point_refreshes_from_the_city_scenes_only() {
        let mut harness = Harness::new();
        unlock_all(&mut harness, &[WAYPOINT, OTHER_WAYPOINT, STATUE]);
        harness.unlock_point(ISLAND, ISLAND_WAYPOINT);

        harness.add(ID, &trans_point_watcher("0", "1", ""));

        assert_eq!(harness.progress(ID).unwrap().cur, 2);
    }

    #[test]
    fn unlock_trans_point_counts_a_live_unlock_outside_the_city_scenes() {
        let mut harness = Harness::new();
        harness.add(ID, &trans_point_watcher("0", "1", ""));

        harness.unlock_point(ISLAND, ISLAND_WAYPOINT);

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
    }

    #[test]
    fn entering_a_dungeon_does_not_count_as_leaving_one() {
        let mut harness = Harness::new();
        harness.enter_dungeon();
        let watcher = config(
            WatcherTriggerType::EnterSceneNotDungeon,
            ["", "", "", "", ""],
            1,
        );
        harness.add(ID, &watcher);

        harness.feed(WatcherEvent::SceneEntered {
            scene: SceneClass::Dungeon,
        });
        assert_eq!(harness.progress(ID).unwrap().cur, 0);
        harness.feed(WatcherEvent::SceneEntered {
            scene: SceneClass::Other,
        });

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
    }

    #[test]
    fn bounce_conjuring_finish_count_counts_only_its_gallery_timing_out() {
        let mut harness = Harness::new();
        let watcher = config(
            WatcherTriggerType::BounceConjuringFinishCount,
            ["7006", "", "", "", ""],
            2,
        );
        harness.add(ID, &watcher);

        harness.feed(WatcherEvent::GalleryTimeUp { gallery_id: 7006 });
        harness.feed(WatcherEvent::GalleryTimeUp { gallery_id: 7007 });

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
    }

    fn settled(play_type: u32, is_win: bool, kills: i64) -> WatcherEvent {
        WatcherEvent::ScenePlayBattleSettled {
            play_id: 3,
            play_type,
            is_win,
            values: BTreeMap::from([("AVATAR_ICESHIELD_KILL_COUNT".to_owned(), kills)]),
        }
    }

    fn settle_result(score: u32, battle_world_level: u32, finished: &[u32]) -> WatcherEvent {
        WatcherEvent::ScenePlayBattleSettleResult {
            is_win: true,
            score,
            battle_world_level,
            finished_watchers: finished.iter().copied().collect(),
        }
    }

    #[test]
    fn mp_play_battle_win_counts_only_won_battles_of_its_play_type() {
        let mut harness = Harness::new();
        let watcher = config(
            WatcherTriggerType::MpPlayBattleWin,
            ["3", "", "", "", ""],
            5,
        );
        harness.add(ID, &watcher);

        harness.feed(settled(3, true, 0));
        harness.feed(settled(3, false, 0));
        harness.feed(settled(1, true, 0));

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
    }

    #[test]
    fn mp_play_group_statistic_compares_the_players_uid_value_by_its_ordering() {
        let mut harness = Harness::new();
        let at_least = |bound: &str| {
            config(
                WatcherTriggerType::MpPlayGroupStatistic,
                ["AVATAR_ICESHIELD_KILL_COUNT", bound, "4", "", ""],
                5,
            )
        };
        let none = config(
            WatcherTriggerType::MpPlayGroupStatistic,
            ["AVATAR_ICESHIELD_KILL_COUNT", "0", "1", "", ""],
            5,
        );
        let unknown = config(
            WatcherTriggerType::MpPlayGroupStatistic,
            ["AVATAR_ICESHIELD_KILL_COUNT", "0", "9", "", ""],
            5,
        );
        let (none_id, unknown_id) = (
            WatcherId::new(WatcherKind::MpPlay, 2),
            WatcherId::new(WatcherKind::MpPlay, 3),
        );
        harness.add(ID, &at_least("2"));
        harness.add(none_id, &none);
        harness.add(unknown_id, &unknown);

        harness.feed(settled(3, false, 2));
        harness.feed(settled(3, true, 1));
        harness.feed(settled(3, true, 0));

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
        assert_eq!(harness.progress(none_id).unwrap().cur, 1);
        assert_eq!(harness.progress(unknown_id).unwrap().cur, 0);
    }

    #[test]
    fn reach_mp_play_score_needs_the_score_in_a_world_no_lower_than_the_players_own() {
        let mut harness = Harness::new();
        harness.run(|world, player| set_prop(world, player, PlayerProp::WorldLevel, 3));
        let watcher = config(
            WatcherTriggerType::ReachMpPlayScore,
            ["3", "300", "", "", ""],
            5,
        );
        harness.add(ID, &watcher);

        harness.feed(settle_result(300, 3, &[]));
        harness.feed(settle_result(299, 8, &[]));
        harness.feed(settle_result(500, 2, &[]));

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
    }

    #[test]
    fn reach_mp_play_record_needs_its_mp_play_watcher_finished_at_the_win() {
        let mut harness = Harness::new();
        let watcher = config(
            WatcherTriggerType::ReachMpPlayRecord,
            ["3", "3010116", "", "", ""],
            5,
        );
        harness.add(ID, &watcher);

        harness.feed(settle_result(0, 0, &[3_010_116]));
        harness.feed(settle_result(0, 0, &[3_010_115]));

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
    }

    fn battle_settled(play_type: u32, is_win: bool, score: u32, team_score: u32) -> WatcherEvent {
        WatcherEvent::MpPlayBattleSettled {
            play_type,
            is_win,
            score,
            team_score,
            battle_world_level: 3,
        }
    }

    #[test]
    fn crucible_element_score_adds_each_crucible_battles_own_score_won_or_lost() {
        let mut harness = Harness::new();
        let watcher = config(
            WatcherTriggerType::CrucibleElementScore,
            ["", "", "", "", ""],
            10_000,
        );
        harness.add(ID, &watcher);

        harness.feed(battle_settled(1, true, 1_200, 500));
        harness.feed(battle_settled(1, false, 300, 0));
        harness.feed(battle_settled(3, true, 4_000, 500));

        assert_eq!(harness.progress(ID).unwrap().cur, 1_500);
    }

    #[test]
    fn crucible_world_level_score_needs_a_win_scoring_its_bound_at_the_own_world_level() {
        let mut harness = Harness::new();
        harness.run(|world, player| set_prop(world, player, PlayerProp::WorldLevel, 3));
        let watcher = config(
            WatcherTriggerType::CrucibleWorldLevelScore,
            ["720", "", "", "", ""],
            5,
        );
        harness.add(ID, &watcher);

        harness.feed(battle_settled(1, true, 0, 720));
        harness.feed(battle_settled(1, true, 0, 719));
        harness.feed(battle_settled(1, false, 0, 900));
        harness.feed(WatcherEvent::MpPlayBattleSettled {
            play_type: 1,
            is_win: true,
            score: 0,
            team_score: 900,
            battle_world_level: 4,
        });

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
    }

    #[test]
    fn crucible_max_score_and_max_ball_count_each_title() {
        let mut harness = Harness::new();
        let ball = WatcherId::new(WatcherKind::MpPlay, 2);
        harness.add(
            ID,
            &config(
                WatcherTriggerType::CrucibleMaxScore,
                ["", "", "", "", ""],
                5,
            ),
        );
        harness.add(
            ball,
            &config(WatcherTriggerType::CrucibleMaxBall, ["", "", "", "", ""], 5),
        );

        harness.feed(WatcherEvent::CrucibleMaxScore);
        harness.feed(WatcherEvent::CrucibleMaxBall);
        harness.feed(WatcherEvent::CrucibleMaxBall);

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
        assert_eq!(harness.progress(ball).unwrap().cur, 2);
    }

    #[test]
    fn crucible_submit_ball_counts_its_element_or_any_for_zero() {
        let mut harness = Harness::new();
        let any = WatcherId::new(WatcherKind::MpPlay, 2);
        let water = config(
            WatcherTriggerType::CrucibleSubmitBall,
            ["2", "", "", "", ""],
            10,
        );
        harness.add(ID, &water);
        harness.add(
            any,
            &config(
                WatcherTriggerType::CrucibleSubmitBall,
                ["0", "", "", "", ""],
                20,
            ),
        );

        let submit = |element_type, num| WatcherEvent::CrucibleBallSubmitted { element_type, num };
        harness.feed(submit(2, 4));
        harness.feed(submit(1, 3));

        assert_eq!(harness.progress(ID).unwrap().cur, 4);
        assert_eq!(harness.progress(any).unwrap().cur, 7);
    }

    #[test]
    fn enter_vehicle_counts_each_boarding_of_its_type() {
        let mut harness = Harness::new();
        let watcher = config(WatcherTriggerType::EnterVehicle, ["2", "", "", "", ""], 2);
        harness.add(ID, &watcher);

        harness.feed(WatcherEvent::VehicleEntered { vehicle_type: 2 });
        harness.feed(WatcherEvent::VehicleEntered { vehicle_type: 1 });
        harness.feed(WatcherEvent::VehicleExited {
            vehicle_type: 2,
            seated_s: 600,
        });

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
    }

    #[test]
    fn vehicle_duration_needs_its_type_seated_at_least_its_seconds() {
        let mut harness = Harness::new();
        let watcher = config(
            WatcherTriggerType::VehicleDuration,
            ["2", "180", "", "", ""],
            5,
        );
        harness.add(ID, &watcher);
        let exited = |vehicle_type, seated_s| WatcherEvent::VehicleExited {
            vehicle_type,
            seated_s,
        };

        harness.feed(exited(2, 179));
        harness.feed(exited(1, 600));
        harness.feed(WatcherEvent::VehicleEntered { vehicle_type: 2 });
        assert_eq!(harness.progress(ID).unwrap().cur, 0);
        harness.feed(exited(2, 180));
        harness.feed(exited(2, 900));

        assert_eq!(harness.progress(ID).unwrap().cur, 2);
    }

    #[test]
    fn vehicle_friends_counts_each_swap_of_its_type() {
        let mut harness = Harness::new();
        let watcher = config(
            WatcherTriggerType::VehicleFriends,
            ["2", "1", "", "", ""],
            2,
        );
        harness.add(ID, &watcher);

        harness.feed(WatcherEvent::VehicleEntered { vehicle_type: 2 });
        harness.feed(WatcherEvent::VehicleFriends { vehicle_type: 3 });
        assert_eq!(harness.progress(ID).unwrap().cur, 0);
        harness.feed(WatcherEvent::VehicleFriends { vehicle_type: 2 });

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
    }

    #[test]
    fn vehicle_dash_needs_its_type_dashing_at_least_its_seconds() {
        let mut harness = Harness::new();
        let watcher = config(WatcherTriggerType::VehicleDash, ["2", "15", "", "", ""], 2);
        harness.add(ID, &watcher);
        let dashed = |vehicle_type, dash_s| WatcherEvent::VehicleDashed {
            vehicle_type,
            dash_s,
        };

        harness.feed(dashed(2, 14));
        harness.feed(dashed(3, 20));
        assert_eq!(harness.progress(ID).unwrap().cur, 0);
        harness.feed(dashed(2, 15));

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
    }

    #[test]
    fn vehicle_killed_by_monster_counts_only_its_type_killed_by_a_monster() {
        let mut harness = Harness::new();
        let watcher = config(
            WatcherTriggerType::VehicleKilledByMonster,
            ["2", "1", "", "", ""],
            2,
        );
        harness.add(ID, &watcher);
        let killed = |vehicle_type, by_monster| WatcherEvent::VehicleKilled {
            vehicle_type,
            by_monster,
        };

        harness.feed(killed(2, false));
        harness.feed(killed(3, true));
        harness.feed(killed(2, true));

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
    }

    fn area_watcher(areas: &str) -> crate::state::WatcherConfig {
        config(WatcherTriggerType::UnlockArea, [areas, "", "", "", ""], 1)
    }

    #[test]
    fn unlock_area_finishes_once_every_listed_area_is_unlocked() {
        let mut harness = Harness::new();
        harness.add(ID, &area_watcher("1;2"));

        harness.unlock_area(TEYVAT, AREA);
        assert_eq!(harness.progress(ID).unwrap().cur, 0);
        harness.unlock_area(TEYVAT, FAR_AREA);

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
    }

    #[test]
    fn unlock_area_keeps_an_area_unlocked_before_the_add() {
        let mut harness = Harness::new();
        harness.unlock_area(TEYVAT, AREA);

        harness.add(ID, &area_watcher("1;2"));
        let added = harness.progress(ID).unwrap().cur;
        harness.unlock_area(TEYVAT, FAR_AREA);

        assert_eq!((added, harness.progress(ID).unwrap().cur), (0, 1));
    }

    #[test]
    fn unlock_area_refresh_finishes_when_every_area_was_unlocked() {
        let mut harness = Harness::new();
        harness.unlock_area(TEYVAT, AREA);
        harness.unlock_area(TEYVAT, FAR_AREA);

        harness.add(ID, &area_watcher("1;2"));

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
    }

    #[test]
    fn unlock_area_counts_an_area_of_another_scene_from_its_event() {
        let mut harness = Harness::new();
        harness.add(ID, &area_watcher("600"));

        harness.feed(WatcherEvent::AreaUnlocked {
            scene_id: ISLAND,
            area_id: 600,
        });

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
    }

    #[test]
    fn unlock_any_specific_area_finishes_on_any_listed_area_of_its_scene() {
        let mut harness = Harness::new();
        let watcher = config(
            WatcherTriggerType::UnlockAnySpecificArea,
            ["3", "2,9", "", "", ""],
            1,
        );
        harness.add(ID, &watcher);

        harness.unlock_area(TEYVAT, AREA);
        assert_eq!(harness.progress(ID).unwrap().cur, 0);
        harness.unlock_area(TEYVAT, FAR_AREA);

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
    }

    #[test]
    fn unlock_any_specific_area_skips_a_listed_area_unlocked_in_another_scene() {
        let mut harness = Harness::new();
        let watcher = config(
            WatcherTriggerType::UnlockAnySpecificArea,
            ["5", "1", "", "", ""],
            1,
        );
        harness.add(ID, &watcher);

        harness.unlock_area(TEYVAT, AREA);

        assert_eq!(harness.progress(ID).unwrap().cur, 0);
    }

    #[test]
    fn unlock_any_specific_area_refresh_counts_an_area_unlocked_before_the_add() {
        let mut harness = Harness::new();
        harness.unlock_area(TEYVAT, FAR_AREA);
        let watcher = |scene| {
            config(
                WatcherTriggerType::UnlockAnySpecificArea,
                [scene, "2", "", "", ""],
                1,
            )
        };
        let island_id = WatcherId::new(WatcherKind::MpPlay, 2);

        harness.add(ID, &watcher("3"));
        harness.add(island_id, &watcher("5"));

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
        assert_eq!(harness.progress(island_id).unwrap().cur, 0);
    }

    #[test]
    fn multi_scene_unlock_any_specific_area_finishes_on_an_area_of_any_scene() {
        let mut harness = Harness::new();
        let watcher = config(
            WatcherTriggerType::MultiSceneUnlockAnySpecificArea,
            ["9,600", "", "", "", ""],
            1,
        );
        harness.add(ID, &watcher);

        harness.unlock_area(TEYVAT, AREA);
        assert_eq!(harness.progress(ID).unwrap().cur, 0);
        harness.unlock_area(ISLAND, ISLAND_AREA);

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
    }

    #[test]
    fn multi_scene_unlock_any_specific_area_refresh_reads_each_area_in_its_own_scene() {
        let mut harness = Harness::new();
        harness.unlock_area(ISLAND, ISLAND_AREA);
        let unlocked = config(
            WatcherTriggerType::MultiSceneUnlockAnySpecificArea,
            ["1,600", "", "", "", ""],
            1,
        );
        let locked = config(
            WatcherTriggerType::MultiSceneUnlockAnySpecificArea,
            ["1,2", "", "", "", ""],
            1,
        );
        let locked_id = WatcherId::new(WatcherKind::MpPlay, 2);

        harness.add(ID, &unlocked);
        harness.add(locked_id, &locked);

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
        assert_eq!(harness.progress(locked_id).unwrap().cur, 0);
    }

    fn open_chest(harness: &mut Harness, scene_id: SceneId, area_id: u32) {
        harness.feed(WatcherEvent::ChestOpened {
            scene_id,
            gadget_id: CHEST,
            area_id,
            group_area_id: 0,
        });
    }

    fn chest_watcher(city: &str, areas: &str) -> crate::state::WatcherConfig {
        let gadgets = format!("{};70210002", CHEST.0);
        config(
            WatcherTriggerType::OpenWorldChest,
            [&gadgets, city, areas, "", ""],
            10,
        )
    }

    #[test]
    fn open_world_chest_counts_listed_chests_in_a_world_scene_only() {
        let mut harness = Harness::new();
        harness.add(ID, &chest_watcher("", ""));

        open_chest(&mut harness, TEYVAT, AREA);
        open_chest(&mut harness, DUNGEON_SCENE, AREA);
        harness.feed(WatcherEvent::ChestOpened {
            scene_id: TEYVAT,
            gadget_id: GadgetId(70_210_003),
            area_id: AREA,
            group_area_id: 0,
        });

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
    }

    #[test]
    fn open_world_chest_filters_by_the_area_s_city_and_the_listed_areas() {
        let mut harness = Harness::new();
        harness.add(ID, &chest_watcher("1", &AREA.to_string()));

        open_chest(&mut harness, TEYVAT, AREA);
        open_chest(&mut harness, TEYVAT, FAR_AREA);
        open_chest(&mut harness, TEYVAT, 0);

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
    }

    #[test]
    fn teleport_with_certain_portal_counts_its_point_in_the_main_scene_only() {
        let mut harness = Harness::new();
        let portal = config(
            WatcherTriggerType::TeleportWithCertainPortal,
            ["547", "", "", "", ""],
            2,
        );
        harness.add(ID, &portal);
        let jump = |scene_id, point_id| WatcherEvent::PointJumped { scene_id, point_id };

        harness.feed(jump(TEYVAT, WAYPOINT));
        harness.feed(jump(TEYVAT, OTHER_WAYPOINT));
        harness.feed(jump(ISLAND, WAYPOINT));

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
    }
}
