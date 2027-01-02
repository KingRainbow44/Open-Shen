//! The scene progress a player owns: points, areas, world scene locks, forces and map marks.

mod chains;
mod map_layers;
mod marks;
mod persist;
mod seen_monsters;
mod trees;

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_proto::Command;
use open_shen_proto::game::{
    DeleteMapMarkListReq, GetSceneAreaRsp, GetScenePointRsp, MapAreaChangeNotify, MapAreaInfo,
    Retcode, SceneAreaUnlockNotify, ScenePointUnlockNotify, UnfreezeGroupLimitNotify,
};
use open_shen_resources::{
    ActivityTables, DungeonRow, MapAreaRow, MapAreaState, ResourcePack, ScenePoint, ScenePointKind,
    Table, TransPointType, WorldAreaType,
};
use open_shen_types::{PointId, SceneId, SceneType};
use tracing::debug;

use crate::event::{PlayerEventKind, emit_player};

pub use chains::{
    ChainNotify, GadgetChains, chain_buff, chain_level, send_owner_levels, set_chain_level,
};
pub use map_layers::{
    MapLayers, map_layer_group_scenes, map_layer_scenes, set_map_layers, unlock_map_layer_group,
};
pub use marks::tips::element_trial_points;
pub use marks::{MAX_MAP_MARKS, MapMark, MapMarks, MarkOp, mark_map, notify_all_marks};
pub use persist::SCENE_PROGRESS;
pub use seen_monsters::{SeenMonsters, add_seen_monster};
pub use trees::{
    HitOutcome, HitTree, HitTreeRules, HitTrees, ObtainedWoodTypes, QuickHitLimits, hit, quick_hit,
};

/// Teyvat, which no quest may lock.
const MAIN_WORLD_SCENE: SceneId = SceneId(3);

#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct SceneProgress(pub(crate) BTreeMap<SceneId, ScenePoints>);

impl SceneProgress {
    /// Every scene with progress, ascending id.
    pub fn iter(&self) -> impl Iterator<Item = (SceneId, &ScenePoints)> {
        self.0.iter().map(|(&scene, points)| (scene, points))
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScenePoints {
    pub points: BTreeSet<PointId>,
    pub locked_points: BTreeSet<PointId>,
    pub areas: BTreeSet<u32>,
    pub hidden: BTreeSet<PointId>,
    pub unhidden: BTreeSet<PointId>,
    pub group_unlimit: BTreeSet<PointId>,
    /// Whether a world scene is unlocked, which the main one ignores.
    pub unlocked: bool,
    pub forces: BTreeSet<u32>,
    /// Refused a plain unlock, rebuilt each login and never saved.
    pub not_explored: BTreeSet<PointId>,
    /// Explorable and still locked, rebuilt each login and never saved.
    pub to_be_explored: BTreeSet<PointId>,
    /// Entry config ids.
    pub interacted: BTreeSet<u32>,
}

/// Only the areas a quest changed, as the rows hold the rest.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct MapAreas(pub(crate) BTreeMap<u32, bool>);

/// Hides or unhides a point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointVisibility {
    Shown,
    Hidden,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ForceState {
    Locked,
    Unlocked,
}

/// What happens with a point the client reached.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClientUnlock {
    Unlock,
    /// A `TransPointFirstGadget` or `TransPointSecondGadget` point: answered, left locked.
    Ignore,
}

/// What `unlock_all` recorded.
///
/// The caller emits its events, as a whole map trips the settle guard.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Unlocked {
    pub scene: SceneId,
    pub points: Vec<PointId>,
    pub areas: Vec<u32>,
}

impl Unlocked {
    /// `PointUnlocked` for each point, then `AreaUnlocked` for each area.
    pub fn events(&self) -> Vec<PlayerEventKind> {
        let points = self
            .points
            .iter()
            .map(|&point_id| PlayerEventKind::PointUnlocked { scene_id: self.scene, point_id });
        let areas = self
            .areas
            .iter()
            .map(|&area_id| PlayerEventKind::AreaUnlocked { scene_id: self.scene, area_id });

        points.chain(areas).collect()
    }
}

/// Which points `unlock_all` opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MapCategory {
    /// Every point the rule may open: building, vehicle and jump points too.
    All,
    /// `SceneTransPoint`s other than the statues.
    Waypoints,
    /// The Statues of the Seven, the `TOWER` trans points.
    Statues,
    /// `DungeonEntry` points.
    Domains,
    /// Waypoints, statues and domains.
    World,
}

impl MapCategory {
    fn includes(self, point: &ScenePoint) -> bool {
        let waypoint = point.kind == ScenePointKind::SceneTransPoint;
        let statue = waypoint && point.trans_type == TransPointType::Tower;
        let domain = point.kind == ScenePointKind::DungeonEntry;
        match self {
            Self::All => true,
            Self::Waypoints => waypoint && !statue,
            Self::Statues => statue,
            Self::Domains => domain,
            Self::World => waypoint || domain,
        }
    }

    /// The level 1 areas and map areas open with the statues that lift their fog.
    pub fn opens_areas(self) -> bool {
        matches!(self, Self::All | Self::Statues | Self::World)
    }
}

/// A locked point never, a recorded one, then the config flag.
pub fn is_point_unlocked(world: &World, player: Entity, scene: SceneId, point: PointId) -> bool {
    let recorded = scene_points(world, player, scene);
    if recorded.is_some_and(|points| points.locked_points.contains(&point)) {
        return false;
    }

    if recorded.is_some_and(|points| points.points.contains(&point)) {
        return true;
    }

    config_point(world, scene, point).is_some_and(|config| config.unlocked)
}

/// Only areas this player recorded.
pub fn is_area_unlocked(world: &World, player: Entity, scene: SceneId, area: u32) -> bool {
    scene_points(world, player, scene).is_some_and(|points| points.areas.contains(&area))
}

/// The region switcher's nations holding an unlocked area.
///
/// The condition is our guess, the client only reads the list.
pub fn unlocked_map_tags(world: &World, player: Entity) -> BTreeSet<u32> {
    let Some(progress) = world.get::<SceneProgress>(player) else {
        return BTreeSet::new();
    };

    let unlocked = |area: &u32| {
        progress
            .iter()
            .any(|(_, points)| points.areas.contains(area))
    };
    let tables = world.resource::<GameData>().0.scene();
    let reached = |city: u32| {
        let city = tables.cities.get(city);
        city.is_some_and(|city| city.area_id_vec.iter().any(unlocked))
    };

    tables
        .map_tags
        .iter()
        .filter(|tag| reached(tag.city_id))
        .map(|tag| tag.id)
        .collect()
}

/// The point checks of a client unlock request, reach aside.
pub fn check_client_unlock(
    world: &World,
    scene: SceneId,
    point: PointId,
) -> Result<ClientUnlock, Retcode> {
    let config = config_point(world, scene, point).ok_or(Retcode::NOT_FOUND_CONFIG)?;
    if config.trans_type != TransPointType::Normal {
        return Err(Retcode::FAIL);
    }

    if config.kind == ScenePointKind::SceneVehicleSummonPoint {
        return Ok(ClientUnlock::Unlock);
    }

    if !is_trans_point(config.kind) {
        return Err(Retcode::FAIL);
    }

    if config.kind == ScenePointKind::DungeonEntry && config.forbid_simple_unlock {
        return Err(Retcode::FAIL);
    }

    let data = &world.resource::<GameData>().0;
    let gadget = data.gadget().gadgets.get(config.gadget_id);

    match gadget.map(|gadget| gadget.gadget_type.as_str()) {
        Some("TransPointFirst" | "TransPointSecond") => Ok(ClientUnlock::Unlock),
        Some("TransPointFirstGadget" | "TransPointSecondGadget") => Ok(ClientUnlock::Ignore),
        _ => Err(Retcode::FAIL),
    }
}

/// False when the point cannot be unlocked.
pub fn unlock_point(world: &mut World, player: Entity, scene: SceneId, point: PointId) -> bool {
    let Some(config) = config_point(world, scene, point) else {
        return false;
    };

    if is_held(world, player, scene, point) {
        debug!("point {point} of scene {scene} is not explorable yet");
        return false;
    }

    if !can_be_unlocked(config) {
        debug!("point {point} of scene {scene} cannot be unlocked");
        return false;
    }

    let fresh = record(world, player, scene, point);
    let notify = ScenePointUnlockNotify {
        scene_id: scene.0,
        point_list: vec![point.0],
        ..ScenePointUnlockNotify::default()
    };

    send_to_world(world, player, notify);
    if fresh {
        let kind = PlayerEventKind::PointUnlocked { scene_id: scene, point_id: point };
        emit_player(world, player, kind);
    }

    true
}

/// Relocks each point and refuses its unlocks.
pub fn hold_unexplored(
    world: &mut World,
    player: Entity,
    scene: SceneId,
    points: BTreeSet<PointId>,
) {
    update_points(world, player, scene, |recorded| {
        for point in &points {
            if recorded.points.remove(point) {
                debug!("point {point} of scene {scene} locked again: not explorable yet");
            }
        }
        recorded.not_explored = points;
    });
}

/// False when the point was not held.
pub fn release_unexplored(
    world: &mut World,
    player: Entity,
    scene: SceneId,
    point: PointId,
) -> bool {
    let mut held = false;
    update_points(world, player, scene, |points| {
        held = points.not_explored.remove(&point);
        if held {
            points.to_be_explored.insert(point);
        }
    });

    held
}

