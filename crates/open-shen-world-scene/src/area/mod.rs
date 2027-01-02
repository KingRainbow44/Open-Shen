pub mod play;

use std::collections::{BTreeMap, BTreeSet};

use bevy_ecs::query::QueryState;
use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    EnterWorldAreaReq, EnterWorldAreaRsp, MapLayerInfo, PlayerWorldSceneInfo,
    PlayerWorldSceneInfoListNotify, SceneForceLockNotify, SceneForceUnlockNotify,
};
use open_shen_resources::{AreaPolygon, SceneTables, Table, WorldAreaRow, WorldAreaType};
use open_shen_types::{Retcode, SceneId, SceneType, Uid, Vec3};
use tracing::debug;

use crate::config::WorldSceneConfig;
use crate::enter::ScenePresence;
use crate::events::{WorldAreaEntered, WorldSceneListSent};
use crate::ids::AreaId;
use crate::ids::SceneTagId;
use crate::movement::location::PlayerLocation;
use crate::plugin::default_main_scene;
use crate::scene::tags::{active_scene_tags, own_world_tags, scene_tags_with};
use crate::scene::{SceneRoot, scene_entity};
use crate::world::WorldState;

/// The `EnterWorldAreaReq.area_type` value this crate records.
///
/// Any other value is answered without recording.
const AREA_TYPE_LEVEL1: u32 = 1;
const AREA_TYPE_LEVEL2: u32 = 2;

#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CurrentArea {
    pub scene: SceneId,
    pub level1: AreaId,
    pub level2: AreaId,
}

/// The scene info list of this world's owner.
pub(crate) fn world_scene_info_list(world: &World) -> PlayerWorldSceneInfoListNotify {
    let state = world.resource::<WorldState>();
    let facts = world
        .resource::<PlayerIndex>()
        .get(state.owner)
        .and_then(|owner| world.get::<SceneUnlockFacts>(owner));

    scene_info_list(world, state.main_scene, facts, |scene_id| {
        active_scene_tags(world, scene_id)
    })
}

/// `player`'s own big world, from what the player carries.
pub(crate) fn own_scene_info_list(world: &World, player: Entity) -> PlayerWorldSceneInfoListNotify {
    let main_scene = default_main_scene(&world.resource::<GameData>().0);
    let facts = world.get::<SceneUnlockFacts>(player);
    let own = own_world_tags(world, player);

    scene_info_list(world, Some(main_scene), facts, |scene_id| {
        let ops = own.0.get(&scene_id).map_or(&[][..], Vec::as_slice);
        scene_tags_with(world, scene_id, ops)
    })
}

/// Every big-world scene, ascending, the main one unlocked.
fn scene_info_list(
    world: &World,
    main_scene: Option<SceneId>,
    facts: Option<&SceneUnlockFacts>,
    tags: impl Fn(SceneId) -> Vec<SceneTagId>,
) -> PlayerWorldSceneInfoListNotify {
    let mut scenes: Vec<SceneId> = world
        .resource::<GameData>()
        .0
        .scene()
        .scenes
        .iter()
        .filter(|row| row.scene_type == SceneType::World)
        .map(|row| row.id)
        .collect();
    scenes.sort();
    let info_list = scenes
        .into_iter()
        .map(|scene_id| {
            let unlocked = main_scene == Some(scene_id)
                || facts.is_some_and(|facts| facts.unlocked_scenes.contains(&scene_id));
            let map_layer_info = facts.and_then(|facts| map_layer_info(facts, scene_id));
            PlayerWorldSceneInfo {
                scene_id: scene_id.0,
                is_locked: !unlocked,
                scene_tag_id_list: tags(scene_id).into_iter().map(|tag| tag.0).collect(),
                map_layer_info,
                ..PlayerWorldSceneInfo::default()
            }
        })
        .collect();

    PlayerWorldSceneInfoListNotify {
        info_list,
        unlocked_map_tag_id_list: facts
            .map(|facts| facts.map_tags.iter().copied().collect())
            .unwrap_or_default(),
        ..PlayerWorldSceneInfoListNotify::default()
    }
}

pub(crate) fn world_map_layers(world: &World, scene_id: SceneId) -> Option<MapLayerInfo> {
    let owner = world.resource::<WorldState>().owner;
    let player = world.resource::<PlayerIndex>().get(owner)?;

    map_layer_info(world.get::<SceneUnlockFacts>(player)?, scene_id)
}

/// The 7.2 client adds its default layers to the list and shows only the listed groups.
fn map_layer_info(facts: &SceneUnlockFacts, scene_id: SceneId) -> Option<MapLayerInfo> {
    let layers = facts.map_layers.get(&scene_id);
    let groups = facts.map_layer_groups.get(&scene_id);
    if layers.is_none() && groups.is_none() {
        return None;
    }

    let list = |ids: Option<&BTreeSet<u32>>| ids.into_iter().flatten().copied().collect();

    Some(MapLayerInfo {
        unlock_map_layer_list: list(layers),
        unlock_map_layer_group_list: list(groups),
        ..MapLayerInfo::default()
    })
}

/// Sends this world's scene list, then the owner's loaded home.
pub(crate) fn broadcast_world_scene_list(world: &mut World, except: Option<Uid>) {
    let list = world_scene_info_list(world);
    send(world, Recipient::World { except }, list.clone());
    let owner = world.resource::<WorldState>().owner;
    emit(world, WorldSceneListSent { owner, list });
}

/// Cached fact on the owner's player entity, written only by the game from the unlock events.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct SceneUnlockFacts {
    pub unlocked_scenes: BTreeSet<SceneId>,
    pub forces: BTreeMap<SceneId, BTreeSet<u32>>,
    /// Every scene holding a map layer, with its unlocked ones.
    pub map_layers: BTreeMap<SceneId, BTreeSet<u32>>,
    /// The same scenes, with the map layer groups each shows.
    pub map_layer_groups: BTreeMap<SceneId, BTreeSet<u32>>,
    /// The nations the map's region switcher lists.
    pub map_tags: BTreeSet<u32>,
}

/// The unlocked forces of a scene no save keeps.
///
/// Dies with it.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct InstanceForces(BTreeSet<u32>);

/// The owner's facts as of the last resend, so a change sends only what moved, runtime only.
#[derive(Component, Debug, Default)]
pub(crate) struct ShownUnlocks(SceneUnlockFacts);

/// A level 1 area outside every city fails.
pub(crate) fn on_enter_world_area(
    world: &mut World,
    ctx: &HandlerCtx,
    req: EnterWorldAreaReq,
) -> EnterWorldAreaRsp {
    let refuse =
        |retcode: Retcode| EnterWorldAreaRsp { retcode: retcode.0, ..EnterWorldAreaRsp::default() };
    let Some(presence) = world.get::<ScenePresence>(ctx.player).copied() else {
        return refuse(Retcode::FAIL);
    };

    let data = world.resource::<GameData>().0.clone();
    let rows = &data.scene().world_areas;
    let unknown = || {
        debug!(
            "{} entered unknown area {} of type {}",
            ctx.uid, req.area_id, req.area_type
        );
        refuse(Retcode::FAIL)
    };

    let Ok(levels) = area_levels(rows, req.area_type, req.area_id) else {
        return unknown();
    };

    let Some((level1, level2)) = levels else {
        return echo(&req);
    };

    // The area clears before the level 1 lookup, so a failed lookup leaves none.
    world.entity_mut(ctx.player).remove::<CurrentArea>();
    let Some(row) = find_area(rows, WorldAreaType::Level1, level1) else {
        return unknown();
    };

    let in_city = data
        .scene()
        .cities
        .iter()
        .any(|city| city.area_id_vec.contains(&level1));
    if !in_city {
        debug!("{} entered area {level1}, which is in no city", ctx.uid);
        return refuse(Retcode::FAIL);
    }

    let area = CurrentArea {
        scene: row.scene_id,
        level1: AreaId(level1),
        level2: AreaId(level2),
    };

    if world.resource::<WorldSceneConfig>().area_polygon_check {
        let pos = world
            .get::<PlayerLocation>(ctx.player)
            .map(|location| location.pos);
        if !stands_in(data.scene(), presence.scene_id, &area, pos) {
            debug!(
                "{} entered area {} of scene {} from outside it",
                ctx.uid, level1, area.scene
            );
            return refuse(Retcode::AREA_NOT_IN_SCENE);
        }
    }

    world.entity_mut(ctx.player).insert(area);
    let entered = WorldAreaEntered {
        uid: ctx.uid,
        scene_id: area.scene,
        area_type: req.area_type,
        area_id: AreaId(req.area_id),
    };

    emit(world, entered);

    echo(&req)
}

/// Batched avatar moves trail the client, which asks as soon as its own position crosses.
const POLYGON_MARGIN_M: f32 = 10.0;

/// Whether the player is in the area's scene and within the margin of its level-1 polygon.
///
/// A missing polygon or position counts as outside.
fn stands_in(tables: &SceneTables, scene: SceneId, area: &CurrentArea, pos: Option<Vec3>) -> bool {
    let polygon = tables
        .world_area_shapes
        .get(&area.scene)
        .and_then(|shapes| shapes.level1.get(&area.level1.0));
    let near = |(polygon, pos): (&AreaPolygon, Vec3)| {
        polygon.contains(pos) || polygon.distance_xz(pos) <= POLYGON_MARGIN_M
    };

    area.scene == scene && polygon.zip(pos).is_some_and(near)
}

/// The enterable level 1 polygon holding `pos`, else a held area of `scene` no shape disproves.
pub(crate) fn login_area(
    tables: &SceneTables,
    scene: SceneId,
    pos: Vec3,
    held: Option<CurrentArea>,
) -> Option<CurrentArea> {
    let held = held.filter(|area| area.scene == scene);
    let shapes = tables.world_area_shapes.get(&scene);
    let shaped =
        |level1: AreaId| shapes.is_some_and(|shapes| shapes.level1.contains_key(&level1.0));
    let around = shapes.and_then(|shapes| {
        shapes
            .level1
            .iter()
            .find(|&(&id, polygon)| polygon.contains(pos) && enterable(tables, scene, id))
    });

    let Some((&level1, _)) = around else {
        return held.filter(|area| !shaped(area.level1));
    };

    let level2 = held
        .filter(|area| area.level1.0 == level1)
        .map_or(AreaId(0), |area| area.level2);

    Some(CurrentArea { scene, level1: AreaId(level1), level2 })
}

/// What a level 1 report would be accepted for: a row of this scene listed in a city.
fn enterable(tables: &SceneTables, scene: SceneId, level1: u32) -> bool {
    let in_scene = find_area(&tables.world_areas, WorldAreaType::Level1, level1)
        .is_some_and(|row| row.scene_id == scene);
    in_scene
        && tables
            .cities
            .iter()
            .any(|city| city.area_id_vec.contains(&level1))
}

fn echo(req: &EnterWorldAreaReq) -> EnterWorldAreaRsp {
    EnterWorldAreaRsp {
        retcode: Retcode::SUCC.0,
        area_type: req.area_type,
        area_id: req.area_id,
        ..EnterWorldAreaRsp::default()
    }
}