/// The to-be-explored set at login, replacing the last one.
pub fn set_to_be_explored(
    world: &mut World,
    player: Entity,
    scene: SceneId,
    points: BTreeSet<PointId>,
) {
    update_points(world, player, scene, |recorded| {
        recorded.to_be_explored = points
    });
}

/// Each to-be-explored entrance counts as seen.
pub fn interact_to_be_explored(world: &mut World, player: Entity, scene: SceneId) {
    let Some(points) = scene_points(world, player, scene) else {
        return;
    };
    let data = &world.resource::<GameData>().0;
    let seen = entry_config_ids(data, scene, &points.to_be_explored);
    update_points(world, player, scene, |points| {
        points.interacted.extend(seen)
    });
}

/// The dungeon entry config id of each point.
///
/// One with no entry row drops out.
fn entry_config_ids(data: &ResourcePack, scene: SceneId, points: &BTreeSet<PointId>) -> Vec<u32> {
    let entries = data.dungeon();
    points
        .iter()
        .filter_map(|&point| entries.entry_at(scene, point))
        .map(|row| row.id)
        .collect()
}

fn is_held(world: &World, player: Entity, scene: SceneId, point: PointId) -> bool {
    scene_points(world, player, scene).is_some_and(|points| points.not_explored.contains(&point))
}

/// Hides or unhides one point.
pub fn set_point_hidden(
    world: &mut World,
    player: Entity,
    scene: SceneId,
    point: PointId,
    visibility: PointVisibility,
) {
    set_points_hidden(world, player, scene, &[point], visibility);
}

/// Each point leaves the other set, then one notify.
pub fn set_points_hidden(
    world: &mut World,
    player: Entity,
    scene: SceneId,
    points: &[PointId],
    visibility: PointVisibility,
) {
    let mut notify = ScenePointUnlockNotify {
        scene_id: scene.0,
        ..ScenePointUnlockNotify::default()
    };

    update_points(world, player, scene, |recorded| {
        for &point in points {
            let (from, to, list) = match visibility {
                PointVisibility::Hidden => (
                    &mut recorded.unhidden,
                    &mut recorded.hidden,
                    &mut notify.hide_point_list,
                ),
                PointVisibility::Shown => (
                    &mut recorded.hidden,
                    &mut recorded.unhidden,
                    &mut notify.unhide_point_list,
                ),
            };
            from.remove(&point);
            to.insert(point);
            list.push(point.0);
        }
    });

    send_to_world(world, player, notify);
}

/// False for a point the scene's config lacks.
pub fn lock_point(world: &mut World, player: Entity, scene: SceneId, point: PointId) -> bool {
    lock_points(world, player, scene, &[point])
}

/// One notify for the list, none if a point lacks a config.
pub fn lock_points(world: &mut World, player: Entity, scene: SceneId, points: &[PointId]) -> bool {
    let mut notify = ScenePointUnlockNotify {
        scene_id: scene.0,
        ..ScenePointUnlockNotify::default()
    };

    for &point in points {
        if config_point(world, scene, point).is_none() {
            debug!("point {point} of scene {scene} has no config to lock");
            return false;
        }

        update_points(world, player, scene, |points| {
            points.points.remove(&point);
            points.locked_points.insert(point);
        });

        notify.locked_point_list.push(point.0);
    }

    send_to_world(world, player, notify);

    true
}

/// Back to the config's lock: Ok counts the records dropped, Err names a point not locked there.
pub fn relock_points(
    world: &mut World,
    player: Entity,
    scene: SceneId,
    points: &[PointId],
) -> Result<usize, PointId> {
    let points: BTreeSet<PointId> = points.iter().copied().collect();
    let refused = points
        .iter()
        .copied()
        .find(|&point| config_point(world, scene, point).is_none_or(|config| config.unlocked));
    if let Some(point) = refused {
        return Err(point);
    }

    let mut dropped = 0;
    update_points(world, player, scene, |recorded| {
        for point in &points {
            dropped += usize::from(recorded.points.remove(point));
        }
    });

    let notify = ScenePointUnlockNotify {
        scene_id: scene.0,
        locked_point_list: points.iter().map(|point| point.0).collect(),
        ..ScenePointUnlockNotify::default()
    };

    send_to_world(world, player, notify);

    Ok(dropped)
}

/// Relocks each recorded expiring point for which `held` is false on every cond.
pub fn relock_event_points(world: &mut World, player: Entity, held: impl Fn(&World, u32) -> bool) {
    let data = world.resource::<GameData>().0.clone();
    let Some(activity) = data.try_activity() else {
        return;
    };

    let mut stale: BTreeMap<SceneId, Vec<PointId>> = BTreeMap::new();
    for ((scene, point), conds) in activity.expiring_points() {
        let locked = config_point(world, scene, point).is_some_and(|config| !config.unlocked);
        let recorded =
            scene_points(world, player, scene).is_some_and(|points| points.points.contains(&point));
        if locked && recorded && !conds.iter().any(|&cond| held(world, cond)) {
            stale.entry(scene).or_default().push(point);
        }
    }

    for (scene, points) in stale {
        if let Err(point) = relock_points(world, player, scene, &points) {
            debug!("scene {scene} keeps its event points: point {point} is open in its config");
        }
    }
}

/// False for a point the scene's config lacks.
pub fn unfreeze_group_limit(
    world: &mut World,
    player: Entity,
    scene: SceneId,
    point: PointId,
) -> bool {
    if config_point(world, scene, point).is_none() {
        debug!("point {point} of scene {scene} has no config to unfreeze");
        return false;
    }

    let mut fresh = false;
    update_points(world, player, scene, |points| {
        fresh = points.group_unlimit.insert(point);
    });

    let uid = world.get::<PlayerUid>(player).map(|uid| uid.0);
    if let Some(uid) = uid.filter(|_| fresh) {
        let notify = UnfreezeGroupLimitNotify {
            scene_id: scene.0,
            point_id: point.0,
            ..UnfreezeGroupLimitNotify::default()
        };
        send(world, Recipient::Player(uid), notify);
    }

    true
}

/// Unlocks a level 1 area, false when unknown or unlocked.
pub fn unlock_area(world: &mut World, player: Entity, scene: SceneId, area: u32) -> bool {
    if !level1_areas(world, scene).contains(&area) || !record_area(world, player, scene, area) {
        return false;
    }

    let notify = SceneAreaUnlockNotify {
        scene_id: scene.0,
        area_list: vec![area],
        ..SceneAreaUnlockNotify::default()
    };

    send_to_world(world, player, notify);
    let kind = PlayerEventKind::AreaUnlocked { scene_id: scene, area_id: area };
    emit_player(world, player, kind);

    true
}

/// Unlocks the category's points and areas, one notify of each kind.
///
/// Quest doors stay shut, and so do event points, which an activity cond locks again on expiry.
pub fn unlock_all(
    world: &mut World,
    player: Entity,
    scene: SceneId,
    category: MapCategory,
) -> Unlocked {
    let data = world.resource::<GameData>().0.clone();
    let mut unlocked = Unlocked { scene, ..Unlocked::default() };
    let Some(file) = data.scene().points.get(&scene) else {
        return unlocked;
    };

    let event_points = data
        .try_activity()
        .map(ActivityTables::expiring_points)
        .unwrap_or_default();
    for (id, config) in &file.points {
        let opens = category.includes(config)
            && can_be_unlocked(config)
            && !is_quest_door(&data, scene, *id, config)
            && !event_points.contains_key(&(scene, *id));
        // An already unlocked point is unfrozen too; the client builds its door from it.
        if opens && config.group_limit {
            unfreeze_group_limit(world, player, scene, *id);
        }

        let unlockable = opens && !is_held(world, player, scene, *id);
        if unlockable && record(world, player, scene, *id) {
            unlocked.points.push(*id);
        }
    }

    let areas = if category.opens_areas() {
        level1_areas(world, scene)
    } else {
        Vec::new()
    };

    for area in areas {
        if record_area(world, player, scene, area) {
            unlocked.areas.push(area);
        }
    }

    if !unlocked.points.is_empty() {
        let notify = ScenePointUnlockNotify {
            scene_id: scene.0,
            point_list: unlocked.points.iter().map(|id| id.0).collect(),
            ..ScenePointUnlockNotify::default()
        };
        send_to_world(world, player, notify);
    }

    if !unlocked.areas.is_empty() {
        let notify = SceneAreaUnlockNotify {
            scene_id: scene.0,
            area_list: unlocked.areas.clone(),
            ..SceneAreaUnlockNotify::default()
        };
        send_to_world(world, player, notify);
    }

    unlocked
}

/// False for a scene that is no world scene.
pub fn unlock_scene(world: &mut World, player: Entity, scene: SceneId) -> bool {
    set_scene_lock(world, player, scene, true)
}

/// False for the main world scene or one that is no world scene.
pub fn lock_scene(world: &mut World, player: Entity, scene: SceneId) -> bool {
    scene != MAIN_WORLD_SCENE && set_scene_lock(world, player, scene, false)
}

/// The same state again succeeds silently, though it is logged and set anyway.
fn set_scene_lock(world: &mut World, player: Entity, scene: SceneId, unlocked: bool) -> bool {
    let data = world.resource::<GameData>().0.clone();
    let row = data.scene().scenes.get(scene);
    if !row.is_some_and(|row| row.scene_type == SceneType::World) {
        debug!("scene {scene} is no world scene to lock or unlock");
        return false;
    }

    let mut changed = false;
    update_points(world, player, scene, |points| {
        changed = points.unlocked != unlocked;
        points.unlocked = unlocked;
    });

    if changed {
        let kind = if unlocked {
            PlayerEventKind::SceneUnlocked { scene_id: scene }
        } else {
            PlayerEventKind::SceneLocked { scene_id: scene }
        };
        emit_player(world, player, kind);
    }

    true
}