/// `None` for an area type that is ignored, `Err` for a level 2 id with no row.
fn area_levels(
    rows: &Table<WorldAreaRow>,
    area_type: u32,
    area_id: u32,
) -> Result<Option<(u32, u32)>, ()> {
    match area_type {
        AREA_TYPE_LEVEL1 => Ok(Some((area_id, 0))),
        AREA_TYPE_LEVEL2 => {
            let row = find_area(rows, WorldAreaType::Level2, area_id).ok_or(())?;
            Ok(Some((row.area_id1, area_id)))
        }
        _ => Ok(None),
    }
}

/// Level 1 rows are keyed by `areaID1`, level 2 rows by `areaID2`.
fn find_area(
    rows: &Table<WorldAreaRow>,
    area_type: WorldAreaType,
    area_id: u32,
) -> Option<&WorldAreaRow> {
    rows.iter().find(|row| {
        let key = match area_type {
            WorldAreaType::Level1 => row.area_id1,
            _ => row.area_id2,
        };
        row.area_type == area_type && key == area_id
    })
}

/// React: the owner's unlock facts changed.
///
/// An owner between scenes gets them from its burst.
pub(crate) fn resend_unlock_facts(
    world: &mut World,
    facts: &mut QueryState<FactsQuery, FactsFilter>,
) {
    let owner = world.resource::<WorldState>().owner;
    let Some((player, now)) = facts
        .iter(world)
        .find(|(_, uid, _)| uid.0 == owner)
        .map(|(player, _, facts)| (player, facts.clone()))
    else {
        return;
    };

    let shown = world.entity_mut(player).take::<ShownUnlocks>();
    let first = shown.is_none();
    let shown = shown.unwrap_or_default().0;
    world.entity_mut(player).insert(ShownUnlocks(now.clone()));

    // Resent only on scene (un)locks, not entry or force; layers and map tags ride along.
    let big = world.resource::<WorldOwner>().kind == WorldKind::Big;
    let moved = now.unlocked_scenes != shown.unlocked_scenes
        || now.map_layers != shown.map_layers
        || now.map_layer_groups != shown.map_layer_groups
        || now.map_tags != shown.map_tags;
    if big && !first && moved {
        let except = world
            .get::<ScenePresence>(player)
            .is_none()
            .then_some(owner);
        broadcast_world_scene_list(world, except);
    }

    // The entering owner's burst carries the forces; they go out only on a change.
    if first {
        return;
    }

    let scenes: BTreeSet<SceneId> = now
        .forces
        .keys()
        .chain(shown.forces.keys())
        .copied()
        .collect();
    for scene_id in scenes {
        send_force_changes(world, scene_id, &shown, &now);
    }
}

/// The owner's saved set in a player scene, else the instance's.
pub fn scene_forces(world: &World, scene: Entity) -> BTreeSet<u32> {
    let Some(root) = world.get::<SceneRoot>(scene) else {
        return BTreeSet::new();
    };

    if !root.kind.is_player_scene() {
        return world
            .get::<InstanceForces>(scene)
            .map(|forces| forces.0.clone())
            .unwrap_or_default();
    }

    let owner = world.resource::<WorldState>().owner;

    world
        .resource::<PlayerIndex>()
        .get(owner)
        .and_then(|player| world.get::<SceneUnlockFacts>(player))
        .and_then(|facts| facts.forces.get(&root.id))
        .cloned()
        .unwrap_or_default()
}

/// Unlocks a force on a scene no save keeps.
///
/// False when it already was.
pub fn unlock_instance_force(world: &mut World, scene: Entity, force: u32) -> bool {
    let mut forces = world
        .entity_mut(scene)
        .take::<InstanceForces>()
        .unwrap_or_default();
    let added = forces.0.insert(force);
    world.entity_mut(scene).insert(forces);
    if added {
        send(world, in_scene(scene), unlock_notify(force));
    }

    added
}

/// Locks a force on a scene no save keeps.
///
/// False when it was not unlocked.
pub fn lock_instance_force(world: &mut World, scene: Entity, force: u32) -> bool {
    let removed = world
        .get_mut::<InstanceForces>(scene)
        .is_some_and(|mut forces| forces.0.remove(&force));
    if removed {
        send(world, in_scene(scene), lock_notify(force));
    }

    removed
}

/// A dungeon restart keeps the scene entity, but its forces start empty.
pub fn reset_instance_forces(world: &mut World, scene: Entity) {
    let Some(forces) = world.entity_mut(scene).take::<InstanceForces>() else {
        return;
    };
    for force in forces.0 {
        send(world, in_scene(scene), lock_notify(force));
    }
}

fn in_scene(scene: Entity) -> Recipient {
    Recipient::Scene { scene, except: None }
}

fn unlock_notify(force: u32) -> SceneForceUnlockNotify {
    SceneForceUnlockNotify {
        force_id_list: vec![force],
        is_add: true,
        ..SceneForceUnlockNotify::default()
    }
}

fn lock_notify(force: u32) -> SceneForceLockNotify {
    SceneForceLockNotify {
        force_id_list: vec![force],
        ..SceneForceLockNotify::default()
    }
}

/// One force per notify, to the scene's players.
fn send_force_changes(
    world: &mut World,
    scene_id: SceneId,
    shown: &SceneUnlockFacts,
    now: &SceneUnlockFacts,
) {
    let Some(scene) = scene_entity(world, scene_id) else {
        return;
    };

    let none = BTreeSet::new();
    let before = shown.forces.get(&scene_id).unwrap_or(&none);
    let after = now.forces.get(&scene_id).unwrap_or(&none);
    for &force in after.difference(before) {
        send(world, in_scene(scene), unlock_notify(force));
    }

    for &force in before.difference(after) {
        send(world, in_scene(scene), lock_notify(force));
    }
}