/// Forces a list of points, without the scene config's check.
pub fn set_forces(
    world: &mut World,
    player: Entity,
    scene: SceneId,
    forces: &[u32],
    state: ForceState,
) {
    let mut changed = Vec::new();
    update_points(world, player, scene, |points| {
        for &force in forces {
            let moved = match state {
                ForceState::Unlocked => points.forces.insert(force),
                ForceState::Locked => points.forces.remove(&force),
            };
            if moved {
                changed.push(force);
            }
        }
    });

    for force_id in changed {
        let kind = PlayerEventKind::ForceChanged { scene_id: scene, force_id, state };
        emit_player(world, player, kind);
    }
}

/// Opens every `MapAreaConfigData` row still closed with one notify, returning how many.
pub fn open_all(world: &mut World, player: Entity) -> u32 {
    let data = world.resource::<GameData>().0.clone();
    let closed: Vec<u32> = map_areas(&data.scene().map_areas, world.get::<MapAreas>(player))
        .into_iter()
        .filter(|info| !info.is_open)
        .map(|info| info.map_area_id)
        .collect();
    if closed.is_empty() {
        return 0;
    }

    let mut areas = world
        .entity_mut(player)
        .take::<MapAreas>()
        .unwrap_or_default();
    areas.0.extend(closed.iter().map(|id| (*id, true)));
    world.entity_mut(player).insert(areas);
    let notify = MapAreaChangeNotify {
        map_area_info_list: closed
            .iter()
            .map(|id| MapAreaInfo {
                map_area_id: *id,
                is_open: true,
                ..Default::default()
            })
            .collect(),
        ..Default::default()
    };

    send_to_world(world, player, notify);

    closed.len() as u32
}

/// Fills the points of `rsp.scene_id`.
///
/// At `belong_uid` 0 the 7.2 client draws none.
pub fn fill_scene_point_rsp(world: &World, player: Entity, rsp: &mut GetScenePointRsp) {
    rsp.belong_uid = world.get::<PlayerUid>(player).map_or(0, |uid| uid.0.0);
    let Some(points) = scene_points(world, player, SceneId(rsp.scene_id)) else {
        return;
    };

    rsp.unlocked_point_list = points.points.iter().map(|id| id.0).collect();
    rsp.locked_point_list = points.locked_points.iter().map(|id| id.0).collect();
    rsp.unlock_area_list = points.areas.iter().copied().collect();
    rsp.hide_point_list = points.hidden.iter().map(|id| id.0).collect();
    rsp.unhide_point_list = points.unhidden.iter().map(|id| id.0).collect();
    rsp.group_unlimit_point_list = points.group_unlimit.iter().map(|id| id.0).collect();

    let data = &world.resource::<GameData>().0;
    let scene = SceneId(rsp.scene_id);
    let to_be_explored = entry_config_ids(data, scene, &points.to_be_explored);
    rsp.not_explored_dungeon_entry_list = entry_config_ids(data, scene, &points.not_explored);
    rsp.not_interact_dungeon_entry_list = to_be_explored
        .iter()
        .copied()
        .filter(|config_id| !points.interacted.contains(config_id))
        .collect();
    rsp.to_be_explore_dungeon_entry_list = to_be_explored;
}

/// Fills the areas without a city list (no city rows yet).
pub fn fill_scene_area_rsp(world: &World, player: Entity, rsp: &mut GetSceneAreaRsp) {
    let Some(points) = scene_points(world, player, SceneId(rsp.scene_id)) else {
        return;
    };
    rsp.area_id_list = points.areas.iter().copied().collect();
}

/// A changed area keeps its state, the rest follow the rows.
pub fn map_areas(rows: &Table<MapAreaRow>, changed: Option<&MapAreas>) -> Vec<MapAreaInfo> {
    let changed_state = |id| changed.and_then(|areas| areas.0.get(&id)).copied();
    rows.iter()
        .map(|row| MapAreaInfo {
            map_area_id: row.id,
            is_open: changed_state(row.id).unwrap_or(row.map_area_state == MapAreaState::MistOpen),
            ..Default::default()
        })
        .collect()
}

/// Any row's area, notified even when unchanged.
pub fn change_map_area(world: &mut World, player: Entity, area: u32, open: bool) -> bool {
    let data = world.resource::<GameData>().0.clone();
    if data.scene().map_areas.get(area).is_none() {
        debug!("map area {area} has no row to change");
        return false;
    }

    match world.get_mut::<MapAreas>(player) {
        Some(mut areas) => {
            areas.0.insert(area, open);
        }
        None => {
            let areas = MapAreas(BTreeMap::from([(area, open)]));
            world.entity_mut(player).insert(areas);
        }
    }

    let info = MapAreaInfo {
        map_area_id: area,
        is_open: open,
        ..Default::default()
    };

    let notify = MapAreaChangeNotify {
        map_area_info_list: vec![info],
        ..Default::default()
    };

    send_to_world(world, player, notify);

    true
}

pub fn scene_points(world: &World, player: Entity, scene: SceneId) -> Option<&ScenePoints> {
    world.get::<SceneProgress>(player)?.0.get(&scene)
}

fn config_point(world: &World, scene: SceneId, point: PointId) -> Option<&ScenePoint> {
    let data = &world.resource::<GameData>().0;
    data.scene().points.get(&scene)?.get(point)
}

/// The kinds that cast to `SceneTransPoint`.
pub fn is_trans_point(kind: ScenePointKind) -> bool {
    matches!(
        kind,
        ScenePointKind::SceneTransPoint
            | ScenePointKind::VirtualTransPoint
            | ScenePointKind::DungeonEntry
    )
}

/// Whether the point can be unlocked past its explore check, which `is_held` makes.
fn can_be_unlocked(config: &ScenePoint) -> bool {
    match config.kind {
        ScenePointKind::PersonalSceneJumpPoint
        | ScenePointKind::SceneBuildingPoint
        | ScenePointKind::SceneVehicleSummonPoint => true,
        kind if is_trans_point(kind) => !config.unlocked,
        _ => false,
    }
}

/// A door a quest owns: a step locks it again, or each dungeon is a story one or a step's goal.
fn is_quest_door(data: &ResourcePack, scene: SceneId, point: PointId, config: &ScenePoint) -> bool {
    let door = config.kind == ScenePointKind::DungeonEntry
        && config.dungeon_random_list.is_empty()
        && !config.dungeon_ids.is_empty();
    if !door {
        return false;
    }

    let quests = data.quest();
    let story = |dungeon| {
        let row = data.dungeon().dungeons.get(dungeon);
        row.is_some_and(DungeonRow::is_story) || quests.enters_dungeon(dungeon)
    };

    quests.locks_point(scene, point) || config.dungeon_ids.iter().copied().all(story)
}

/// Clears a lock.
///
/// True when the point was not recorded.
fn record(world: &mut World, player: Entity, scene: SceneId, point: PointId) -> bool {
    let mut entity = world.entity_mut(player);
    let mut progress = entity.take::<SceneProgress>().unwrap_or_default();
    let points = progress.0.entry(scene).or_default();
    points.locked_points.remove(&point);
    points.to_be_explored.remove(&point);
    let fresh = points.points.insert(point);
    entity.insert(progress);

    fresh
}

fn record_area(world: &mut World, player: Entity, scene: SceneId, area: u32) -> bool {
    let mut entity = world.entity_mut(player);
    let mut progress = entity.take::<SceneProgress>().unwrap_or_default();
    let fresh = progress.0.entry(scene).or_default().areas.insert(area);
    entity.insert(progress);

    fresh
}

fn update_points(
    world: &mut World,
    player: Entity,
    scene: SceneId,
    update: impl FnOnce(&mut ScenePoints),
) {
    let mut entity = world.entity_mut(player);
    let mut progress = entity.take::<SceneProgress>().unwrap_or_default();
    update(progress.0.entry(scene).or_default());
    entity.insert(progress);
}

fn level1_areas(world: &World, scene: SceneId) -> Vec<u32> {
    let data = &world.resource::<GameData>().0;
    data.scene()
        .world_areas
        .iter()
        .filter(|row| row.scene_id == scene && row.area_type == WorldAreaType::Level1)
        .map(|row| row.area_id1)
        .collect()
}

/// The whole world when it is the player's own.
fn send_to_world<M: Command>(world: &mut World, player: Entity, message: M) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };
    let recipient = if world.resource::<WorldOwner>().uid == uid {
        Recipient::World { except: None }
    } else {
        Recipient::Player(uid)
    };
    send(world, recipient, message);
}

/// The game's `RANK_SCENE`, which a test pins to the game's burst table.
const CHAIN_RANK: LoginRank = LoginRank(600);

pub(crate) fn register(registrar: &mut Registrar) {
    registrar.persist(SCENE_PROGRESS);
    registrar.on_request(marks::on_mark_map);
    registrar.on_notify::<DeleteMapMarkListReq>(marks::on_delete_mark_list);
    registrar.on_request(marks::tips::on_get_map_mark_tips);
    registrar.on_request(seen_monsters::on_see_monster);
    registrar.on_request(map_layers::on_unlock_map_layer_group);
    registrar.on_request(map_layers::on_enter_map_layer);
    registrar.on_player(PlayerPhase::Login, marks::clear_deleting_scenes);
    registrar.on_player(PlayerPhase::Login, chains::init_chains);
    registrar.login_notify(CHAIN_RANK, seen_monsters::notify_all);
    registrar.login_notify(CHAIN_RANK, chains::notify_all);
}