type FactsQuery = (Entity, &'static PlayerUid, &'static SceneUnlockFacts);
type FactsFilter = Changed<SceneUnlockFacts>;

#[cfg(test)]
mod tests {
    use open_shen_resources::{CityRow, WorldAreaShapes};

    use super::*;
    use crate::enter::{
        LoginEnter, LoginEnterKind, TransferDest, TransferReason, begin_login_enter,
    };
    use crate::kind::SceneKind;
    use crate::testing;

    fn enter(harness: &mut testing::Harness, area_type: u32, area_id: u32) -> EnterWorldAreaRsp {
        let ctx = harness.ctx(harness.owner);
        let req = EnterWorldAreaReq { area_type, area_id, ..EnterWorldAreaReq::default() };

        on_enter_world_area(&mut harness.world, &ctx, req)
    }

    #[test]
    fn a_level_two_area_records_its_level_one_parent() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();

        let rsp = enter(&mut harness, AREA_TYPE_LEVEL2, testing::SUB_AREA);

        assert_eq!(
            (rsp.retcode, rsp.area_type, rsp.area_id),
            (0, AREA_TYPE_LEVEL2, testing::SUB_AREA)
        );
        let area = CurrentArea {
            scene: SceneId(3),
            level1: AreaId(testing::AREA),
            level2: AreaId(testing::SUB_AREA),
        };

        assert_eq!(harness.world.get::<CurrentArea>(owner), Some(&area));
        harness.settle();
        assert_eq!(
            harness.events::<WorldAreaEntered>(),
            [WorldAreaEntered {
                uid: harness.owner,
                scene_id: SceneId(3),
                area_type: AREA_TYPE_LEVEL2,
                area_id: AreaId(testing::SUB_AREA),
            }]
        );