#[cfg(test)]
pub(crate) mod tests {
    use std::collections::HashMap;

    use open_shen_resources::{
        ActivityCondExec, ActivityCondRow, ActivityTables, CityRow, DungeonEntryRow, DungeonTables,
        GadgetRow, GadgetTables, HexenzirkelTopicRow, MapLayerFloorRow, MapLayerGroupRow,
        MapLayerRow, MapTagRow, MonsterRow, MonsterTables, NewActivityActionType, QuestContent,
        QuestContentType, QuestExec, QuestExecType, QuestTables, ScenePoints as PointFile,
        SceneRow, SceneTables, SubQuestRow, TeamResonanceCond, TeamResonanceRow, TypeName,
        WorldAreaRow, WorldLevelRow,
    };
    use open_shen_types::{AvatarId, DungeonId, ElementType, GadgetId, MonsterId, QuestId, Vec3};

    use super::*;
    use crate::basic::testing::{Harness, NOW, UID, test_pack};

    pub(crate) const TEYVAT: SceneId = SceneId(3);
    /// A second world scene, locked until a quest opens it.
    pub(crate) const OTHER_WORLD: SceneId = SceneId(101);
    /// A layer whose own floor row places it in Teyvat.
    pub(crate) const TEYVAT_LAYER: u32 = 3701;
    /// A layer of `OTHER_WORLD` shown on `CHASM_LAYER`'s floor.
    pub(crate) const SUB_LAYER: u32 = 10102;
    pub(crate) const CHASM_LAYER: u32 = 10101;
    pub(crate) const UNPLACED_LAYER: u32 = 999;
    pub(crate) const TEYVAT_GROUP: u32 = 37;
    pub(crate) const CHASM_GROUP: u32 = 101;
    pub(crate) const UNPLACED_GROUP: u32 = 999;
    /// A dungeon without the persistent subtype, as in the 7.2 pack.
    pub(crate) const DUNGEON: SceneId = SceneId(20116);
    /// Like 7.2 scene 4: its row allows marks and deletes them.
    pub(crate) const MARKS_DELETED: SceneId = SceneId(4);
    pub(crate) const WAYPOINT: PointId = PointId(10);
    pub(crate) const STATUE: PointId = PointId(11);
    pub(crate) const OPEN_FROM_START: PointId = PointId(12);
    pub(crate) const FORBIDDEN_DOMAIN: PointId = PointId(13);
    pub(crate) const DOMAIN: PointId = PointId(14);
    pub(crate) const SEAL_GADGET_POINT: PointId = PointId(15);
    pub(crate) const JUMP: PointId = PointId(16);
    /// Scene 3's point 262: Eula's story quest door, which no quest or group script unlocks.
    pub(crate) const PLOT_DOOR: PointId = PointId(17);
    pub(crate) const WIND_RESONANCE_CONFIG: &str = "TeamResonance_Wind_Lv2";
    const HEXENZIRKEL_AVATAR: AvatarId = AvatarId(10000022);
    pub(crate) const HEXENZIRKEL_SKILL: u32 = 225101;
    const MIST_OPEN_AREA: u32 = 1;
    const CLOSED_AREA: u32 = 2;
    const WAYPOINT_GADGET: GadgetId = GadgetId(70110002);
    const STATUE_GADGET: GadgetId = GadgetId(70110001);
    const SEAL_GADGET: GadgetId = GadgetId(70210001);
    const DOMAIN_CONFIG: u32 = 7;
    const FORBIDDEN_DOMAIN_CONFIG: u32 = 8;
    const PLOT_DUNGEON: DungeonId = DungeonId(1116);
    const FIGHT_DUNGEON: DungeonId = DungeonId(5008);

    fn point(kind: ScenePointKind, gadget_id: GadgetId) -> ScenePoint {
        ScenePoint {
            kind,
            gadget_id,
            area_id: 1,
            pos: Vec3::new(100.0, 200.0, 300.0),
            ..ScenePoint::default()
        }
    }

    /// Scene 3's points as 7.2 shapes them: a waypoint, a statue, a default-open point and others.
    pub(crate) fn scene_tables() -> SceneTables {
        let mut points = BTreeMap::new();
        points.insert(
            WAYPOINT,
            point(ScenePointKind::SceneTransPoint, WAYPOINT_GADGET),
        );
        let statue = ScenePoint {
            trans_type: TransPointType::Tower,
            ..point(ScenePointKind::SceneTransPoint, STATUE_GADGET)
        };

        points.insert(STATUE, statue);
        let open = ScenePoint {
            unlocked: true,
            ..point(ScenePointKind::SceneTransPoint, WAYPOINT_GADGET)
        };

        points.insert(OPEN_FROM_START, open);
        let forbidden = ScenePoint {
            forbid_simple_unlock: true,
            ..point(ScenePointKind::DungeonEntry, WAYPOINT_GADGET)
        };

        points.insert(FORBIDDEN_DOMAIN, forbidden);
        let domain = ScenePoint {
            dungeon_ids: vec![FIGHT_DUNGEON],
            ..point(ScenePointKind::DungeonEntry, STATUE_GADGET)
        };

        points.insert(DOMAIN, domain);
        let plot_door = ScenePoint {
            forbid_simple_unlock: true,
            dungeon_ids: vec![PLOT_DUNGEON],
            ..point(ScenePointKind::DungeonEntry, WAYPOINT_GADGET)
        };

        points.insert(PLOT_DOOR, plot_door);
        points.insert(
            SEAL_GADGET_POINT,
            point(ScenePointKind::SceneTransPoint, SEAL_GADGET),
        );
        let jump = ScenePoint {
            unlocked: true,
            ..point(ScenePointKind::PersonalSceneJumpPoint, WAYPOINT_GADGET)
        };

        points.insert(JUMP, jump);
        let area = |id, area_type, area_id1, area_id2| WorldAreaRow {
            id,
            scene_id: TEYVAT,
            area_type,
            area_id1,
            area_id2,
            ..Default::default()
        };

        let statue_area = WorldAreaRow {
            element_type: ElementType::Wind,
            ..area(1, WorldAreaType::Level1, 1, 0)
        };

        let other_world_area = WorldAreaRow {
            scene_id: OTHER_WORLD,
            ..area(201, WorldAreaType::Level1, 20, 0)
        };

        let areas = vec![
            statue_area,
            area(101, WorldAreaType::Level2, 1, 1),
            area(102, WorldAreaType::Level2, 1, 2),
            other_world_area,
        ];
        let scene = |id, scene_type| SceneRow { id, scene_type, ..SceneRow::default() };
        let teyvat = SceneRow {
            is_allow_map_mark_point: true,
            ..scene(TEYVAT, SceneType::World)
        };

        let marks_deleted = SceneRow {
            is_allow_map_mark_point: true,
            is_delete_map_mark_point: true,
            ..scene(MARKS_DELETED, SceneType::World)
        };

        let scenes = vec![
            teyvat,
            marks_deleted,
            scene(DUNGEON, SceneType::Dungeon),
            scene(OTHER_WORLD, SceneType::World),
        ];
        let world_level = |level, monster_level| WorldLevelRow { level, monster_level };
        let world_levels = vec![world_level(1, 26), world_level(2, 34)];
        let map_area = |id, map_area_state| MapAreaRow { id, scene_id: TEYVAT, map_area_state };
        let map_areas = vec![
            map_area(MIST_OPEN_AREA, MapAreaState::MistOpen),
            map_area(CLOSED_AREA, MapAreaState::None),
        ];

        SceneTables {
            scenes: Table::from_rows("scenes", scenes).unwrap(),
            points: HashMap::from([(TEYVAT, PointFile { points })]),
            world_areas: Table::from_rows("areas", areas).unwrap(),
            world_levels: Table::from_rows("world levels", world_levels).unwrap(),
            map_areas: Table::from_rows("map areas", map_areas).unwrap(),
            map_layers: Table::from_rows("map layers", map_layer_rows()).unwrap(),
            map_layer_floors: Table::from_rows("map layer floors", map_layer_floors()).unwrap(),
            map_layer_groups: Table::from_rows("map layer groups", map_layer_groups()).unwrap(),
            map_tags: Table::from_rows("map tags", map_tags()).unwrap(),
            cities: Table::from_rows("cities", cities()).unwrap(),
            team_resonances: Table::from_rows("resonances", team_resonances()).unwrap(),
            hexenzirkel_topics: Table::from_rows("topics", hexenzirkel_topics()).unwrap(),
            ..SceneTables::default()
        }
    }

    fn map_layer_rows() -> Vec<MapLayerRow> {
        let layer = |id, floor_id| MapLayerRow { id, floor_id };
        vec![
            layer(TEYVAT_LAYER, TEYVAT_LAYER),
            layer(CHASM_LAYER, CHASM_LAYER),
            layer(SUB_LAYER, CHASM_LAYER),
        ]
    }

    fn map_layer_floors() -> Vec<MapLayerFloorRow> {
        let floor = |id, group_id| MapLayerFloorRow { id, group_id };
        vec![
            floor(TEYVAT_LAYER, TEYVAT_GROUP),
            floor(CHASM_LAYER, CHASM_GROUP),
        ]
    }

    fn map_layer_groups() -> Vec<MapLayerGroupRow> {
        let group = |id, area_id_list| MapLayerGroupRow { id, area_id_list, ..Default::default() };
        vec![group(TEYVAT_GROUP, vec![1]), group(CHASM_GROUP, vec![20])]
    }