        enter(&mut harness, AREA_TYPE_LEVEL1, testing::AREA);
        let area = CurrentArea { level2: AreaId(0), ..area };
        assert_eq!(harness.world.get::<CurrentArea>(owner), Some(&area));
    }

    #[test]
    fn unknown_areas_fail_and_other_area_types_are_echoed() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();

        for (area_type, area_id) in [
            (AREA_TYPE_LEVEL1, testing::SUB_AREA),
            (AREA_TYPE_LEVEL2, testing::AREA),
        ] {
            let rsp = enter(&mut harness, area_type, area_id);
            assert_eq!((rsp.retcode, rsp.area_id), (Retcode::FAIL.0, 0));
        }

        let rsp = enter(&mut harness, 3, 77);
        assert_eq!((rsp.retcode, rsp.area_type, rsp.area_id), (0, 3, 77));
        assert!(harness.world.get::<CurrentArea>(owner).is_none());
        harness.settle();
        assert!(harness.events::<WorldAreaEntered>().is_empty());
    }

    #[test]
    fn an_unknown_level_one_area_clears_the_current_area() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        enter(&mut harness, AREA_TYPE_LEVEL1, testing::AREA);

        let rsp = enter(&mut harness, AREA_TYPE_LEVEL2, testing::AREA);
        assert_eq!(rsp.retcode, Retcode::FAIL.0);
        assert!(harness.world.get::<CurrentArea>(owner).is_some());

        let rsp = enter(&mut harness, AREA_TYPE_LEVEL1, testing::SUB_AREA);
        assert_eq!(rsp.retcode, Retcode::FAIL.0);
        assert!(harness.world.get::<CurrentArea>(owner).is_none());
    }

    #[test]
    fn a_same_scene_transfer_keeps_the_area_and_a_scene_change_clears_it() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        enter(&mut harness, AREA_TYPE_LEVEL1, testing::AREA);

        let here = TransferDest::Pos {
            scene_id: SceneId(3),
            pos: Vec3::new(50.0, 0.0, 50.0),
            rot: None,
        };

        harness.transfer(owner, here, TransferReason::TransPoint);
        assert!(harness.world.get::<CurrentArea>(owner).is_some());

        let dungeon = TransferDest::Pos {
            scene_id: testing::DUNGEON,
            pos: Vec3::ZERO,
            rot: None,
        };

        harness.transfer(owner, dungeon, TransferReason::DungeonEnter);
        assert!(harness.world.get::<CurrentArea>(owner).is_none());
    }

    #[test]
    fn a_level_one_area_in_no_city_fails_and_leaves_no_area() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        enter(&mut harness, AREA_TYPE_LEVEL1, testing::AREA);

        let rsp = enter(&mut harness, AREA_TYPE_LEVEL1, testing::CITYLESS_AREA);

        assert_eq!(rsp.retcode, Retcode::FAIL.0);
        assert!(harness.world.get::<CurrentArea>(owner).is_none());
    }

    #[test]
    fn an_area_of_another_scene_is_refused_only_with_the_check_on() {
        let mut harness = testing::harness();
        harness.entered_owner();

        let rsp = enter(&mut harness, AREA_TYPE_LEVEL1, testing::LOCKED_WORLD_AREA);
        assert_eq!(rsp.retcode, 0);

        harness
            .world
            .resource_mut::<WorldSceneConfig>()
            .area_polygon_check = true;
        let rsp = enter(&mut harness, AREA_TYPE_LEVEL1, testing::LOCKED_WORLD_AREA);
        assert_eq!(rsp.retcode, Retcode::AREA_NOT_IN_SCENE.0);
        assert_eq!(
            enter(&mut harness, AREA_TYPE_LEVEL1, testing::AREA).retcode,
            0
        );
    }

    #[test]
    fn an_avatar_outside_the_area_polygon_is_refused_only_with_the_check_on() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        harness.world.get_mut::<PlayerLocation>(owner).unwrap().pos = Vec3::new(50.0, 2.0, 3.0);

        assert_eq!(
            enter(&mut harness, AREA_TYPE_LEVEL1, testing::AREA).retcode,
            0
        );

        harness
            .world
            .resource_mut::<WorldSceneConfig>()
            .area_polygon_check = true;
        let rsp = enter(&mut harness, AREA_TYPE_LEVEL2, testing::SUB_AREA);
        assert_eq!(rsp.retcode, Retcode::AREA_NOT_IN_SCENE.0);
        assert!(harness.world.get::<CurrentArea>(owner).is_none());

        harness.world.get_mut::<PlayerLocation>(owner).unwrap().pos = Vec3::new(9.0, 500.0, -9.0);
        assert_eq!(
            enter(&mut harness, AREA_TYPE_LEVEL2, testing::SUB_AREA).retcode,
            0
        );
    }

    #[test]
    fn an_avatar_lagging_a_few_metres_outside_the_polygon_is_let_in() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        harness
            .world
            .resource_mut::<WorldSceneConfig>()
            .area_polygon_check = true;
        let place = |harness: &mut testing::Harness, x| {
            harness.world.get_mut::<PlayerLocation>(owner).unwrap().pos = Vec3::new(x, 0.0, 0.0);
        };

        place(&mut harness, 18.0);
        let lagging = enter(&mut harness, AREA_TYPE_LEVEL1, testing::AREA);
        place(&mut harness, 22.0);
        let far = enter(&mut harness, AREA_TYPE_LEVEL1, testing::AREA);

        assert_eq!(lagging.retcode, 0);
        assert_eq!(far.retcode, Retcode::AREA_NOT_IN_SCENE.0);
    }

    #[test]
    fn an_area_without_a_polygon_is_refused_with_the_check_on() {
        let mut harness = testing::harness();
        harness.entered_owner();

        assert_eq!(
            enter(&mut harness, AREA_TYPE_LEVEL1, testing::UNSHAPED_AREA).retcode,
            0
        );

        harness
            .world
            .resource_mut::<WorldSceneConfig>()
            .area_polygon_check = true;
        let rsp = enter(&mut harness, AREA_TYPE_LEVEL1, testing::UNSHAPED_AREA);
        assert_eq!(rsp.retcode, Retcode::AREA_NOT_IN_SCENE.0);
    }

    fn held(scene: SceneId, level1: u32, level2: u32) -> Option<CurrentArea> {
        Some(CurrentArea {
            scene,
            level1: AreaId(level1),
            level2: AreaId(level2),
        })
    }

    #[test]
    fn a_login_inside_an_area_polygon_takes_that_area() {
        let harness = testing::harness();
        let data = harness.world.resource::<GameData>().0.clone();
        let inside = Vec3::new(5.0, 300.0, -5.0);

        let area = login_area(data.scene(), SceneId(3), inside, None);
        assert_eq!(area, held(SceneId(3), testing::AREA, 0));

        let area = login_area(
            data.scene(),
            SceneId(3),
            inside,
            held(SceneId(3), testing::AREA, testing::SUB_AREA),
        );
        assert_eq!(area, held(SceneId(3), testing::AREA, testing::SUB_AREA));

        let area = login_area(
            data.scene(),
            SceneId(3),
            inside,
            held(SceneId(3), testing::UNSHAPED_AREA, testing::SUB_AREA),
        );
        assert_eq!(area, held(SceneId(3), testing::AREA, 0));
    }

    #[test]
    fn a_login_outside_every_polygon_keeps_only_a_held_area_no_shape_disproves() {
        let harness = testing::harness();
        let data = harness.world.resource::<GameData>().0.clone();
        let outside = Vec3::new(50.0, 0.0, 50.0);
        let login = |held| login_area(data.scene(), SceneId(3), outside, held);

        assert_eq!(login(None), None);
        assert_eq!(login(held(SceneId(3), testing::AREA, 0)), None);
        assert_eq!(
            login(held(SceneId(3), testing::UNSHAPED_AREA, 0)),
            held(SceneId(3), testing::UNSHAPED_AREA, 0)
        );
        assert_eq!(
            login(held(testing::DUNGEON, testing::UNSHAPED_AREA, 0)),
            None
        );
    }

    #[test]
    fn a_login_into_a_scene_without_shapes_keeps_only_that_scenes_held_area() {
        let harness = testing::harness();
        let data = harness.world.resource::<GameData>().0.clone();
        let login = |held| login_area(data.scene(), testing::DUNGEON, Vec3::ZERO, held);

        assert_eq!(
            login(held(testing::DUNGEON, 4, 6)),
            held(testing::DUNGEON, 4, 6)
        );
        assert_eq!(login(held(SceneId(3), testing::AREA, 0)), None);
        assert_eq!(login(None), None);
    }

    #[test]
    fn a_login_skips_the_polygons_of_areas_the_client_could_not_enter() {
        let (cityless, elsewhere, in_city) = (8, 9, 10);
        let row = |id, scene_id, area_id1| WorldAreaRow {
            id,
            scene_id,
            area_type: WorldAreaType::Level1,
            area_id1,
            ..WorldAreaRow::default()
        };

        let rows = vec![
            row(1, SceneId(3), cityless),
            row(2, testing::LOCKED_WORLD, elsewhere),
            row(3, SceneId(3), in_city),
        ];
        let city = CityRow {
            city_id: 1,
            area_id_vec: vec![elsewhere, in_city],
            ..CityRow::default()
        };
        let square = [(-10.0, -10.0), (10.0, -10.0), (10.0, 10.0), (-10.0, 10.0)];
        let road_points: Vec<Vec3> = square.map(|(x, z)| Vec3::new(x, 0.0, z)).to_vec();
        let level1 = [cityless, elsewhere, in_city]
            .map(|id| {
                let road_points = road_points.clone();
                (id, AreaPolygon { road_points })
            })
            .into();
        let tables = SceneTables {
            world_areas: Table::from_rows("WorldAreaConfigData.json", rows).unwrap(),
            cities: Table::from_rows("CityConfigData.json", vec![city]).unwrap(),
            world_area_shapes: [(SceneId(3), WorldAreaShapes { level1 })].into(),
            ..SceneTables::default()
        };

        let area = login_area(&tables, SceneId(3), Vec3::ZERO, None);

        assert_eq!(area, held(SceneId(3), in_city, 0));
    }

    #[test]
    fn a_relogin_restores_the_area_without_a_client_report() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        enter(&mut harness, AREA_TYPE_LEVEL2, testing::SUB_AREA);
        let area = harness.world.get::<CurrentArea>(owner).copied();
        harness.settle();
        let reported = harness.events::<WorldAreaEntered>().len();

        let relogin = LoginEnter { kind: LoginEnterKind::Relogin };
        begin_login_enter(&mut harness.world, owner, relogin).unwrap();
        harness.ready_and_init(harness.owner);
        harness.done_and_post(harness.owner);

        assert_eq!(harness.world.get::<CurrentArea>(owner).copied(), area);
        assert_eq!(harness.events::<WorldAreaEntered>().len(), reported);

        enter(&mut harness, AREA_TYPE_LEVEL1, testing::UNSHAPED_AREA);
        let area = held(SceneId(3), testing::UNSHAPED_AREA, 0);
        assert_eq!(harness.world.get::<CurrentArea>(owner).copied(), area);
    }

    #[test]
    fn an_area_outside_a_scene_fails() {
        let mut harness = testing::harness();
        let rsp = enter(&mut harness, AREA_TYPE_LEVEL1, testing::AREA);
        assert_eq!(rsp.retcode, Retcode::FAIL.0);
    }

    #[test]
    fn scene_info_list_reads_is_locked_from_the_unlock_facts() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        let list = |world: &World| -> Vec<(u32, bool, Vec<u32>)> {
            world_scene_info_list(world)
                .info_list
                .into_iter()
                .map(|info| (info.scene_id, info.is_locked, info.scene_tag_id_list))
                .collect()
        };

        let locked_world_tags = vec![testing::LOCKED_WORLD_TAG.0];
        assert_eq!(
            list(&harness.world),
            [
                (3, false, vec![101, 102]),
                (5, true, locked_world_tags.clone())
            ]
        );

        let mut facts = SceneUnlockFacts::default();
        facts.unlocked_scenes.insert(testing::LOCKED_WORLD);
        harness.world.entity_mut(owner).insert(facts);

        assert_eq!(
            list(&harness.world),
            [(3, false, vec![101, 102]), (5, false, locked_world_tags)]
        );
    }

    #[test]
    fn an_unlock_fact_change_resends_the_scene_list_and_the_force_changes() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        let big_world = harness.big_world();
        let locked_world = harness.scene(testing::LOCKED_WORLD, SceneKind::BigWorld);
        let mut facts = SceneUnlockFacts::default();
        facts.forces.insert(SceneId(3), [4, 5].into());
        harness.world.entity_mut(owner).insert(facts);
        harness.settle();
        harness.clear_sent();

        let mut facts = harness.world.get_mut::<SceneUnlockFacts>(owner).unwrap();
        facts.unlocked_scenes.insert(testing::LOCKED_WORLD);
        facts.forces.insert(SceneId(3), [5, 6, 8].into());
        facts.forces.insert(testing::LOCKED_WORLD, [7].into());
        harness.settle();

        let lists = harness.sent::<PlayerWorldSceneInfoListNotify>();
        assert_eq!(lists.len(), 1);
        assert_eq!(lists[0].0, Recipient::World { except: None });
        assert!(lists[0].1.info_list.iter().all(|info| !info.is_locked));
        let in_scene = |scene| Recipient::Scene { scene, except: None };
        let unlocks: Vec<(Recipient, Vec<u32>, bool)> = harness
            .sent::<SceneForceUnlockNotify>()
            .into_iter()
            .map(|(to, notify)| (to, notify.force_id_list, notify.is_add))
            .collect();
        assert_eq!(
            unlocks,
            [
                (in_scene(big_world), vec![6], true),
                (in_scene(big_world), vec![8], true),
                (in_scene(locked_world), vec![7], true)
            ]
        );
        let locks: Vec<(Recipient, Vec<u32>)> = harness
            .sent::<SceneForceLockNotify>()
            .into_iter()
            .map(|(to, notify)| (to, notify.force_id_list))
            .collect();
        assert_eq!(locks, [(in_scene(big_world), vec![4])]);
    }

    #[test]
    fn scene_info_list_carries_each_layer_scene_s_layers_and_groups() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        let layers = |world: &World| -> Vec<(u32, Option<MapLayerInfo>)> {
            world_scene_info_list(world)
                .info_list
                .into_iter()
                .map(|info| (info.scene_id, info.map_layer_info))
                .collect()
        };

        assert_eq!(layers(&harness.world), [(3, None), (5, None)]);

        let facts = SceneUnlockFacts {
            map_layers: [(SceneId(3), [3701, 2901].into())].into(),
            map_layer_groups: [
                (SceneId(3), [37].into()),
                (testing::LOCKED_WORLD, BTreeSet::new()),
            ]
            .into(),
            ..SceneUnlockFacts::default()
        };

        harness.world.entity_mut(owner).insert(facts);

        let main = MapLayerInfo {
            unlock_map_layer_list: vec![2901, 3701],
            unlock_map_layer_group_list: vec![37],
            ..MapLayerInfo::default()
        };

        let locked = MapLayerInfo::default();
        assert_eq!(layers(&harness.world), [(3, Some(main)), (5, Some(locked))]);
    }

    #[test]
    fn a_map_layer_or_group_change_resends_the_scene_list() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        harness
            .world
            .entity_mut(owner)
            .insert(SceneUnlockFacts::default());
        harness.settle();
        harness.clear_sent();

        let mut facts = harness.world.get_mut::<SceneUnlockFacts>(owner).unwrap();
        facts.map_layers.insert(SceneId(3), [3701].into());
        harness.settle();
        let mut facts = harness.world.get_mut::<SceneUnlockFacts>(owner).unwrap();
        facts.map_layer_groups.insert(SceneId(3), [37].into());
        harness.settle();

        let lists = harness.sent::<PlayerWorldSceneInfoListNotify>();
        let main = |index: usize| {
            let info = lists[index]
                .1
                .info_list
                .iter()
                .find(|info| info.scene_id == 3);
            info.and_then(|info| info.map_layer_info.clone()).unwrap()
        };

        assert_eq!(lists.len(), 2);
        assert_eq!(main(0).unlock_map_layer_list, [3701]);
        assert_eq!(main(1).unlock_map_layer_group_list, [37]);
    }

    #[test]
    fn a_newly_reached_nation_resends_the_scene_list_with_every_map_tag() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        let facts = SceneUnlockFacts {
            map_tags: [4].into(),
            ..SceneUnlockFacts::default()
        };
        harness.world.entity_mut(owner).insert(facts);
        harness.settle();
        harness.clear_sent();

        let mut facts = harness.world.get_mut::<SceneUnlockFacts>(owner).unwrap();
        facts.map_tags.insert(5);
        harness.settle();

        let lists = harness.sent::<PlayerWorldSceneInfoListNotify>();
        assert_eq!(lists.len(), 1);
        assert_eq!(lists[0].1.unlocked_map_tag_id_list, [4, 5]);
    }

    #[test]
    fn a_scene_list_resend_is_handed_on_for_the_owners_home() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        harness
            .world
            .entity_mut(owner)
            .insert(SceneUnlockFacts::default());
        harness.settle();
        harness.clear_sent();

        let mut facts = harness.world.get_mut::<SceneUnlockFacts>(owner).unwrap();
        facts.unlocked_scenes.insert(testing::LOCKED_WORLD);
        harness.settle();

        let lists = harness.sent::<PlayerWorldSceneInfoListNotify>();
        assert_eq!(lists.len(), 1);
        let handed = WorldSceneListSent { owner: harness.owner, list: lists[0].1.clone() };
        assert_eq!(harness.events::<WorldSceneListSent>(), [handed]);
    }

    #[test]
    fn the_first_unlock_facts_write_sends_nothing() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        let big = harness.big_world();
        let guest = harness.add_player(Uid(20));
        harness.join(guest, big);
        harness.settle();
        harness.clear_sent();

        let mut facts = SceneUnlockFacts::default();
        facts.unlocked_scenes.insert(testing::LOCKED_WORLD);
        facts.forces.insert(SceneId(3), [4].into());
        harness.world.entity_mut(owner).insert(facts);
        harness.settle();

        assert!(harness.sent::<PlayerWorldSceneInfoListNotify>().is_empty());
        assert!(harness.sent::<SceneForceUnlockNotify>().is_empty());
        assert!(harness.events::<WorldSceneListSent>().is_empty());
    }

    #[test]
    fn a_home_world_builds_no_scene_list_on_an_unlock() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        harness
            .world
            .entity_mut(owner)
            .insert(SceneUnlockFacts::default());
        harness.settle();
        harness.world.resource_mut::<WorldOwner>().kind = WorldKind::Home;
        harness.clear_sent();

        let mut facts = harness.world.get_mut::<SceneUnlockFacts>(owner).unwrap();
        facts.unlocked_scenes.insert(testing::LOCKED_WORLD);
        harness.settle();

        assert!(harness.sent::<PlayerWorldSceneInfoListNotify>().is_empty());
        assert!(harness.events::<WorldSceneListSent>().is_empty());
    }

    #[test]
    fn a_force_only_change_sends_no_scene_list() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        let mut facts = SceneUnlockFacts::default();
        facts.unlocked_scenes.insert(testing::LOCKED_WORLD);
        harness.world.entity_mut(owner).insert(facts);
        harness.settle();
        harness.clear_sent();

        let mut facts = harness.world.get_mut::<SceneUnlockFacts>(owner).unwrap();
        facts.forces.insert(SceneId(3), [4].into());
        harness.settle();

        assert!(harness.sent::<PlayerWorldSceneInfoListNotify>().is_empty());
        assert_eq!(harness.sent::<SceneForceUnlockNotify>().len(), 1);
    }

    #[test]
    fn a_force_change_of_an_unspawned_scene_sends_nothing() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        harness
            .world
            .entity_mut(owner)
            .insert(SceneUnlockFacts::default());
        harness.settle();
        harness.clear_sent();

        let mut facts = harness.world.get_mut::<SceneUnlockFacts>(owner).unwrap();
        facts.forces.insert(testing::LOCKED_WORLD, [7].into());
        harness.settle();

        assert!(harness.sent::<SceneForceUnlockNotify>().is_empty());
    }

    #[test]
    fn a_force_change_reaches_the_scene_while_the_owner_is_between_scenes() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        let big = harness.big_world();
        let guest = harness.add_player(Uid(20));
        harness.join(guest, big);
        harness
            .world
            .entity_mut(owner)
            .insert(SceneUnlockFacts::default());
        harness.settle();
        harness.world.entity_mut(owner).remove::<ScenePresence>();
        harness.settle();
        harness.clear_sent();

        let mut facts = harness.world.get_mut::<SceneUnlockFacts>(owner).unwrap();
        facts.forces.insert(SceneId(3), [4].into());
        harness.settle();

        let sent = harness.sent::<SceneForceUnlockNotify>();
        assert_eq!(sent.len(), 1);
        assert!(matches!(sent[0].0, Recipient::Scene { scene, .. } if scene == big));
    }

    type ForcesSent = Vec<(Recipient, Vec<u32>)>;

    /// Unlocks with `is_add` set, then locks.
    fn forces_sent(harness: &mut testing::Harness) -> (ForcesSent, ForcesSent) {
        let unlocks = harness
            .sent::<SceneForceUnlockNotify>()
            .into_iter()
            .filter(|(_, notify)| notify.is_add)
            .map(|(to, notify)| (to, notify.force_id_list))
            .collect();
        let locks = harness
            .sent::<SceneForceLockNotify>()
            .into_iter()
            .map(|(to, notify)| (to, notify.force_id_list))
            .collect();

        (unlocks, locks)
    }

    #[test]
    fn an_instance_force_unlocks_and_notifies_the_scene_once() {
        let mut harness = testing::harness();
        let dungeon = harness.scene(testing::DUNGEON, SceneKind::Dungeon);

        let first = unlock_instance_force(&mut harness.world, dungeon, 8);
        let again = unlock_instance_force(&mut harness.world, dungeon, 8);

        assert_eq!((first, again), (true, false));
        assert_eq!(scene_forces(&harness.world, dungeon), BTreeSet::from([8]));
        let to = Recipient::Scene { scene: dungeon, except: None };
        assert_eq!(forces_sent(&mut harness), (vec![(to, vec![8])], vec![]));
    }

    #[test]
    fn an_instance_force_lock_removes_it_and_notifies_once() {
        let mut harness = testing::harness();
        let dungeon = harness.scene(testing::DUNGEON, SceneKind::Dungeon);
        let never = lock_instance_force(&mut harness.world, dungeon, 9);
        unlock_instance_force(&mut harness.world, dungeon, 8);
        unlock_instance_force(&mut harness.world, dungeon, 9);
        harness.clear_sent();

        let first = lock_instance_force(&mut harness.world, dungeon, 8);
        let again = lock_instance_force(&mut harness.world, dungeon, 8);

        assert_eq!((never, first, again), (false, true, false));
        assert_eq!(scene_forces(&harness.world, dungeon), BTreeSet::from([9]));
        let to = Recipient::Scene { scene: dungeon, except: None };
        assert_eq!(forces_sent(&mut harness), (vec![], vec![(to, vec![8])]));
    }

    #[test]
    fn resetting_instance_forces_locks_each_and_empties_the_set() {
        let mut harness = testing::harness();
        let dungeon = harness.scene(testing::DUNGEON, SceneKind::Dungeon);
        unlock_instance_force(&mut harness.world, dungeon, 8);
        unlock_instance_force(&mut harness.world, dungeon, 9);
        harness.clear_sent();

        reset_instance_forces(&mut harness.world, dungeon);

        assert!(scene_forces(&harness.world, dungeon).is_empty());
        let to = Recipient::Scene { scene: dungeon, except: None };
        let locks = vec![(to.clone(), vec![8]), (to, vec![9])];
        assert_eq!(forces_sent(&mut harness), (vec![], locks));
        assert!(unlock_instance_force(&mut harness.world, dungeon, 8));
    }

    #[test]
    fn instance_forces_die_with_the_scene() {
        let mut harness = testing::harness();
        let dungeon = harness.scene(testing::DUNGEON, SceneKind::Dungeon);
        unlock_instance_force(&mut harness.world, dungeon, 8);

        crate::scene::despawn_scene(&mut harness.world, dungeon);
        let next = harness.scene(testing::DUNGEON, SceneKind::Dungeon);

        assert!(scene_forces(&harness.world, next).is_empty());
    }

    #[test]
    fn scene_forces_read_the_owner_in_a_player_scene() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        let big_world = harness.big_world();
        let room = harness.scene(testing::ROOM, SceneKind::Room);
        let mut facts = SceneUnlockFacts::default();
        facts.forces.insert(SceneId(3), [4, 5].into());
        facts.forces.insert(testing::ROOM, [6].into());
        harness.world.entity_mut(owner).insert(facts);

        assert_eq!(
            scene_forces(&harness.world, big_world),
            BTreeSet::from([4, 5])
        );
        assert_eq!(scene_forces(&harness.world, room), BTreeSet::from([6]));
    }

    #[test]
    fn unlock_facts_before_the_scene_entry_send_nothing() {
        let mut harness = testing::harness();
        let owner = harness.player(harness.owner);
        let mut facts = SceneUnlockFacts::default();
        facts.forces.insert(SceneId(3), [4].into());
        harness.world.entity_mut(owner).insert(facts);
        harness.settle();

        assert!(harness.sent::<PlayerWorldSceneInfoListNotify>().is_empty());
        assert!(harness.sent::<SceneForceUnlockNotify>().is_empty());
    }
}