    fn map_tags() -> Vec<MapTagRow> {
        vec![
            MapTagRow { id: 4, city_id: 1 },
            MapTagRow { id: 5, city_id: 2 },
            MapTagRow { id: 7, city_id: 0 },
        ]
    }

    fn cities() -> Vec<CityRow> {
        let city = |city_id, area_id_vec| CityRow { city_id, area_id_vec, ..CityRow::default() };
        vec![city(1, vec![3, 1]), city(2, vec![5])]
    }

    pub(crate) const SLIME: MonsterId = MonsterId(20_010_101);
    pub(crate) const CRANE: MonsterId = MonsterId(28_020_301);

    pub(crate) fn monster_tables() -> MonsterTables {
        let monster = |id| MonsterRow { id, ..MonsterRow::default() };
        let monsters = vec![monster(SLIME), monster(CRANE)];

        MonsterTables {
            monsters: Table::from_rows("monsters", monsters).unwrap(),
            ..MonsterTables::default()
        }
    }

    /// The rows behind `PLOT_DOOR` and `DOMAIN`.
    pub(crate) fn dungeon_tables() -> DungeonTables {
        let row = |id, dungeon_type: &str| DungeonRow {
            id,
            dungeon_type: dungeon_type.to_owned(),
            ..DungeonRow::default()
        };
        let rows = vec![
            row(PLOT_DUNGEON, "DUNGEON_PLOT"),
            row(FIGHT_DUNGEON, "DUNGEON_DAILY_FIGHT"),
        ];
        let entry = |id, dungeon_entry_id| DungeonEntryRow {
            id,
            dungeon_entry_id,
            scene_id: TEYVAT,
            ..DungeonEntryRow::default()
        };
        let entries = vec![
            entry(DOMAIN_CONFIG, DOMAIN),
            entry(FORBIDDEN_DOMAIN_CONFIG, FORBIDDEN_DOMAIN),
        ];

        DungeonTables {
            dungeons: Table::from_rows("dungeons", rows).unwrap(),
            entries: Table::from_rows("entries", entries).unwrap(),
            ..DungeonTables::default()
        }
    }

    /// 7.2's Impetuous Winds and Protective Canopy rows.
    fn team_resonances() -> Vec<TeamResonanceRow> {
        let wind = TeamResonanceRow {
            team_resonance_id: 10301,
            team_resonance_group_id: 103,
            level: 1,
            wind_avatar_count: 2,
            open_config: WIND_RESONANCE_CONFIG.to_owned(),
            param_list: vec![-0.15, 0.1],
            ..TeamResonanceRow::default()
        };
        let all_different = TeamResonanceRow {
            team_resonance_id: 10801,
            team_resonance_group_id: 108,
            level: 1,
            cond: TeamResonanceCond::AllDifferent,
            open_config: "TeamResonance_AllDifferent".to_owned(),
            param_list: vec![0.15],
            ..TeamResonanceRow::default()
        };

        vec![wind, all_different]
    }

    fn hexenzirkel_topics() -> Vec<HexenzirkelTopicRow> {
        vec![HexenzirkelTopicRow {
            avatar_id: HEXENZIRKEL_AVATAR,
            skill_id: HEXENZIRKEL_SKILL,
        }]
    }

    pub(crate) fn gadget_tables() -> GadgetTables {
        let gadget = |id, gadget_type: &str| GadgetRow {
            id,
            gadget_type: gadget_type.to_owned(),
            ..GadgetRow::default()
        };
        let rows = vec![
            gadget(WAYPOINT_GADGET, "TransPointSecond"),
            gadget(STATUE_GADGET, "TransPointFirst"),
            gadget(SEAL_GADGET, "TransPointSecondGadget"),
        ];

        GadgetTables {
            gadgets: Table::from_rows("gadgets", rows).unwrap(),
            ..GadgetTables::default()
        }
    }

    fn unlocked_notifies(harness: &mut Harness) -> Vec<ScenePointUnlockNotify> {
        harness
            .sent()
            .into_iter()
            .filter_map(|packet| ScenePointUnlockNotify::try_from(packet).ok())
            .collect()
    }

    #[test]
    fn a_point_is_unlocked_once_recorded_and_notified_to_the_world() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        assert!(!is_point_unlocked(&harness.world, player, TEYVAT, WAYPOINT));

        assert!(unlock_point(&mut harness.world, player, TEYVAT, WAYPOINT));
        assert!(is_point_unlocked(&harness.world, player, TEYVAT, WAYPOINT));
        let notifies = unlocked_notifies(&mut harness);
        assert_eq!(notifies.len(), 1);
        assert_eq!(notifies[0].scene_id, TEYVAT.0);
        assert_eq!(notifies[0].point_list, [WAYPOINT.0]);
        harness.settle();
        assert!(
            harness
                .events()
                .contains(&PlayerEventKind::PointUnlocked { scene_id: TEYVAT, point_id: WAYPOINT })
        );
    }

    #[test]
    fn unlocking_a_point_twice_notifies_again_but_emits_once() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        assert!(unlock_point(&mut harness.world, player, TEYVAT, WAYPOINT));
        assert!(unlock_point(&mut harness.world, player, TEYVAT, WAYPOINT));
        assert_eq!(unlocked_notifies(&mut harness).len(), 2);
        harness.settle();
        let unlocked = harness
            .events()
            .into_iter()
            .filter(|kind| matches!(kind, PlayerEventKind::PointUnlocked { .. }))
            .count();
        assert_eq!(unlocked, 1);
    }

    #[test]
    fn a_point_open_from_the_start_is_unlocked_but_cannot_be_unlocked_again() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        assert!(is_point_unlocked(
            &harness.world,
            player,
            TEYVAT,
            OPEN_FROM_START
        ));
        assert!(!unlock_point(
            &mut harness.world,
            player,
            TEYVAT,
            OPEN_FROM_START
        ));
        assert!(unlocked_notifies(&mut harness).is_empty());
    }

    #[test]
    fn a_locked_point_is_not_unlocked_until_unlocked_again() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let mut progress = SceneProgress::default();
        let scene = progress.0.entry(TEYVAT).or_default();
        scene.points.insert(WAYPOINT);
        scene.locked_points.insert(WAYPOINT);
        harness.world.entity_mut(player).insert(progress);
        assert!(!is_point_unlocked(&harness.world, player, TEYVAT, WAYPOINT));

        unlock_point(&mut harness.world, player, TEYVAT, WAYPOINT);
        assert!(is_point_unlocked(&harness.world, player, TEYVAT, WAYPOINT));
    }

    #[test]
    fn an_unknown_point_or_scene_is_never_unlocked() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        assert!(!unlock_point(
            &mut harness.world,
            player,
            TEYVAT,
            PointId(404)
        ));
        assert!(!unlock_point(
            &mut harness.world,
            player,
            SceneId(9),
            WAYPOINT
        ));
        assert!(!is_point_unlocked(
            &harness.world,
            player,
            SceneId(9),
            WAYPOINT
        ));
    }

    #[test]
    fn the_client_unlocks_only_normal_points_of_unlocking_gadgets() {
        let harness = Harness::spawned();
        let world = &harness.world;
        assert_eq!(
            check_client_unlock(world, TEYVAT, WAYPOINT),
            Ok(ClientUnlock::Unlock)
        );
        assert_eq!(
            check_client_unlock(world, TEYVAT, DOMAIN),
            Ok(ClientUnlock::Unlock)
        );
        assert_eq!(
            check_client_unlock(world, TEYVAT, SEAL_GADGET_POINT),
            Ok(ClientUnlock::Ignore)
        );
        assert_eq!(
            check_client_unlock(world, TEYVAT, STATUE),
            Err(Retcode::FAIL)
        );
        assert_eq!(
            check_client_unlock(world, TEYVAT, FORBIDDEN_DOMAIN),
            Err(Retcode::FAIL)
        );
        assert_eq!(check_client_unlock(world, TEYVAT, JUMP), Err(Retcode::FAIL));
        assert_eq!(
            check_client_unlock(world, TEYVAT, PointId(404)),
            Err(Retcode::NOT_FOUND_CONFIG)
        );
    }

    #[test]
    fn a_level_one_area_unlocks_once_with_a_notify() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        assert!(!unlock_area(&mut harness.world, player, TEYVAT, 2));
        assert!(unlock_area(&mut harness.world, player, TEYVAT, 1));
        assert!(!unlock_area(&mut harness.world, player, TEYVAT, 1));
        let notifies: Vec<_> = harness
            .sent()
            .into_iter()
            .filter_map(|packet| SceneAreaUnlockNotify::try_from(packet).ok())
            .collect();
        assert_eq!(notifies.len(), 1);
        assert_eq!(notifies[0].area_list, [1]);
        harness.settle();
        assert!(
            harness
                .events()
                .contains(&PlayerEventKind::AreaUnlocked { scene_id: TEYVAT, area_id: 1 })
        );
    }

    #[test]
    fn unlock_all_sends_every_point_then_every_area() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let unlocked = unlock_all(&mut harness.world, player, TEYVAT, MapCategory::All);
        assert_eq!(unlocked.points.len(), 6);
        assert_eq!(unlocked.areas, [1]);
        let sent = harness.sent();
        assert_eq!(sent.len(), 2);
        let points = ScenePointUnlockNotify::try_from(sent[0].clone()).unwrap();
        let mut expected = vec![WAYPOINT.0, STATUE.0, FORBIDDEN_DOMAIN.0, DOMAIN.0];
        expected.extend([SEAL_GADGET_POINT.0, JUMP.0]);
        assert_eq!(points.point_list, expected);
        let areas = SceneAreaUnlockNotify::try_from(sent[1].clone()).unwrap();
        assert_eq!(areas.area_list, [1]);
        assert!(is_point_unlocked(&harness.world, player, TEYVAT, STATUE));

        let again = unlock_all(&mut harness.world, player, TEYVAT, MapCategory::All);
        assert!(again.points.is_empty() && again.areas.is_empty());
    }

    #[test]
    fn unlock_all_leaves_its_events_to_the_caller_points_first() {
        let mut harness = Harness::spawned();
        let player = harness.player;

        let unlocked = unlock_all(&mut harness.world, player, TEYVAT, MapCategory::All);
        harness.settle();

        let emitted = harness.events().into_iter().filter(|kind| {
            matches!(
                kind,
                PlayerEventKind::PointUnlocked { .. } | PlayerEventKind::AreaUnlocked { .. }
            )
        });

        assert_eq!(emitted.count(), 0);
        let events = unlocked.events();
        assert_eq!(events.len(), 7);
        assert_eq!(
            events[0],
            PlayerEventKind::PointUnlocked { scene_id: TEYVAT, point_id: unlocked.points[0] }
        );
        assert_eq!(
            events[6],
            PlayerEventKind::AreaUnlocked { scene_id: TEYVAT, area_id: 1 }
        );
    }

    #[test]
    fn a_nation_joins_the_region_switcher_with_its_first_unlocked_area() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        assert!(unlocked_map_tags(&harness.world, player).is_empty());

        assert!(unlock_area(&mut harness.world, player, TEYVAT, 1));

        assert_eq!(unlocked_map_tags(&harness.world, player), [4].into());
    }

    /// Locks `WAYPOINT` and `DOMAIN` again when cond 7 expires.
    fn harness_with_event_points() -> Harness {
        let lock = |point: PointId| ActivityCondExec {
            exec_type: TypeName::Known(NewActivityActionType::LockPoint),
            param: vec![point.0.to_string()],
        };
        let cond = ActivityCondRow {
            cond_id: 7,
            expire_exec: vec![lock(WAYPOINT), lock(DOMAIN)],
            ..ActivityCondRow::default()
        };
        let mut pack = test_pack();
        pack.set_activity(ActivityTables {
            conds: Table::from_rows("conds", vec![cond]).unwrap(),
            ..ActivityTables::default()
        });

        Harness::restored_on(pack, &SaveEnvelope::default(), NOW, true)
    }

    #[test]
    fn unlock_all_leaves_a_point_an_activity_locks_again_on_expiry() {
        let mut harness = harness_with_event_points();
        let player = harness.player;

        let unlocked = unlock_all(&mut harness.world, player, TEYVAT, MapCategory::All);

        assert!(!unlocked.points.contains(&WAYPOINT));
        assert!(!unlocked.points.contains(&DOMAIN));
        assert!(unlocked.points.contains(&STATUE));
        assert!(!is_point_unlocked(&harness.world, player, TEYVAT, WAYPOINT));
    }

    #[test]
    fn a_recorded_event_point_is_relocked_unless_one_of_its_conds_is_held() {
        let mut harness = harness_with_event_points();
        let player = harness.player;
        assert!(unlock_point(&mut harness.world, player, TEYVAT, WAYPOINT));
        assert!(unlock_point(&mut harness.world, player, TEYVAT, STATUE));
        harness.sent();

        relock_event_points(&mut harness.world, player, |_, cond| cond == 7);
        assert!(is_point_unlocked(&harness.world, player, TEYVAT, WAYPOINT));
        assert!(harness.sent().is_empty());

        relock_event_points(&mut harness.world, player, |_, _| false);
        assert!(!is_point_unlocked(&harness.world, player, TEYVAT, WAYPOINT));
        assert!(is_point_unlocked(&harness.world, player, TEYVAT, STATUE));
        let notifies = unlocked_notifies(&mut harness);
        assert_eq!(notifies.len(), 1);
        assert_eq!(notifies[0].locked_point_list, [WAYPOINT.0]);
    }

    #[test]
    fn unlock_all_unfreezes_a_group_limited_door_even_one_already_unlocked() {
        let mut tables = scene_tables();
        let points = tables.points.get_mut(&TEYVAT).unwrap();
        points.points.get_mut(&DOMAIN).unwrap().group_limit = true;
        let mut pack = test_pack();
        pack.set_scene(tables);
        let mut harness = Harness::restored_on(pack, &SaveEnvelope::default(), NOW, true);
        let player = harness.player;
        assert!(unlock_point(&mut harness.world, player, TEYVAT, DOMAIN));
        harness.sent();

        let unlocked = unlock_all(&mut harness.world, player, TEYVAT, MapCategory::All);

        assert!(!unlocked.points.contains(&DOMAIN));
        let unfrozen = UnfreezeGroupLimitNotify {
            scene_id: TEYVAT.0,
            point_id: DOMAIN.0,
            ..UnfreezeGroupLimitNotify::default()
        };

        assert!(harness.sent().contains(&unfrozen.into()));
        let points = scene_points(&harness.world, player, TEYVAT).unwrap();
        assert!(points.group_unlimit.contains(&DOMAIN));
    }

    #[test]
    fn a_held_entrance_loses_its_unlock_and_refuses_unlocking_without_a_notify() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        assert!(unlock_point(&mut harness.world, player, TEYVAT, DOMAIN));
        harness.sent();

        hold_unexplored(&mut harness.world, player, TEYVAT, BTreeSet::from([DOMAIN]));

        assert!(!is_point_unlocked(&harness.world, player, TEYVAT, DOMAIN));
        assert!(!unlock_point(&mut harness.world, player, TEYVAT, DOMAIN));
        assert!(harness.sent().is_empty());
        let held = &scene_points(&harness.world, player, TEYVAT)
            .unwrap()
            .not_explored;
        assert_eq!(*held, BTreeSet::from([DOMAIN]));
    }

    #[test]
    fn a_hold_replaces_the_last_one() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        hold_unexplored(&mut harness.world, player, TEYVAT, BTreeSet::from([DOMAIN]));

        hold_unexplored(&mut harness.world, player, TEYVAT, BTreeSet::new());

        assert!(unlock_point(&mut harness.world, player, TEYVAT, DOMAIN));
    }

    #[test]
    fn a_released_entrance_unlocks_again_and_is_released_once() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        hold_unexplored(&mut harness.world, player, TEYVAT, BTreeSet::from([DOMAIN]));

        assert!(release_unexplored(
            &mut harness.world,
            player,
            TEYVAT,
            DOMAIN
        ));
        assert!(!release_unexplored(
            &mut harness.world,
            player,
            TEYVAT,
            DOMAIN
        ));
        assert!(unlock_point(&mut harness.world, player, TEYVAT, DOMAIN));
    }

    fn to_be_explored(harness: &Harness) -> BTreeSet<PointId> {
        let points = scene_points(&harness.world, harness.player, TEYVAT);
        points
            .map(|points| points.to_be_explored.clone())
            .unwrap_or_default()
    }

    #[test]
    fn a_released_entrance_is_to_be_explored_until_it_unlocks() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        hold_unexplored(&mut harness.world, player, TEYVAT, BTreeSet::from([DOMAIN]));

        release_unexplored(&mut harness.world, player, TEYVAT, DOMAIN);
        let released = to_be_explored(&harness);
        unlock_point(&mut harness.world, player, TEYVAT, DOMAIN);

        assert_eq!(released, BTreeSet::from([DOMAIN]));
        assert!(to_be_explored(&harness).is_empty());
    }

    #[test]
    fn a_login_replaces_the_to_be_explored_entrances() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        set_to_be_explored(&mut harness.world, player, TEYVAT, BTreeSet::from([DOMAIN]));

        set_to_be_explored(
            &mut harness.world,
            player,
            TEYVAT,
            BTreeSet::from([WAYPOINT]),
        );

        assert_eq!(to_be_explored(&harness), BTreeSet::from([WAYPOINT]));
    }

    fn explore_lists(harness: &Harness) -> [Vec<u32>; 3] {
        let mut rsp = GetScenePointRsp { scene_id: TEYVAT.0, ..GetScenePointRsp::default() };
        fill_scene_point_rsp(&harness.world, harness.player, &mut rsp);

        [
            rsp.not_explored_dungeon_entry_list,
            rsp.to_be_explore_dungeon_entry_list,
            rsp.not_interact_dungeon_entry_list,
        ]
    }

    #[test]
    fn the_point_answer_lists_the_held_and_to_be_explored_entrances_by_config_id() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let held = BTreeSet::from([FORBIDDEN_DOMAIN, WAYPOINT]);
        hold_unexplored(&mut harness.world, player, TEYVAT, held);
        set_to_be_explored(&mut harness.world, player, TEYVAT, BTreeSet::from([DOMAIN]));

        let [not_explored, to_be_explored, not_interacted] = explore_lists(&harness);

        assert_eq!(not_explored, [FORBIDDEN_DOMAIN_CONFIG]);
        assert_eq!(to_be_explored, [DOMAIN_CONFIG]);
        assert_eq!(not_interacted, [DOMAIN_CONFIG]);
    }

    #[test]
    fn an_interaction_marks_every_to_be_explored_entrance_seen() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        set_to_be_explored(&mut harness.world, player, TEYVAT, BTreeSet::from([DOMAIN]));

        interact_to_be_explored(&mut harness.world, player, TEYVAT);

        let [_, to_be_explored, not_interacted] = explore_lists(&harness);
        assert_eq!(to_be_explored, [DOMAIN_CONFIG]);
        assert!(not_interacted.is_empty());
        let interacted = &scene_points(&harness.world, player, TEYVAT)
            .unwrap()
            .interacted;
        assert_eq!(*interacted, BTreeSet::from([DOMAIN_CONFIG]));
    }

    #[test]
    fn unlock_all_skips_a_held_entrance() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        hold_unexplored(&mut harness.world, player, TEYVAT, BTreeSet::from([DOMAIN]));

        let unlocked = unlock_all(&mut harness.world, player, TEYVAT, MapCategory::All);

        assert_eq!(unlocked.points.len(), 5);
        assert!(!is_point_unlocked(&harness.world, player, TEYVAT, DOMAIN));
    }

    #[test]
    fn unlock_all_leaves_a_door_listing_only_plot_dungeons_to_its_quest() {
        let mut harness = Harness::spawned();
        let player = harness.player;

        let unlocked = unlock_all(&mut harness.world, player, TEYVAT, MapCategory::All);

        assert_eq!(unlocked.points.len(), 6);
        assert!(!is_point_unlocked(
            &harness.world,
            player,
            TEYVAT,
            PLOT_DOOR
        ));
        assert!(is_point_unlocked(&harness.world, player, TEYVAT, DOMAIN));
        assert!(unlock_point(&mut harness.world, player, TEYVAT, PLOT_DOOR));
    }

    #[test]
    fn a_quest_door_is_one_a_step_locks_or_whose_every_dungeon_is_story_or_a_step_goal() {
        let (plot, fight, goal) = (DungeonId(1116), DungeonId(5008), DungeonId(4043));
        let (mirror, locked_fight) = (DungeonId(1213), DungeonId(5009));
        let row = |id, kind: &str| DungeonRow {
            id,
            dungeon_type: kind.to_owned(),
            ..DungeonRow::default()
        };

        let rows = vec![
            row(plot, "DUNGEON_PLOT"),
            row(fight, "DUNGEON_DAILY_FIGHT"),
            row(goal, "DUNGEON_FIGHT"),
            row(mirror, "DUNGEON_BIGWORLD_MIRROR"),
            row(locked_fight, "DUNGEON_FIGHT"),
        ];
        let lock = QuestExec {
            kind: TypeName::Known(QuestExecType::LockPoint),
            params: vec!["3".into(), "455,456".into()],
        };

        let enter = QuestContent {
            kind: TypeName::Known(QuestContentType::EnterDungeon),
            params: vec![i64::from(goal.0), 0],
            ..QuestContent::default()
        };

        let step = SubQuestRow {
            id: QuestId(1),
            finish_cond: vec![enter],
            finish_exec: vec![lock],
            ..SubQuestRow::default()
        };

        let mut data = ResourcePack::for_tests("7.2.0");
        data.set_dungeon(DungeonTables {
            dungeons: Table::from_rows("dungeons", rows).unwrap(),
            ..DungeonTables::default()
        });

        let subs = Table::from_rows("quests", vec![step]).unwrap();
        data.set_quest(QuestTables::new(
            Table::default(),
            subs,
            Table::default(),
            Table::default(),
        ));

        let door = |dungeon_ids: Vec<DungeonId>, dungeon_random_list: Vec<u32>| ScenePoint {
            dungeon_ids,
            dungeon_random_list,
            ..point(ScenePointKind::DungeonEntry, STATUE_GADGET)
        };

        let owned =
            |point, config: &ScenePoint| is_quest_door(&data, TEYVAT, PointId(point), config);

        assert!(owned(1, &door(vec![plot], vec![])));
        assert!(owned(2, &door(vec![mirror], vec![])));
        assert!(owned(3, &door(vec![plot, goal], vec![])));
        assert!(owned(455, &door(vec![locked_fight], vec![])));
        assert!(!owned(4, &door(vec![plot, fight], vec![])));
        assert!(!owned(5, &door(vec![plot], vec![1])));
        assert!(!owned(6, &door(vec![fight], vec![])));
        assert!(!owned(7, &door(vec![], vec![])));
        let waypoint = point(ScenePointKind::SceneTransPoint, WAYPOINT_GADGET);
        assert!(!owned(456, &waypoint));
    }

    #[test]
    fn the_point_and_area_answers_list_the_records() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        unlock_point(&mut harness.world, player, TEYVAT, WAYPOINT);
        unlock_area(&mut harness.world, player, TEYVAT, 1);
        let mut points = GetScenePointRsp { scene_id: TEYVAT.0, ..GetScenePointRsp::default() };
        fill_scene_point_rsp(&harness.world, player, &mut points);
        assert_eq!(points.unlocked_point_list, [WAYPOINT.0]);
        assert_eq!(points.unlock_area_list, [1]);
        assert!(points.locked_point_list.is_empty());
        let mut areas = GetSceneAreaRsp { scene_id: TEYVAT.0, ..GetSceneAreaRsp::default() };
        fill_scene_area_rsp(&harness.world, player, &mut areas);
        assert_eq!(areas.area_id_list, [1]);
    }

    #[test]
    fn the_point_answer_names_whose_points_it_lists() {
        let harness = Harness::spawned();
        let mut points = GetScenePointRsp { scene_id: TEYVAT.0, ..GetScenePointRsp::default() };
        fill_scene_point_rsp(&harness.world, harness.player, &mut points);
        assert_eq!(points.belong_uid, UID.0);
        assert!(points.unlocked_point_list.is_empty());
    }

    fn point_notifies(harness: &mut Harness) -> Vec<(Recipient, ScenePointUnlockNotify)> {
        harness
            .world
            .resource_mut::<Outbox>()
            .take()
            .into_iter()
            .filter_map(|out| Some((out.to, ScenePointUnlockNotify::try_from(out.packet).ok()?)))
            .collect()
    }

    #[test]
    fn hiding_a_point_takes_it_out_of_the_unhidden_set_and_tells_the_world() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let shown = PointVisibility::Shown;
        set_point_hidden(&mut harness.world, player, TEYVAT, WAYPOINT, shown);
        set_point_hidden(&mut harness.world, player, TEYVAT, PointId(404), shown);
        let hidden = PointVisibility::Hidden;
        set_point_hidden(&mut harness.world, player, TEYVAT, WAYPOINT, hidden);

        let progress = harness.world.get::<SceneProgress>(player).unwrap();
        let points = &progress.0[&TEYVAT];
        assert_eq!(points.hidden, BTreeSet::from([WAYPOINT]));
        assert_eq!(points.unhidden, BTreeSet::from([PointId(404)]));
        let world = Recipient::World { except: None };
        let notify = |unhide: Vec<u32>, hide: Vec<u32>| ScenePointUnlockNotify {
            scene_id: TEYVAT.0,
            unhide_point_list: unhide,
            hide_point_list: hide,
            ..ScenePointUnlockNotify::default()
        };

        assert_eq!(
            point_notifies(&mut harness),
            [
                (world.clone(), notify(vec![WAYPOINT.0], vec![])),
                (world.clone(), notify(vec![404], vec![])),
                (world, notify(vec![], vec![WAYPOINT.0])),
            ]
        );
    }

    #[test]
    fn lock_points_undoes_unlocks_and_announces_the_list_once() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        unlock_point(&mut harness.world, player, TEYVAT, WAYPOINT);
        harness.world.resource_mut::<Outbox>().take();

        assert!(lock_points(
            &mut harness.world,
            player,
            TEYVAT,
            &[WAYPOINT, STATUE]
        ));

        assert!(!is_point_unlocked(&harness.world, player, TEYVAT, WAYPOINT));
        let progress = harness.world.get::<SceneProgress>(player).unwrap();
        assert!(!progress.0[&TEYVAT].points.contains(&WAYPOINT));
        let locked = ScenePointUnlockNotify {
            scene_id: TEYVAT.0,
            locked_point_list: vec![WAYPOINT.0, STATUE.0],
            ..ScenePointUnlockNotify::default()
        };

        let world = Recipient::World { except: None };
        assert_eq!(point_notifies(&mut harness), [(world, locked)]);
    }

    #[test]
    fn relock_points_counts_the_dropped_unlocks_and_announces_each_point_once() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        unlock_point(&mut harness.world, player, TEYVAT, WAYPOINT);
        unlock_point(&mut harness.world, player, TEYVAT, PLOT_DOOR);
        harness.world.resource_mut::<Outbox>().take();

        let list = [PLOT_DOOR, WAYPOINT, STATUE, PLOT_DOOR];
        let relocked = relock_points(&mut harness.world, player, TEYVAT, &list);

        assert_eq!(relocked, Ok(2));
        assert!(!is_point_unlocked(
            &harness.world,
            player,
            TEYVAT,
            PLOT_DOOR
        ));
        let progress = harness.world.get::<SceneProgress>(player).unwrap();
        assert!(progress.0[&TEYVAT].points.is_empty());
        assert!(progress.0[&TEYVAT].locked_points.is_empty());
        let locked = ScenePointUnlockNotify {
            scene_id: TEYVAT.0,
            locked_point_list: vec![WAYPOINT.0, STATUE.0, PLOT_DOOR.0],
            ..ScenePointUnlockNotify::default()
        };

        let world = Recipient::World { except: None };
        assert_eq!(point_notifies(&mut harness), [(world, locked)]);
    }

    #[test]
    fn relock_points_changes_nothing_for_an_unknown_point_or_one_open_from_the_start() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        unlock_point(&mut harness.world, player, TEYVAT, WAYPOINT);
        harness.world.resource_mut::<Outbox>().take();

        let unknown = [WAYPOINT, PointId(404)];
        let unknown = relock_points(&mut harness.world, player, TEYVAT, &unknown);
        let open = relock_points(&mut harness.world, player, TEYVAT, &[OPEN_FROM_START]);

        assert_eq!(unknown, Err(PointId(404)));
        assert_eq!(open, Err(OPEN_FROM_START));
        assert!(is_point_unlocked(&harness.world, player, TEYVAT, WAYPOINT));
        assert!(point_notifies(&mut harness).is_empty());
    }

    #[test]
    fn lock_points_stops_silently_at_a_point_without_a_config() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        unlock_point(&mut harness.world, player, TEYVAT, WAYPOINT);
        harness.world.resource_mut::<Outbox>().take();

        let list = [WAYPOINT, PointId(404), STATUE];
        assert!(!lock_points(&mut harness.world, player, TEYVAT, &list));

        let progress = harness.world.get::<SceneProgress>(player).unwrap();
        let locked = &progress.0[&TEYVAT].locked_points;
        assert!(locked.contains(&WAYPOINT));
        assert!(!locked.contains(&STATUE));
        assert!(point_notifies(&mut harness).is_empty());
    }

    #[test]
    fn unfreezing_a_group_limit_tells_the_player_once_and_needs_a_config_point() {
        let mut harness = Harness::spawned();
        let player = harness.player;

        assert!(unfreeze_group_limit(
            &mut harness.world,
            player,
            TEYVAT,
            STATUE
        ));
        assert!(unfreeze_group_limit(
            &mut harness.world,
            player,
            TEYVAT,
            STATUE
        ));
        assert!(!unfreeze_group_limit(
            &mut harness.world,
            player,
            TEYVAT,
            PointId(404)
        ));

        let sent: Vec<_> = harness.world.resource_mut::<Outbox>().take();
        let unfrozen = UnfreezeGroupLimitNotify {
            scene_id: TEYVAT.0,
            point_id: STATUE.0,
            ..UnfreezeGroupLimitNotify::default()
        };

        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].to, Recipient::Player(UID));
        assert_eq!(sent[0].packet, unfrozen.into());
        let mut points = GetScenePointRsp { scene_id: TEYVAT.0, ..GetScenePointRsp::default() };
        set_point_hidden(
            &mut harness.world,
            player,
            TEYVAT,
            WAYPOINT,
            PointVisibility::Hidden,
        );
        set_point_hidden(
            &mut harness.world,
            player,
            TEYVAT,
            JUMP,
            PointVisibility::Shown,
        );
        fill_scene_point_rsp(&harness.world, player, &mut points);
        assert_eq!(points.group_unlimit_point_list, [STATUE.0]);
        assert_eq!(points.hide_point_list, [WAYPOINT.0]);
        assert_eq!(points.unhide_point_list, [JUMP.0]);
    }

    fn open_map_areas(world: &World, player: Entity) -> Vec<(u32, bool)> {
        let data = world.resource::<GameData>().0.clone();
        map_areas(&data.scene().map_areas, world.get::<MapAreas>(player))
            .iter()
            .map(|info| (info.map_area_id, info.is_open))
            .collect()
    }

    #[test]
    fn only_mist_open_map_areas_start_open() {
        let harness = Harness::spawned();

        let open = open_map_areas(&harness.world, harness.player);

        assert_eq!(open, [(MIST_OPEN_AREA, true), (CLOSED_AREA, false)]);
    }

    #[test]
    fn a_changed_map_area_keeps_its_state_over_its_row_and_tells_the_world() {
        let mut harness = Harness::spawned();
        let player = harness.player;

        assert!(change_map_area(
            &mut harness.world,
            player,
            MIST_OPEN_AREA,
            false
        ));
        assert!(change_map_area(
            &mut harness.world,
            player,
            CLOSED_AREA,
            true
        ));
        assert!(change_map_area(
            &mut harness.world,
            player,
            CLOSED_AREA,
            true
        ));

        let open = open_map_areas(&harness.world, player);
        assert_eq!(open, [(MIST_OPEN_AREA, false), (CLOSED_AREA, true)]);
        let sent: Vec<_> = harness.world.resource_mut::<Outbox>().take();
        let notify = |map_area_id, is_open| MapAreaChangeNotify {
            map_area_info_list: vec![MapAreaInfo {
                map_area_id,
                is_open,
                ..MapAreaInfo::default()
            }],
            ..MapAreaChangeNotify::default()
        };

        let expected = [
            notify(MIST_OPEN_AREA, false),
            notify(CLOSED_AREA, true),
            notify(CLOSED_AREA, true),
        ];
        assert_eq!(sent.len(), expected.len());
        for (out, notify) in sent.into_iter().zip(expected) {
            assert_eq!(out.to, Recipient::World { except: None });
            assert_eq!(out.packet, notify.into());
        }
    }

    #[test]
    fn a_map_area_without_a_row_is_not_changed() {
        let mut harness = Harness::spawned();
        let player = harness.player;

        assert!(!change_map_area(&mut harness.world, player, 404, true));

        assert!(harness.world.get::<MapAreas>(player).is_none());
        assert!(harness.world.resource_mut::<Outbox>().take().is_empty());
    }

    #[test]
    fn unhiding_a_list_of_points_sends_one_notify() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let listed = [WAYPOINT, PointId(404)];

        set_points_hidden(
            &mut harness.world,
            player,
            TEYVAT,
            &listed,
            PointVisibility::Shown,
        );

        let progress = harness.world.get::<SceneProgress>(player).unwrap();
        assert_eq!(progress.0[&TEYVAT].unhidden, BTreeSet::from(listed));
        let unhidden = ScenePointUnlockNotify {
            scene_id: TEYVAT.0,
            unhide_point_list: vec![WAYPOINT.0, 404],
            ..ScenePointUnlockNotify::default()
        };

        let world = Recipient::World { except: None };
        assert_eq!(point_notifies(&mut harness), [(world, unhidden)]);
    }

    fn scene_events(harness: &mut Harness) -> Vec<PlayerEventKind> {
        harness.settle();
        harness
            .events()
            .into_iter()
            .filter(|kind| {
                matches!(
                    kind,
                    PlayerEventKind::SceneLocked { .. }
                        | PlayerEventKind::SceneUnlocked { .. }
                        | PlayerEventKind::ForceChanged { .. }
                )
            })
            .collect()
    }

    #[test]
    fn lock_scene_emits_scene_locked() {
        let mut harness = Harness::spawned();
        let player = harness.player;

        assert!(unlock_scene(&mut harness.world, player, OTHER_WORLD));
        assert!(unlock_scene(&mut harness.world, player, OTHER_WORLD));
        assert!(lock_scene(&mut harness.world, player, OTHER_WORLD));

        let expected = [
            PlayerEventKind::SceneUnlocked { scene_id: OTHER_WORLD },
            PlayerEventKind::SceneLocked { scene_id: OTHER_WORLD },
        ];
        assert_eq!(scene_events(&mut harness), expected);
        let progress = harness.world.get::<SceneProgress>(player).unwrap();
        assert!(!progress.0[&OTHER_WORLD].unlocked);
    }

    #[test]
    fn the_main_world_scene_cannot_be_locked() {
        let mut harness = Harness::spawned();
        let player = harness.player;

        let main = lock_scene(&mut harness.world, player, TEYVAT);
        let dungeon = unlock_scene(&mut harness.world, player, DUNGEON);
        let unknown = lock_scene(&mut harness.world, player, SceneId(9));

        assert_eq!((main, dungeon, unknown), (false, false, false));
        assert!(scene_events(&mut harness).is_empty());
    }

    #[test]
    fn set_force_twice_with_one_state_emits_once() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let (world, unlocked) = (&mut harness.world, ForceState::Unlocked);

        set_forces(world, player, TEYVAT, &[4, 5], unlocked);
        set_forces(world, player, TEYVAT, &[5], unlocked);
        set_forces(world, player, TEYVAT, &[4, 6], ForceState::Locked);

        let changed =
            |force_id, state| PlayerEventKind::ForceChanged { scene_id: TEYVAT, force_id, state };
        let expected = [
            changed(4, unlocked),
            changed(5, unlocked),
            changed(4, ForceState::Locked),
        ];
        assert_eq!(scene_events(&mut harness), expected);
        let progress = harness.world.get::<SceneProgress>(player).unwrap();
        assert_eq!(progress.0[&TEYVAT].forces, BTreeSet::from([5]));
    }

    #[test]
    fn open_all_opens_every_row_with_one_notify() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        change_map_area(&mut harness.world, player, MIST_OPEN_AREA, false);
        harness.sent();

        let opened = open_all(&mut harness.world, player);
        let again = open_all(&mut harness.world, player);

        assert_eq!((opened, again), (2, 0));
        let notifies: Vec<MapAreaChangeNotify> = harness
            .sent()
            .into_iter()
            .filter_map(|packet| MapAreaChangeNotify::try_from(packet).ok())
            .collect();
        assert_eq!(notifies.len(), 1);
        let ids: Vec<u32> = notifies[0]
            .map_area_info_list
            .iter()
            .filter(|info| info.is_open)
            .map(|info| info.map_area_id)
            .collect();
        assert_eq!(ids, [MIST_OPEN_AREA, CLOSED_AREA]);
        let data = harness.world.resource::<GameData>().0.clone();
        let areas = map_areas(&data.scene().map_areas, harness.world.get(player));
        assert!(areas.iter().all(|info| info.is_open));
    }
}
