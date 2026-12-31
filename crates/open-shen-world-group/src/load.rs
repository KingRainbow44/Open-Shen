use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use bevy_ecs::query::QueryState;
use open_shen_ecs::persist::{needs_save, restore_into, snapshot};
use open_shen_ecs::prelude::*;
use open_shen_lua::{
    BlockGroupEntry, ChunkKey, GroupScript, ScriptEvent, group_script_in_call, load_group_chunk,
    load_group_chunk_at,
};
use open_shen_proto::game::{GroupSuiteNotify, GroupUnloadNotify};
use open_shen_protobuf::Message;
use open_shen_resources::{ActivityCondRow, NewActivityActionType};
use open_shen_types::{BlockId, ConfigId, GroupId, SceneId, TimeZone, Uid, UnixMillis, Vec2, Vec3};
use open_shen_world_scene::aoi::{
    LoadAnchor, PlayerView, ViewState, VisionLevel, holds_group_vision_type,
};
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::events::SceneEnterDone;
use open_shen_world_scene::kind::SceneKind;
use open_shen_world_scene::scene::{SceneRoot, players_in_scene, scene_entity};
use open_shen_world_scene::weather::{self, ClimateType};
use open_shen_world_scene::world::time::game_minutes;
use open_shen_world_scene::world::{WorldMode, WorldState};
use tracing::{debug, error, warn};

use crate::api::replaced_groups;
use crate::consts::EventType;
use crate::error::GroupError;
use crate::event::trigger::TriggerTable;
use crate::event::{GroupEvent, GroupTarget, GroupsReplaced, dispatch, raise, raise_now};
use crate::group::dynamic::{DynamicGroups, PatternPlace, PatternScripts};
use crate::group::home::{HomeGroups, is_home_scene, overridden, reload_home};
use crate::group::variable::{TempValues, Variables, reset_variables};
use crate::group::{
    Group, GroupIndex, GroupKey, GroupLife, GroupMembers, GroupOrigin, GroupViewers, Handling,
    MemberKind, PatternGroupIndex, finish_exits,
};
use crate::persist::{
    BlockStore, DeadGroups, GROUP_STATE, GroupSeeds, InstanceSeeds, SavedMonsters, member_key,
    respawn_saved_monsters,
};
use crate::proto::GroupStateCompBin;
use crate::records::{GroupRecords, recover_oneoff_loot, replaceable};
use crate::scripts::timer::{cancel_group_timers, has_group_timer};
use crate::scripts::vm::{RunningLua, ScriptVm, lua_running, with_vm};
use crate::scripts::{GroupLoadMesh, SceneGroups, SceneScripts};
use crate::spawn::{RemoveMode, remove_member, warn_without_builders};
use crate::suite::{
    ChestRecords, SuiteState, create, refresh_suite_index, restore_extra, suite_script,
};
use crate::tide::MonsterTides;
use crate::tide::pool::PoolMonsterTides;
use crate::world_boss::reload_interval;

/// The codes of `load_strategy`, as block scripts write it.
const GROUP_LOAD_SINGLE: u32 = 1;
const GROUP_LOAD_MULTI: u32 = 2;

const HOURS_PER_DAY: u64 = 24;
const MINUTES_PER_HOUR: u64 = 60;

const ACTIVITY_GROUP_BASE: u32 = 300_000_000;
const ACTIVITY_GROUP_SLOTS: u32 = 1000;

/// A guess: the init suite of a group lives in the Lua we lack.
const UNLISTED_NPC_SUITE: u32 = 1;

/// `[game.groups]`.
#[derive(Resource, Clone, Copy, Debug)]
pub struct GroupLoadConfig {
    pub unload_delay: Duration,
    pub max_unloads_per_pass: u32,
    pub pass_every: Duration,
    /// Stands in for a vision level name `VisionLevel` lacks.
    ///
    /// No 7.2 row names one.
    pub half_remote_level: VisionLevel,
    /// Off by default (human): their init suite is a guess, never seen notified on official.
    pub unlisted_npc_born: bool,
}

impl Default for GroupLoadConfig {
    fn default() -> Self {
        Self {
            unload_delay: Duration::from_secs(10),
            max_unloads_per_pass: 50,
            pass_every: Duration::from_secs(1),
            half_remote_level: VisionLevel::Normal,
            unlisted_npc_born: false,
        }
    }
}

/// Load steps another crate joins, each called with the group root.
#[derive(Resource, Default)]
pub struct GroupLoadHooks {
    /// After the save restore, before the suite pick.
    pub restored: Vec<fn(&mut World, Entity)>,
    /// After the suites spawn, before `GROUP_LOAD`: the saved gadgets.
    pub created: Vec<fn(&mut World, Entity)>,
    /// Last step of a clean: a load changing the saved suite, a flow load, a refresh.
    pub cleaned: Vec<fn(&mut World, Entity)>,
    /// The unload holds other crates own: true keeps a group out of range loaded.
    pub unload_holds: Vec<fn(&World, Entity) -> bool>,
}

/// The zone daily and weekly refresh policies count days in.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct RefreshZone {
    pub timezone: TimeZone,
}

/// World spawns groups by scene, inserted only with `[game.world] world_spawns` on.
#[derive(Resource, Clone, Default)]
pub struct OverlayGroups(pub Arc<HashMap<SceneId, OverlayScene>>);

pub struct OverlayScene {
    pub groups: HashMap<GroupId, OverlayGroup>,
    pub load_mesh: GroupLoadMesh,
}

/// A script-less group: its script is built from the spawns, never loaded on the `Vm`.
pub struct OverlayGroup {
    pub block: BlockId,
    pub entry: BlockGroupEntry,
    pub script: Arc<GroupScript>,
}

/// The last reload position and the reload-needed flag, per scene entity.
#[derive(Resource, Debug, Default)]
pub struct GroupReload(pub(crate) HashMap<Entity, SceneReload>);

#[derive(Debug, Default)]
pub struct SceneReload {
    pub last_pos: BTreeMap<Uid, Vec2>,
    pub requested: bool,
    pub wanted: BTreeSet<GroupId>,
    pub replaced: BTreeSet<GroupId>,
    pub unload_at: BTreeMap<GroupId, UnixMillis>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnloadReason {
    OutOfRange,
    Replaced,
    Unregistered,
    Dead,
    /// A home scene's whole set reloading.
    Reloaded,
    /// A GM unload.
    Gm,
}

#[derive(Debug)]
pub(crate) struct FinishUnload(pub Entity);

impl Event for FinishUnload {}

/// Unloaded inside a Lua call: will-unload runs when the unload finishes, whoever finishes it.
#[derive(Component, Debug)]
pub(crate) struct WillUnloadPending;

/// Marked unregister cleared: its unload clears the save instead of storing it.
#[derive(Component, Debug)]
pub(crate) struct UnregisterCleared;

/// On a scene that starts over: its groups load at the next arrival, whose team they may act on.
#[derive(Component, Debug)]
pub struct AwaitsArrival;

/// Private: a reload asked for while a Lua call ran.
#[derive(Debug)]
pub(crate) struct ReloadScene(pub Entity);

impl Event for ReloadScene {}

type MovedAnchor = (&'static PlayerUid, &'static LoadAnchor);

/// Loads the groups around the anchors, as a tick system in `Phase::World` after `update_sight`.
pub fn load_around_anchors(
    world: &mut World,
    moved: &mut QueryState<MovedAnchor, Changed<LoadAnchor>>,
) {
    let mut reload: BTreeSet<Entity> = drop_departed_anchors(world);
    let moved: Vec<(Uid, LoadAnchor)> = moved
        .iter(world)
        .map(|(uid, anchor)| (uid.0, *anchor))
        .collect();
    for (uid, anchor) in moved {
        let Some(groups) = scene_groups(world, anchor.scene) else {
            continue;
        };

        let pos = Vec2::new(anchor.pos.x, anchor.pos.z);
        let mut reloads = world.resource_mut::<GroupReload>();
        let record = reloads.0.entry(anchor.scene).or_default();
        if !record.last_pos.contains_key(&uid) && !groups.missing_blocks.is_empty() {
            let blocks: Vec<String> = groups
                .missing_blocks
                .iter()
                .map(ToString::to_string)
                .collect();
            warn!(
                "player {uid} entered scene {}, whose blocks {} have no script in the pack",
                groups.scene.scene,
                blocks.join(", ")
            );
        }

        let moved_cell = record
            .last_pos
            .get(&uid)
            .is_none_or(|last| groups.load_mesh.coordinate_changed(*last, pos));
        if moved_cell || record.requested {
            record.last_pos.insert(uid, pos);
            reload.insert(anchor.scene);
        }
    }

    for scene in reload {
        reload_scene(world, scene);
    }
}

/// Players whose anchor left a scene drop out of its reload record.
fn drop_departed_anchors(world: &mut World) -> BTreeSet<Entity> {
    let anchors: HashMap<Uid, Entity> = {
        let mut query = world.query::<(&PlayerUid, &LoadAnchor)>();
        query
            .iter(world)
            .map(|(uid, anchor)| (uid.0, anchor.scene))
            .collect()
    };

    let mut changed = BTreeSet::new();
    for (scene, record) in &mut world.resource_mut::<GroupReload>().0 {
        let before = record.last_pos.len();
        record
            .last_pos
            .retain(|uid, _| anchors.get(uid) == Some(scene));
        if record.last_pos.len() != before {
            changed.insert(*scene);
        }
    }

    changed
}

/// A change reruns replacement for the group's scene.
pub fn set_group_replaceable(world: &mut World, group: Entity, value: bool) {
    let Some(mut records) = world.get_mut::<GroupRecords>(group) else {
        return;
    };

    if records.is_replaceable == value {
        return;
    }

    records.is_replaceable = value;
    if let Some(scene) = world.get::<Group>(group).map(|held| held.key.scene) {
        reload_scene(world, scene);
    }
}

/// The loaded flag, else the saved one, else the block entry.
pub(crate) fn is_group_replaceable(
    world: &World,
    scene: Entity,
    groups: &SceneGroups,
    id: GroupId,
) -> bool {
    if let Some(group) = world
        .resource::<GroupIndex>()
        .get(GroupKey { scene, group: id })
    {
        return world
            .get::<GroupRecords>(group)
            .is_some_and(|records| records.is_replaceable);
    }
    let saved = saved_envelope(world, scene, groups, id)
        .components
        .get(GROUP_STATE.tag)
        .and_then(|blob| GroupStateCompBin::decode(&blob.data).ok())
        .map(|bin| (bin.is_replaceable, bin.replaceable_version));
    let entry = groups
        .entries
        .get(&id)
        .and_then(|(_, entry)| entry.replaceable);

    replaceable(entry, saved).0
}

/// The loaded group's, else its saved bin's, else 0.
pub fn last_refresh(world: &World, scene_id: SceneId, id: GroupId) -> UnixMillis {
    if let Some(group) = loaded_group(world, scene_id, id) {
        let records = world.get::<GroupRecords>(group);
        return records.map_or(UnixMillis(0), |records| records.last_refresh);
    }

    let bin = saved_state(world, scene_id, id);

    UnixMillis(bin.map_or(0, |bin| bin.last_refresh_ms))
}

/// The loaded group's records, else its saved bin's.
pub fn is_monster_dead(world: &World, scene_id: SceneId, id: GroupId, config: ConfigId) -> bool {
    let key = (MemberKind::Monster, config);
    if let Some(group) = loaded_group(world, scene_id, id) {
        return world.get::<GroupRecords>(group).is_some_and(|records| {
            records.dead.contains(&key) || records.oneoff_dead.contains_key(&key)
        });
    }

    let Some(bin) = saved_state(world, scene_id, id) else {
        return false;
    };

    let oneoffs = bin
        .oneoff_dead
        .iter()
        .filter_map(|record| record.member.as_ref());

    bin.dead
        .iter()
        .chain(oneoffs)
        .any(|member| member_key(member) == Some(key))
}

fn loaded_group(world: &World, scene_id: SceneId, id: GroupId) -> Option<Entity> {
    let scene = scene_entity(world, scene_id)?;
    world
        .resource::<GroupIndex>()
        .get(GroupKey { scene, group: id })
}

/// A scene not spawned holds no seeds, so only the block store can have its group.
fn saved_state(world: &World, scene_id: SceneId, id: GroupId) -> Option<GroupStateCompBin> {
    let groups = world.get_resource::<SceneScripts>()?.0.get(&scene_id)?;
    let saved = match scene_entity(world, scene_id) {
        Some(scene) => saved_envelope(world, scene, groups, id),
        None => stored_envelope(world, groups, id),
    };

    let state = saved.components.get(GROUP_STATE.tag)?;

    GroupStateCompBin::decode(&state.data).ok()
}

/// Deferred to a signal while a Lua call runs.
pub(crate) fn reload_scene(world: &mut World, scene: Entity) {
    if lua_running(world) {
        emit(world, ReloadScene(scene));
        return;
    }
    reload_now(world, scene);
}

/// Joined hook: loads the groups that waited for this arrival, at the next tick.
pub(crate) fn on_joined(world: &mut World, player: Entity) {
    let Some(scene) = world.get::<ScenePresence>(player).map(|at| at.scene) else {
        return;
    };
    if world.entity_mut(scene).take::<AwaitsArrival>().is_none() {
        return;
    }

    let mut reloads = world.resource_mut::<GroupReload>();
    reloads.0.entry(scene).or_default().requested = true;
    if let Some(mut anchor) = world.get_mut::<LoadAnchor>(player) {
        anchor.set_changed();
    }
}

/// A home scene loads its set instead.
fn reload_now(world: &mut World, scene: Entity) {
    if world.get::<AwaitsArrival>(scene).is_some() {
        return;
    }

    if is_home_scene(world, scene) {
        reload_home(world, scene);
        return;
    }

    let Some(groups) = scene_groups(world, scene) else {
        return;
    };

    let candidates = reload_candidates(world, scene, &groups);
    let loaded: BTreeSet<GroupId> = world
        .resource::<GroupIndex>()
        .of_scene(scene)
        .into_iter()
        .map(|(id, _)| id)
        .collect();
    let replaced = replaced_in_scene(world, scene, &groups, &loaded);
    let in_dungeon = world
        .get::<SceneRoot>(scene)
        .is_some_and(|root| root.kind == SceneKind::Dungeon);
    if !in_dungeon {
        unload_replaced(world, scene, groups.scene.scene, &replaced);
    }

    let wanted: BTreeSet<GroupId> = candidates
        .into_iter()
        .filter(|id| is_valid(world, &groups, *id) && !replaced.contains_key(id))
        .collect();
    if let Some(record) = world.resource_mut::<GroupReload>().0.get_mut(&scene) {
        record.wanted = wanted.clone();
        record.replaced = replaced.into_keys().collect();
    }

    for id in wanted.difference(&loaded) {
        let origin = match groups.entries.get(id) {
            Some((_, entry)) if entry.dynamic_load => GroupOrigin::Dynamic,
            Some(_) => GroupOrigin::Block,
            None => GroupOrigin::Overlay,
        };
        if let Err(error) = load_group(world, scene, *id, origin) {
            debug!("group {id} not loaded: {error}");
        }
    }
}

/// Clears the scene's reload request, then lists the groups whose load mesh covers a player.
fn reload_candidates(world: &mut World, scene: Entity, groups: &SceneGroups) -> BTreeSet<GroupId> {
    let positions: Vec<Vec2> = {
        let mut reloads = world.resource_mut::<GroupReload>();
        let record = reloads.0.entry(scene).or_default();
        record.requested = false;

        record.last_pos.values().copied().collect()
    };

    let overlays = world.get_resource::<OverlayGroups>().cloned();
    let overlay = overlays
        .as_ref()
        .and_then(|overlays| overlays.0.get(&groups.scene.scene));
    let mut candidates = BTreeSet::new();
    for pos in positions {
        candidates.extend(groups.load_mesh.groups_at(pos));
        if let Some(overlay) = overlay {
            candidates.extend(overlay.load_mesh.groups_at(pos));
        }
    }

    candidates
}

pub(crate) fn on_reload_scene(world: &mut World, reload: &ReloadScene) {
    if let Some(record) = world.resource_mut::<GroupReload>().0.get_mut(&reload.0) {
        record.requested = true;
    }
    reload_now(world, reload.0);
}

/// A `dynamic_load` group skips the later rules.
pub(crate) fn is_valid(world: &World, groups: &SceneGroups, id: GroupId) -> bool {
    let Some((_, entry)) = block_entry(world, groups, id) else {
        return false;
    };

    let scene_id = groups.scene.scene;
    let Some(owner) = scene_owner(world, scene_id) else {
        return false;
    };

    if is_dead(world, scene_id, id) {
        return false;
    }

    if !load_strategy_allows(world, entry.load_strategy) {
        return false;
    }

    if entry.dynamic_load {
        return world.resource::<DynamicGroups>().holds(scene_id, id)
            || is_delay_unregistered(world, scene_id, id);
    }

    if !entry.life_cycle.is_empty() {
        let hour = game_minutes(world) / MINUTES_PER_HOUR % HOURS_PER_DAY;
        let alive = entry
            .life_cycle
            .iter()
            .any(|(from, to)| (u64::from(*from)..u64::from(*to)).contains(&hour));
        if !alive {
            return false;
        }
    }

    if !entry.weathers.is_empty() {
        let climate = climate_at(world, groups, entry.pos);
        let holds = entry.weathers.contains(&climate.0);
        let verdict = if holds { "passes" } else { "held back" };

        debug!(
            "group {id} weathers {:?} at climate {}: {verdict}",
            entry.weathers, climate.0
        );
        if !holds {
            return false;
        }
    }

    if entry.is_load_by_vision_type
        && !vision_type_held(world, scene_id, entry.vision_type.unwrap_or_default())
    {
        return false;
    }

    !forbidden_by_activity(world, owner, id)
}

/// A held (disconnected) owner still exists, a departed one not.
fn scene_owner(world: &World, scene_id: SceneId) -> Option<Entity> {
    let root = world.get::<SceneRoot>(scene_entity(world, scene_id)?)?;
    world.resource::<PlayerIndex>().get(root.owner)
}

/// The `FORBID_GROUP` entries of the cond table, and the pack's activity ids.
///
/// Without the resource, no group is forbidden.
#[derive(Resource, Clone)]
pub struct ActivityGroupGate {
    pub forbidding: HashMap<GroupId, Vec<u32>>,
    /// Whether the player holds the cond over every activity.
    pub cond_met: fn(&World, Entity, u32) -> bool,
    /// The pack's activity ids.
    pub activities: HashSet<u32>,
    pub activity_open: fn(&World, Entity, u32) -> bool,
}

/// Lists the groups a meet exec's `FORBID_GROUP` names, with those conds.
pub fn forbidding_conds<'a>(
    rows: impl IntoIterator<Item = &'a ActivityCondRow>,
) -> HashMap<GroupId, Vec<u32>> {
    let mut forbidding: HashMap<GroupId, Vec<u32>> = HashMap::new();
    for row in rows {
        // One check set spans both kinds: a later mention is a config error.
        let mut named = BTreeSet::new();
        for exec in &row.meet_exec {
            let kind = exec.exec_type.known();
            if !matches!(
                kind,
                Some(NewActivityActionType::ForbidGroup | NewActivityActionType::ActiveGroup)
            ) {
                continue;
            }

            for param in &exec.param {
                let Ok(group) = param.parse() else {
                    warn!("activity cond {}: unreadable group {param}", row.cond_id);
                    continue;
                };

                if !named.insert(group) {
                    warn!("activity cond {}: group {group} named twice", row.cond_id);
                    continue;
                }

                if kind == Some(NewActivityActionType::ForbidGroup) {
                    forbidding
                        .entry(GroupId(group))
                        .or_default()
                        .push(row.cond_id);
                }
            }
        }
    }

    forbidding
}

/// The cond table's read for the scene owner.
fn forbidden_by_activity(world: &World, owner: Entity, id: GroupId) -> bool {
    let Some(gate) = world.get_resource::<ActivityGroupGate>() else {
        return false;
    };

    if let Some(activity) = activity_of(id, &gate.activities)
        && !(gate.activity_open)(world, owner, activity)
    {
        return true;
    }

    let Some(conds) = gate.forbidding.get(&id) else {
        return false;
    };

    conds
        .iter()
        .any(|cond| (gate.cond_met)(world, owner, *cond))
}

/// Activity groups are numbered 3, the activity id in five digits, then three: 302001004.
fn activity_of(group: GroupId, activities: &HashSet<u32>) -> Option<u32> {
    let activity = group.0.checked_sub(ACTIVITY_GROUP_BASE)? / ACTIVITY_GROUP_SLOTS;

    activities.contains(&activity).then_some(activity)
}

/// Whether a player of the scene holds the vision type.
///
/// 0 needs a player.
fn vision_type_held(world: &World, scene_id: SceneId, vision_type: u32) -> bool {
    let Some(scene) = scene_entity(world, scene_id) else {
        return false;
    };
    let index = world.resource::<PlayerIndex>();

    players_in_scene(world, scene)
        .into_iter()
        .filter_map(|uid| index.get(uid))
        .any(|player| vision_type == 0 || holds_group_vision_type(world, player, vision_type))
}

/// Whether the group is unregistered but left loaded until it goes out of range.
fn is_delay_unregistered(world: &World, scene_id: SceneId, id: GroupId) -> bool {
    let Some(scene) = scene_entity(world, scene_id) else {
        return false;
    };

    world
        .resource::<GroupIndex>()
        .get(GroupKey { scene, group: id })
        .filter(|group| world.get::<UnregisterCleared>(*group).is_some())
        .and_then(|group| world.get::<Group>(group))
        .is_some_and(|held| held.life == GroupLife::Active)
}

/// The climate in the group's Normal cell.
///
/// Off the mesh is no climate.
fn climate_at(world: &World, groups: &SceneGroups, pos: Vec3) -> ClimateType {
    let Some(cell) = groups.load_mesh.normal_cell(Vec2::new(pos.x, pos.z)) else {
        return ClimateType::NONE;
    };

    let tables = world.resource::<GameData>().0.scene();
    let areas = weather::scene_weather_areas(world, groups.scene.scene);
    let forced = world.get_resource::<weather::ForcedClimates>();

    weather::climate_at(tables, groups.scene.scene, pos, cell, &areas, forced)
}

/// The scene script's Normal mesh cell, none off it.
pub(crate) fn weather_cell(world: &World, scene: SceneId, pos: Vec2) -> Option<weather::MeshCell> {
    let scripts = world.get_resource::<SceneScripts>()?;
    scripts.0.get(&scene)?.load_mesh.normal_cell(pos)
}

/// Whether the load strategy allows the group.
///
/// Single groups stay out of co-op, multi groups out of solo.
pub(crate) fn load_strategy_allows(world: &World, strategy: Option<u32>) -> bool {
    match world.resource::<WorldState>().mode {
        WorldMode::Single => strategy != Some(GROUP_LOAD_MULTI),
        WorldMode::Multi => strategy != Some(GROUP_LOAD_SINGLE),
    }
}

/// In the owner's dead-group set.
///
/// The scene need not be spawned.
pub fn is_dead(world: &World, scene_id: SceneId, id: GroupId) -> bool {
    let owner = world.resource::<WorldOwner>().uid;
    world
        .resource::<PlayerIndex>()
        .get(owner)
        .and_then(|player| world.get::<DeadGroups>(player))
        .is_some_and(|dead| dead.contains(scene_id, id))
}

/// Lists each replaced group with its lowest active replacer.
pub(crate) fn replaced_in_scene(
    world: &World,
    scene: Entity,
    groups: &SceneGroups,
    loaded: &BTreeSet<GroupId>,
) -> BTreeMap<GroupId, GroupId> {
    let scene_id = groups.scene.scene;
    let mut nodes: BTreeSet<GroupId> = world
        .resource::<DynamicGroups>()
        .in_scene(scene_id)
        .collect();
    nodes.extend(
        loaded
            .iter()
            .filter(|id| is_delay_unregistered(world, scene_id, **id)),
    );
    let nodes: Vec<GroupId> = nodes.into_iter().collect();

    let overridden = replaced_groups(world, scene, groups, &nodes);
    let mut replaced = BTreeMap::new();
    for new in nodes.iter().filter(|node| !overridden.contains(node)) {
        for old in groups.replaces.get(new).into_iter().flatten() {
            if is_group_replaceable(world, scene, groups, *old) {
                replaced.entry(*old).or_insert(*new);
            }
        }
    }

    replaced
}

/// Forces the unload of every loaded replaced group.
fn unload_replaced(
    world: &mut World,
    scene: Entity,
    scene_id: SceneId,
    replaced: &BTreeMap<GroupId, GroupId>,
) {
    let mut by_new: BTreeMap<GroupId, Vec<GroupId>> = BTreeMap::new();
    for (old, new) in replaced {
        let Some(group) = world
            .resource::<GroupIndex>()
            .get(GroupKey { scene, group: *old })
        else {
            continue;
        };
        if unload_group(world, group, UnloadReason::Replaced) {
            by_new.entry(*new).or_default().push(*old);
        }
    }

    for (new, old) in by_new {
        emit(world, GroupsReplaced { scene_id, new, old });
    }
}

/// A scripted group's block and entry, else the world spawns overlay's.
pub(crate) fn block_entry<'a>(
    world: &'a World,
    groups: &'a SceneGroups,
    id: GroupId,
) -> Option<(BlockId, &'a BlockGroupEntry)> {
    if let Some((block, entry)) = groups.entries.get(&id) {
        return Some((*block, entry));
    }

    let overlay = overlay_group(world, groups.scene.scene, id)?;

    Some((overlay.block, &overlay.entry))
}

fn overlay_group(world: &World, scene: SceneId, id: GroupId) -> Option<&OverlayGroup> {
    world
        .get_resource::<OverlayGroups>()?
        .0
        .get(&scene)?
        .groups
        .get(&id)
}

pub(crate) fn scene_groups(world: &World, scene: Entity) -> Option<Arc<SceneGroups>> {
    let scene_id = world.get::<SceneRoot>(scene)?.id;
    world
        .get_resource::<SceneScripts>()?
        .0
        .get(&scene_id)
        .cloned()
}

/// Loads a group in order: spawn, restore, suite, variables, create, `GROUP_LOAD`.
pub fn load_group(
    world: &mut World,
    scene: Entity,
    group_id: GroupId,
    origin: GroupOrigin,
) -> Result<Entity, GroupError> {
    load_raising(world, scene, group_id, origin, raise)
}

/// Starts the group it loads, so `GROUP_LOAD` runs before it returns.
pub(crate) fn load_group_now(
    world: &mut World,
    scene: Entity,
    group_id: GroupId,
    origin: GroupOrigin,
) -> Result<Entity, GroupError> {
    load_raising(world, scene, group_id, origin, raise_now)
}

fn load_raising(
    world: &mut World,
    scene: Entity,
    group_id: GroupId,
    origin: GroupOrigin,
    raise_load: fn(&mut World, GroupEvent),
) -> Result<Entity, GroupError> {
    let key = GroupKey { scene, group: group_id };
    if let Some(loaded) = already_loaded(world, key, origin) {
        return Ok(loaded);
    }

    let source = group_source(world, key, origin)?;
    let script = source.script.clone();
    let group = spawn_restored(world, key, source, origin)?;
    let expired = create_suites(world, group, &script);

    let loaded = ScriptEvent {
        param1: i64::from(expired),
        ..ScriptEvent::default()
    };

    raise_load(
        world,
        GroupEvent::new(EventType::GroupLoad, GroupTarget::Group(group), loaded),
    );
    notify_suite(world, group);

    Ok(group)
}

/// The group's entity when it is already loaded, in the pattern index for a pattern group.
fn already_loaded(world: &World, key: GroupKey, origin: GroupOrigin) -> Option<Entity> {
    match origin {
        GroupOrigin::Pattern { .. } => world.resource::<PatternGroupIndex>().get(key),
        _ => world.resource::<GroupIndex>().get(key),
    }
}

/// Where a group comes from in its scene.
struct GroupSource {
    groups: Arc<SceneGroups>,
    scene_id: SceneId,
    scene_kind: SceneKind,
    block: BlockId,
    entry: BlockGroupEntry,
    script: Arc<GroupScript>,
    deferred: bool,
}

/// Finds the group's block, entry and script, with a home overlay applied.
fn group_source(
    world: &mut World,
    key: GroupKey,
    origin: GroupOrigin,
) -> Result<GroupSource, GroupError> {
    let (scene, group_id) = (key.scene, key.group);
    let groups = scene_groups(world, scene).ok_or(GroupError::NotAGroup(scene))?;
    let scene_id = groups.scene.scene;
    let scene_kind = world
        .get::<SceneRoot>(scene)
        .ok_or(GroupError::NotAGroup(scene))?
        .kind;
    let (block, entry, script, deferred) = match origin {
        GroupOrigin::Pattern { pattern_id, .. } => pattern_source(world, pattern_id, group_id)?,
        _ => block_source(world, &groups, group_id)?,
    };

    let script = match world
        .get::<HomeGroups>(scene)
        .and_then(|groups| groups.0.get(&group_id))
    {
        Some(over) => Arc::new(overridden(&script, entry.pos, over)),
        None => script,
    };

    Ok(GroupSource {
        groups,
        scene_id,
        scene_kind,
        block,
        entry,
        script,
        deferred,
    })
}

/// Spawns the group entity and restores its save, then runs the `restored` hooks.
///
/// A save that does not restore despawns the group again.
fn spawn_restored(
    world: &mut World,
    key: GroupKey,
    source: GroupSource,
    origin: GroupOrigin,
) -> Result<Entity, GroupError> {
    let (scene, group_id) = (key.scene, key.group);
    let GroupSource {
        groups,
        scene_id,
        scene_kind,
        block,
        entry,
        script,
        deferred,
    } = source;
    let entry_replaceable = entry.replaceable;
    warn_without_builders(world);
    let group_state = Group {
        key,
        scene_id,
        scene_kind,
        block,
        script: script.clone(),
        entry,
        life: GroupLife::Active,
        handling: Handling::Running,
        origin,
    };

    let group = spawn_group(world, group_state);
    if deferred {
        emit(world, LoadChunk(group));
    }

    // A pattern group is never saved, and its id may equal a block group's.
    let envelope = if origin.is_pattern() {
        SaveEnvelope::default()
    } else {
        saved_envelope(world, scene, &groups, group_id)
    };

    let registry = world.resource::<RegistryRef>().0.clone();
    if let Err(error) = restore_into(
        world,
        registry.persist(),
        group,
        PersistScope::Group,
        &envelope,
    ) {
        error!("group {group_id}: save not restored, group not loaded: {error}");
        world.despawn(group);

        return Err(error.into());
    }

    // Before the hooks, or a due gather point stays dead under a stale one-off record.
    let version = entry_version(world, group);
    let saved = envelope.components.contains_key(GROUP_STATE.tag);
    let registered_revise = match world.get_resource::<PatternPlace>() {
        Some(place) if origin.is_pattern() => place.revise_level,
        _ => world
            .resource::<DynamicGroups>()
            .revise_level(scene_id, group_id),
    };

    if let Some(mut records) = world.get_mut::<GroupRecords>(group) {
        records.expire_oneoff(version);
        records.forget_boss_chests(&script);
        let kept = saved.then_some((records.is_replaceable, records.replaceable_version));
        (records.is_replaceable, records.replaceable_version) =
            replaceable(entry_replaceable, kept);
        if !saved {
            records.revise_level = registered_revise;
        }
    }

    recover_oneoff_loot(world, group);
    let restored = world.resource::<GroupLoadHooks>().restored.clone();
    for hook in restored {
        hook(world, group);
    }

    Ok(group)
}

/// Picks the load suite and creates the main and extra suites, then runs the `created` hooks.
///
/// Answers the flag of `pick_load_suite`, `GROUP_LOAD`'s param1.
fn create_suites(world: &mut World, group: Entity, script: &GroupScript) -> bool {
    let expired = pick_load_suite(world, group);
    if let Some(mut variables) = world.get_mut::<Variables>(group) {
        variables.fill_defaults(script);
    }

    let state = world.get::<SuiteState>(group).cloned().unwrap_or_default();
    create(world, group, state.main);
    for extra in &state.extra {
        restore_extra(world, group, *extra);
    }

    respawn_saved_monsters(world, group);
    let created = world.resource::<GroupLoadHooks>().created.clone();
    for hook in created {
        hook(world, group);
    }

    expired
}

/// The group entity with every component the load hooks and handlers expect.
fn spawn_group(world: &mut World, group: Group) -> Entity {
    world
        .spawn((
            group,
            SuiteState::default(),
            TriggerTable::default(),
            Variables::default(),
            GroupRecords::default(),
            GroupMembers::default(),
            GroupViewers::default(),
            MonsterTides::default(),
            PoolMonsterTides::default(),
            TempValues::default(),
        ))
        .id()
}

/// A block or overlay group's entry and script.
///
/// True when the `Vm` adopts the chunk after a call.
fn block_source(
    world: &mut World,
    groups: &SceneGroups,
    group_id: GroupId,
) -> Result<(BlockId, BlockGroupEntry, Arc<GroupScript>, bool), GroupError> {
    let scene_id = groups.scene.scene;
    let (block, entry) = block_entry(world, groups, group_id)
        .map(|(block, entry)| (block, entry.clone()))
        .ok_or(GroupError::NoScript(group_id, scene_id))?;
    let scripted = groups.entries.contains_key(&group_id);
    let deferred = scripted && lua_running(world);
    let script = match overlay_group(world, scene_id, group_id) {
        Some(overlay) if !scripted => overlay.script.clone(),
        _ if deferred => script_in_call(world, scene_id, group_id)?,
        _ => with_vm(world, |vm| vm.load_group(scene_id, group_id))?
            .map_err(|error| GroupError::Lua(group_id, error))?,
    };

    Ok((block, entry, script, deferred))
}

/// A pattern group's script moved to its place.
///
/// Its chunk runs under the group's own id.
fn pattern_source(
    world: &mut World,
    pattern_id: u32,
    group_id: GroupId,
) -> Result<(BlockId, BlockGroupEntry, Arc<GroupScript>, bool), GroupError> {
    let pattern = world
        .get_resource::<PatternScripts>()
        .and_then(|scripts| scripts.0.get(&pattern_id))
        .ok_or(GroupError::NoPatternScript(pattern_id))?;
    let (path, script) = (pattern.path.clone(), pattern.script.clone());
    let place = world
        .get_resource::<PatternPlace>()
        .copied()
        .unwrap_or_default();
    let entry = BlockGroupEntry {
        id: group_id,
        pos: pattern.entry.pos + place.pos,
        ..pattern.entry.clone()
    };

    let deferred = lua_running(world);
    let chunk = if deferred {
        let RunningLua(lua) = world
            .get_resource::<RunningLua>()
            .ok_or(GroupError::LuaRunning)?;
        load_group_chunk_at(lua, group_id, &path)
    } else {
        with_vm(world, |vm| vm.load_group_at(group_id, &path))?
    };

    chunk.map_err(|error| GroupError::Lua(group_id, error))?;

    Ok((
        BlockId(0),
        entry,
        Arc::new(moved(&script, place.pos)),
        deferred,
    ))
}

/// Moves every member's script position by `by`.
fn moved(script: &GroupScript, by: Vec3) -> GroupScript {
    let mut script = script.clone();
    for monster in &mut script.monsters {
        monster.pos = monster.pos + by;
    }

    for gadget in &mut script.gadgets {
        gadget.pos = gadget.pos + by;
    }

    for region in &mut script.regions {
        region.pos = region.pos + by;
    }

    script
}

/// The chunk a group runs: a pattern group's comes from its pattern script.
pub(crate) fn load_chunk(world: &mut World, group: Entity) -> Result<(), GroupError> {
    let Some(held) = world.get::<Group>(group) else {
        return Ok(());
    };

    let (scene_id, group_id) = (held.scene_id, held.key.group);
    let path = match held.origin {
        GroupOrigin::Pattern { pattern_id, .. } => world
            .get_resource::<PatternScripts>()
            .and_then(|scripts| scripts.0.get(&pattern_id))
            .map(|pattern| pattern.path.to_string()),
        _ => None,
    };

    let path =
        path.unwrap_or_else(|| format!("Scene/{scene_id}/scene{scene_id}_group{group_id}.lua"));

    with_vm(world, |vm| vm.load_group_at(group_id, &path))?
        .map(|_| ())
        .map_err(|error| GroupError::Lua(group_id, error))
}

/// The scene whose blocks list the group.
pub fn block_group_scene(world: &World, group: GroupId) -> Option<SceneId> {
    let scripts = world.get_resource::<SceneScripts>()?;

    scripts
        .0
        .iter()
        .find(|(_, groups)| groups.entries.contains_key(&group))
        .map(|(scene, _)| *scene)
}

/// The script of any scene's block group, by group id alone.
pub fn block_group_script(world: &mut World, group: GroupId) -> Option<Arc<GroupScript>> {
    let scene = block_group_scene(world, group)?;

    group_script(world, scene, group).ok()
}

/// A group's script, not loaded: the cache drops idle ones, so a miss runs the chunk again.
pub fn group_script(
    world: &mut World,
    scene: SceneId,
    group: GroupId,
) -> Result<Arc<GroupScript>, GroupError> {
    let script = match world.get_resource::<RunningLua>() {
        Some(RunningLua(lua)) => group_script_in_call(lua, scene, group),
        None => with_vm(world, |vm| vm.group_script(scene, group))?,
    };

    script.map_err(|error| GroupError::Lua(group, error))
}

/// The chunk loads with the group, so an `ExecuteGroupLua` on it runs in the same call.
fn script_in_call(
    world: &World,
    scene: SceneId,
    group: GroupId,
) -> Result<Arc<GroupScript>, GroupError> {
    let RunningLua(lua) = world
        .get_resource::<RunningLua>()
        .ok_or(GroupError::LuaRunning)?;

    load_group_chunk(lua, scene, group).map_err(|error| GroupError::Lua(group, error))
}

/// Private: the `Vm` takes in the chunk of a group loaded while a Lua call held it.
#[derive(Debug)]
pub(crate) struct LoadChunk(pub Entity);

impl Event for LoadChunk {}

pub(crate) fn on_load_chunk(world: &mut World, load: &LoadChunk) {
    let Some(group_id) = world.get::<Group>(load.0).map(|held| held.key.group) else {
        return;
    };
    if let Err(error) = load_chunk(world, load.0) {
        error!("group {group_id}: chunk not loaded after a find: {error}");
    }
}

fn entry_version(world: &World, group: Entity) -> u32 {
    world
        .get::<Group>(group)
        .and_then(|held| held.entry.replaceable)
        .map_or(0, |replaceable| replaceable.version)
}

/// A stored suite, target or not, stays until its policy expires: `GROUP_LOAD`'s param1.
fn pick_load_suite(world: &mut World, group: Entity) -> bool {
    let Some(held) = world.get::<Group>(group) else {
        return false;
    };

    let script = held.script.clone();
    let mut state = world.get::<SuiteState>(group).cloned().unwrap_or_default();
    let expired = refresh_due(world, group, &script, &state);
    if script.init_config.is_flow() {
        pick_flow_suite(world, group, &script, state, expired);
        return expired;
    }

    let restored = state.main;
    if restored == 0 || expired {
        state.main = pick_refreshed(world, group, &script, &mut state);
    } else if suite_script(&script, restored).is_none() {
        state.main = 0;
    } else {
        return false;
    }

    let changed = state.main != restored;
    if let Some(mut held) = world.get_mut::<SuiteState>(group) {
        *held = state;
    }

    if changed || expired {
        clean_bin(world, group);
    }

    expired
}

/// The last refresh moves to now and `dead` empties.
fn pick_refreshed(
    world: &mut World,
    group: Entity,
    script: &GroupScript,
    state: &mut SuiteState,
) -> u32 {
    let now = world.resource::<WallClock>().now();
    let mut rng = world.resource_mut::<WorldRng>();
    let suite = refresh_suite_index(script, state, 0, &mut rng);
    if let Some(mut records) = world.get_mut::<GroupRecords>(group) {
        records.dead.clear();
        records.last_refresh = now;
    }

    suite
}

/// A stored suite that is missing or `ban_refresh` never expires.
fn refresh_due(world: &World, group: Entity, script: &GroupScript, state: &SuiteState) -> bool {
    let stored = (state.main != 0 && state.target == 0).then(|| suite_script(script, state.main));
    match stored {
        Some(None) => false,
        Some(Some(suite)) if suite.ban_refresh => false,
        _ => refresh_expired(world, group),
    }
}

/// Whether the entry's refresh expired, judged on its `refresh_id`.
///
/// An id without a row never expires. A world boss's group has its own interval.
fn refresh_expired(world: &World, group: Entity) -> bool {
    let Some(held) = world.get::<Group>(group) else {
        return false;
    };

    if let Some(interval) = reload_interval(world, &held.script) {
        let now = world.resource::<WallClock>().now();
        return world
            .get::<GroupRecords>(group)
            .is_none_or(|records| now.saturating_since(records.last_refresh) >= interval);
    }

    let last = world
        .get::<GroupRecords>(group)
        .map_or(UnixMillis(0), |records| records.last_refresh);

    policy_expired(world, held.entry.refresh_id, last)
}

/// Whether the policy of a block entry's `refresh_id` is due again since `last`.
pub(crate) fn policy_expired(world: &World, refresh_id: Option<u32>, last: UnixMillis) -> bool {
    let data = &world.resource::<GameData>().0;
    let Some(policy) = refresh_id.and_then(|id| data.scene().refresh_policies.get(id)) else {
        return false;
    };

    let secs = |at: UnixMillis| i64::try_from(at.0 / 1000).unwrap_or(i64::MAX);
    let now = secs(world.resource::<WallClock>().now());
    let zone = world
        .get_resource::<RefreshZone>()
        .copied()
        .unwrap_or_default();

    policy
        .next_refresh(secs(last), zone.timezone)
        .is_some_and(|next| now >= next)
}

/// A saved suite the disk lacks stays unentered, not replaced.
fn pick_flow_suite(
    world: &mut World,
    group: Entity,
    script: &GroupScript,
    mut state: SuiteState,
    expired: bool,
) {
    if state.main == 0 || expired {
        state.main = pick_refreshed(world, group, script, &mut state);
    } else if !script.suite_disk.contains_key(&state.main) {
        state.main = 0;
    }

    if let Some(mut held) = world.get_mut::<SuiteState>(group) {
        *held = state;
    }

    // Flow saves no gadgets, so the parts must not outlive the disk states.
    let cleaned = world.resource::<GroupLoadHooks>().cleaned.clone();
    for hook in cleaned {
        hook(world, group);
    }
}

/// Cleans the saved bin, where the `GroupLoadHooks::cleaned` hook drops the gadget parts.
fn clean_bin(world: &mut World, group: Entity) {
    reset_variables(world, group);
    world.entity_mut(group).remove::<SavedMonsters>();
    if let Some(mut records) = world.get_mut::<GroupRecords>(group) {
        records.clean_for_refresh(ChestRecords::Clear);
        records.trigger_counts.clear();
    }

    // The trigger map is dropped, so no extra suite's triggers survive the switch.
    if let Some(mut state) = world.get_mut::<SuiteState>(group) {
        state.extra.clear();
    }

    let cleaned = world.resource::<GroupLoadHooks>().cleaned.clone();
    for hook in cleaned {
        hook(world, group);
    }
}

fn saved_envelope(
    world: &World,
    scene: Entity,
    groups: &SceneGroups,
    group_id: GroupId,
) -> SaveEnvelope {
    let seeded = world
        .get::<SceneRoot>(scene)
        .is_some_and(|root| keeps_seeds(root.kind));
    if seeded {
        return world
            .get::<InstanceSeeds>(scene)
            .and_then(|seeds| seeds.0.0.get(&group_id).cloned())
            .unwrap_or_default();
    }

    stored_envelope(world, groups, group_id)
}

fn stored_envelope(world: &World, groups: &SceneGroups, group_id: GroupId) -> SaveEnvelope {
    let Some((block, _)) = block_entry(world, groups, group_id) else {
        return SaveEnvelope::default();
    };

    world
        .resource::<BlockStore>()
        .group(block, group_id)
        .cloned()
        .unwrap_or_default()
}

/// Will-unload runs before anything goes.
///
/// The rest waits for events already queued.
pub fn unload_group(world: &mut World, group: Entity, reason: UnloadReason) -> bool {
    let Some(mut held) = world.get_mut::<Group>(group) else {
        return false;
    };

    if held.life == GroupLife::Unloading {
        return false;
    }

    held.life = GroupLife::Unloading;
    debug!("group {} unloading: {reason:?}", held.key.group);
    if lua_running(world) {
        world.entity_mut(group).insert(WillUnloadPending);
    } else {
        dispatch(world, &will_unload(group));
    }

    cancel_group_timers(world, group);
    emit(world, FinishUnload(group));

    true
}

fn will_unload(group: Entity) -> GroupEvent {
    GroupEvent::new(
        EventType::GroupWillUnload,
        GroupTarget::Group(group),
        ScriptEvent::default(),
    )
}

/// Never inside a Lua call while the group's will-unload is still pending.
pub(crate) fn on_finish_unload(world: &mut World, finish: &FinishUnload) {
    let group = finish.0;
    let pending = world
        .get_entity_mut(group)
        .ok()
        .and_then(|mut entity| entity.take::<WillUnloadPending>());
    if pending.is_some() {
        dispatch(world, &will_unload(group));
    }

    let Some(held) = world.get::<Group>(group) else {
        return;
    };

    let (key, scene_id, block) = (held.key, held.scene_id, held.block);
    let has_npcs = has_npcs(world, held);
    // Pattern ids are another namespace: a block group's save, chunk and reload are not theirs.
    let pattern = held.origin.is_pattern();
    if world.get::<UnregisterCleared>(group).is_some() {
        clear_group_bin(world, scene_id, key.group);
    } else if let Err(error) = store_group(world, group, block) {
        error!("group {}: save on unload failed: {error}", key.group);
    }

    remove_members(world, group);
    finish_exits(world, group);

    let viewers = active_viewers(world, key.scene);
    if has_npcs && !viewers.is_empty() {
        let notify = GroupUnloadNotify {
            group_list: vec![key.group.0],
            ..GroupUnloadNotify::default()
        };
        send(world, Recipient::Players(viewers), notify);
    }

    world.despawn(group);
    if pattern {
        drop_unused_chunk(world, key.group);
        return;
    }

    if let Some(record) = world.resource_mut::<GroupReload>().0.get_mut(&key.scene) {
        record.unload_at.remove(&key.group);
    }

    drop_unused_chunk(world, key.group);
    debug!("group {} of scene {scene_id} unloaded", key.group);
    if wanted_again(world, key, scene_id) {
        reload_scene(world, key.scene);
    }
}

/// Removes every member of the group without a refresh.
fn remove_members(world: &mut World, group: Entity) {
    let members: Vec<Entity> = world
        .get::<GroupMembers>(group)
        .map(|members| members.0.values().copied().collect())
        .unwrap_or_default();
    for member in members {
        remove_member(world, member, RemoveMode::Silent);
    }
}

/// Checks made while it was unloading counted it as loaded, so nothing else reloads it.
fn wanted_again(world: &World, key: GroupKey, scene_id: SceneId) -> bool {
    let replaces = scene_groups(world, key.scene)
        .is_some_and(|groups| groups.replaces.contains_key(&key.group));
    let wanted = world
        .resource::<GroupReload>()
        .0
        .get(&key.scene)
        .is_some_and(|record| record.wanted.contains(&key.group));

    replaces || wanted || world.resource::<DynamicGroups>().holds(scene_id, key.group)
}

fn drop_unused_chunk(world: &mut World, group: GroupId) {
    if world.resource::<GroupIndex>().any_with_id(group)
        || world.resource::<PatternGroupIndex>().any_with_id(group)
    {
        return;
    }
    if let Some(mut vm) = world.get_resource_mut::<ScriptVm>() {
        vm.0.unload(&ChunkKey::Group(group));
    }
}

/// Groups of a despawned scene go without Lua or notify.
///
/// Only a block scene's are saved.
fn drop_groups(world: &mut World, gone: impl Fn(&World, Entity) -> bool) {
    let dropped: Vec<(Entity, GroupId, BlockId, SceneKind)> = {
        let mut query = world.query::<(Entity, &Group)>();
        query
            .iter(world)
            .filter(|(_, group)| gone(world, group.key.scene))
            .map(|(entity, group)| (entity, group.key.group, group.block, group.scene_kind))
            .collect()
    };

    for (group, group_id, block, kind) in dropped {
        if !keeps_seeds(kind)
            && let Err(error) = store_group(world, group, block)
        {
            error!("group {group_id}: save with its despawned scene failed: {error}");
        }

        cancel_group_timers(world, group);
        world.despawn(group);
        drop_unused_chunk(world, group_id);
        debug!("group {group_id} dropped with its despawned scene");
    }

    world.resource_scope(|world, mut reloads: Mut<GroupReload>| {
        reloads.0.retain(|scene, _| !gone(world, *scene));
    });

    world.resource_scope(|world, mut patterns: Mut<PatternGroupIndex>| {
        patterns.last_id.retain(|scene, _| !gone(world, *scene));
    });
}

/// Members still exist, so a room group saves its gadget parts.
pub(crate) fn on_scene_despawning(world: &mut World, scene: Entity) {
    drop_groups(world, |_, held| held == scene);
}

/// Backstop for a scene root despawned without `despawn_scene`.
fn drop_orphans(world: &mut World) {
    drop_groups(world, |world, scene| {
        world.get::<SceneRoot>(scene).is_none()
    });
}

/// Whether scenes of the kind keep block data: dungeon and home scenes keep none, the rest do.
pub(crate) fn keeps_seeds(kind: SceneKind) -> bool {
    matches!(
        kind,
        SceneKind::Dungeon | SceneKind::HomeWorld | SceneKind::HomeRoom
    )
}

/// A home's is a no-op.
pub(crate) fn clear_group_bin(world: &mut World, scene_id: SceneId, group: GroupId) {
    if let Some(scene) = scene_entity(world, scene_id)
        && world
            .get::<SceneRoot>(scene)
            .is_some_and(|root| root.kind == SceneKind::Dungeon)
        && let Some(mut seeds) = world.get_mut::<InstanceSeeds>(scene)
    {
        seeds.0.0.remove(&group);
    }

    let block = world
        .get_resource::<SceneScripts>()
        .and_then(|scripts| scripts.0.get(&scene_id).cloned())
        .and_then(|groups| Some(block_entry(world, &groups, group)?.0));
    if let Some(block) = block {
        world.resource_mut::<BlockStore>().remove(block, group);
    }
}

/// Stores the group's save, where home saves only into seeds the home attached.
pub(crate) fn store_group(
    world: &mut World,
    group: Entity,
    block: BlockId,
) -> Result<(), GroupError> {
    // Skipped too, or a save before its unload brings the bin back.
    if world.get::<UnregisterCleared>(group).is_some() {
        return Ok(());
    }

    let registry = world.resource::<RegistryRef>().0.clone();
    if needs_save(world, registry.persist(), group) == SaveNeed::Clean {
        return Ok(());
    }

    let Some(held) = world
        .get::<Group>(group)
        .filter(|held| !held.origin.is_pattern())
    else {
        return Ok(());
    };

    let (scene, group_id, kind) = (held.key.scene, held.key.group, held.scene_kind);
    if !keeps_seeds(kind) {
        let envelope = snapshot(world, registry.persist(), group)?.envelope;
        world
            .resource_mut::<BlockStore>()
            .store(block, group_id, envelope);

        return Ok(());
    }

    let seeded = world.get::<InstanceSeeds>(scene).is_some();
    if !seeded && (kind != SceneKind::Dungeon || world.get_entity(scene).is_err()) {
        return Ok(());
    }

    let envelope = snapshot(world, registry.persist(), group)?.envelope;
    match world.get_mut::<InstanceSeeds>(scene) {
        Some(mut seeds) => {
            seeds.0.0.insert(group_id, envelope);
        }
        None => {
            let seeds = GroupSeeds([(group_id, envelope)].into());
            world.entity_mut(scene).insert(InstanceSeeds(seeds));
        }
    }

    Ok(())
}

/// Runs every `pass_every`: deadlines for unwanted groups, dynamic ones too, then unloads.
pub(crate) fn update_group_loading(world: &mut World, _: Fired) {
    drop_orphans(world);
    let config = *world.resource::<GroupLoadConfig>();
    let now = world.resource::<WallClock>().now();
    let loaded: Vec<(GroupKey, Entity, bool)> = {
        let mut query = world.query::<(Entity, &Group)>();
        query
            .iter(world)
            .filter(|(_, group)| group.life == GroupLife::Active && !group.origin.is_pattern())
            .map(|(entity, group)| (group.key, entity, group.entry.force_unload_nodelay))
            .collect()
    };

    let mut due: Vec<(UnixMillis, GroupId, Entity)> = Vec::new();
    let mut reloads = world.resource_mut::<GroupReload>();
    for (key, entity, no_delay) in loaded {
        let record = reloads.0.entry(key.scene).or_default();
        if record.wanted.contains(&key.group) {
            record.unload_at.remove(&key.group);
            continue;
        }

        let delay = if no_delay {
            Duration::ZERO
        } else {
            config.unload_delay
        };

        let latest = now.saturating_add(delay);
        let stamped = record.unload_at.entry(key.group).or_insert(latest);
        // One further off was stamped before a clock set back, and would hold the group that long.
        *stamped = (*stamped).min(latest);
        let at = *stamped;
        if at <= now {
            due.push((at, key.group, entity));
        }
    }

    due.retain(|(_, _, group)| can_unload(world, *group));
    due.sort_unstable();
    let cap = usize::try_from(config.max_unloads_per_pass).unwrap_or(usize::MAX);
    for (_, _, group) in due.into_iter().take(cap) {
        unload_group(world, group, UnloadReason::OutOfRange);
    }
}

/// A running script timer holds a group too, but nothing holds one the world mode shuts out.
fn can_unload(world: &World, group: Entity) -> bool {
    let Some(held) = world.get::<Group>(group) else {
        return false;
    };

    if !load_strategy_allows(world, held.entry.load_strategy) {
        return true;
    }

    let holds = &world.resource::<GroupLoadHooks>().unload_holds;

    !has_group_timer(world, group) && !holds.iter().any(|hold| hold(world, group))
}

/// Notifies the suite to active viewers, and only for a group with NPCs.
pub(crate) fn notify_suite(world: &mut World, group: Entity) {
    let Some(held) = world
        .get::<Group>(group)
        .filter(|held| has_npcs(world, held))
    else {
        return;
    };

    let (scene, group_id) = (held.key.scene, held.key.group);
    let suite = world.get::<SuiteState>(group).map_or(0, |state| state.main);
    let viewers = active_viewers(world, scene);
    if viewers.is_empty() {
        return;
    }

    let notify = GroupSuiteNotify {
        group_map: [(group_id.0, suite)].into_iter().collect(),
        ..GroupSuiteNotify::default()
    };

    send(world, Recipient::Players(viewers), notify);
}

/// Notifies every NPC group at once.
pub(crate) fn on_scene_enter_done(world: &mut World, done: &SceneEnterDone) {
    let Some(player) = world.resource::<PlayerIndex>().get(done.uid) else {
        return;
    };

    let Some((scene, scene_id)) = world
        .get::<ScenePresence>(player)
        .map(|presence| (presence.scene, presence.scene_id))
    else {
        return;
    };

    let mut group_map: BTreeMap<u32, u32> = world
        .resource::<GroupIndex>()
        .of_scene(scene)
        .into_iter()
        .filter(|(_, group)| {
            world
                .get::<Group>(*group)
                .is_some_and(|held| has_npcs(world, held))
        })
        .map(|(id, group)| {
            let suite = world.get::<SuiteState>(group).map_or(0, |state| state.main);
            (id.0, suite)
        })
        .collect();
    if world.resource::<GroupLoadConfig>().unlisted_npc_born {
        for (group, suite) in unlisted_npc_born_groups(world, scene_id) {
            group_map.entry(group).or_insert(suite);
        }
    }

    let notify = GroupSuiteNotify { group_map, ..GroupSuiteNotify::default() };
    send(world, Recipient::Player(done.uid), notify);
}

/// The 7.1-era Lua lacks some NPC rows the client still has in `SceneNpcBorn`.
fn has_npcs(world: &World, held: &Group) -> bool {
    if !held.script.npcs.is_empty() {
        return true;
    }
    let data = &world.resource::<GameData>().0;

    data.scene()
        .npc_born
        .get(&held.scene_id)
        .is_some_and(|born| born.suites.contains_key(&held.key.group))
}

/// Lists the born groups no block lists: their Lua is missing, so the client hears suite 1.
fn unlisted_npc_born_groups(world: &World, scene_id: SceneId) -> Vec<(u32, u32)> {
    let data = world.resource::<GameData>().0.clone();
    let Some(born) = data.scene().npc_born.get(&scene_id) else {
        return Vec::new();
    };

    let scripts = world.get_resource::<SceneScripts>();
    let listed = scripts.and_then(|scripts| scripts.0.get(&scene_id));
    let owner = scene_owner(world, scene_id);

    born.suites
        .iter()
        .filter(|(group, suites)| {
            suites.contains(&UNLISTED_NPC_SUITE)
                && !listed.is_some_and(|scene| scene.entries.contains_key(group))
                && owner.is_some_and(|owner| !forbidden_by_activity(world, owner, **group))
        })
        .map(|(group, _)| (group.0, UNLISTED_NPC_SUITE))
        .collect()
}

fn active_viewers(world: &World, scene: Entity) -> Vec<Uid> {
    let index = world.resource::<PlayerIndex>();
    players_in_scene(world, scene)
        .into_iter()
        .filter(|uid| {
            index
                .get(*uid)
                .and_then(|player| world.get::<PlayerView>(player))
                .is_some_and(|view| view.state == ViewState::Active)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use open_shen_ecs::persist::WorldRole;
    use open_shen_ecs::seam::Disconnected;
    use open_shen_resources::{ActivityCondExec, TypeName};
    use open_shen_types::{ConfigId, Vec3};
    use open_shen_world_scene::aoi::{SceneSight, add_group_vision_types};
    use open_shen_world_scene::events::SceneEnterDone;
    use open_shen_world_scene::scene::despawn_scene;

    use super::*;
    use crate::group::MemberKind;
    use crate::group::dynamic::{
        Unload, register_daily_task_groups, register_dynamic_group, unregister_daily_task_groups,
        unregister_dynamic_group,
    };
    use crate::group::variable::{set_variable, variable};
    use crate::scripts::timer::{AxisRepeat, create_timer, init_time_axis};
    use crate::scripts::vm::{ScriptInputs, run_lua_call};
    use crate::suite::{RefreshRequest, SuiteRef, add_extra_suite, refresh, set_suite};
    use crate::testing::{BIG_WORLD, Harness, OWNER, Setup};

    const PLAIN: &str = r#"
gadgets = { { config_id = 1, gadget_id = 1, pos = { x = 150, y = 0, z = 150 }, level = 1 } }
init_config = { suite = 1 }
suites = { { gadgets = { 1 }, rand_weight = 100 } }
"#;

    const MONSTER: &str = r#"
monsters = { { config_id = 1, monster_id = 1, pos = { x = 150, y = 0, z = 150 } } }
init_config = { suite = 1 }
suites = { { monsters = { 1 }, rand_weight = 100 } }
"#;

    const EMPTY: &str = "init_config = { suite = 1 }\nsuites = { { rand_weight = 100 } }";

    const NPC: &str = r#"
npcs = { { config_id = 1, npc_id = 1, pos = { x = 150, y = 0, z = 150 } } }
init_config = { suite = 1 }
suites = { { npcs = { 1 }, rand_weight = 100 } }
"#;

    const REPLACEABLE: &str =
        "is_replaceable = { value = true, version = 0, new_bin_only = false }";
    const NEAR: Vec3 = Vec3::new(150.0, 0.0, 150.0);
    const FAR: Vec3 = Vec3::new(1550.0, 0.0, 1550.0);
    const GUEST: Uid = Uid(2);

    fn harness(
        groups: &[(u32, Vec3, &str)],
        entry_keys: &[(u32, &str)],
        config: GroupLoadConfig,
    ) -> (Harness, Entity) {
        let setup = Setup {
            groups,
            entry_keys,
            config,
            replacements: "replacements = { { id = 11, replace_groups = { 10 } } }",
            ..Setup::default()
        };
        let mut harness = Harness::new(setup);
        let scene = harness.big_world();

        (harness, scene)
    }

    fn loaded(harness: &Harness, scene: Entity) -> Vec<u32> {
        harness
            .world
            .resource::<GroupIndex>()
            .of_scene(scene)
            .into_iter()
            .map(|(id, _)| id.0)
            .collect()
    }

    fn secs(seconds: u64) -> Duration {
        Duration::from_secs(seconds)
    }

    #[test]
    fn a_block_group_script_inside_a_lua_call_survives_an_eviction() {
        let (mut harness, _) = harness(&[(7, NEAR, PLAIN)], &[], GroupLoadConfig::default());
        let cache = harness.world.resource::<ScriptInputs>().cache.clone();
        cache.evict_idle(Duration::ZERO, Instant::now());

        let script = run_lua_call(&mut harness.world, |_, world| {
            block_group_script(world, GroupId(7))
        });

        let gadgets = script.unwrap().map(|script| script.gadgets.len());
        assert_eq!(gadgets, Some(1));
    }

    #[test]
    fn a_moved_anchor_loads_the_groups_near_it() {
        let groups = [(1, NEAR, PLAIN), (2, FAR, EMPTY)];
        let (mut harness, scene) = harness(&groups, &[], GroupLoadConfig::default());
        harness.enter(OWNER, scene, NEAR);
        harness.tick();
        assert_eq!(loaded(&harness, scene), [1]);
        harness.move_anchor(OWNER, FAR);
        assert_eq!(loaded(&harness, scene), [1, 2]);
    }

    #[test]
    fn a_removed_anchor_lets_its_groups_unload() {
        let (mut harness, scene) = harness(&[(1, NEAR, PLAIN)], &[], GroupLoadConfig::default());
        let player = harness.enter(OWNER, scene, NEAR);
        harness.tick();
        harness.world.entity_mut(player).remove::<LoadAnchor>();
        harness.tick();
        harness.advance(secs(12));
        assert!(loaded(&harness, scene).is_empty());
    }

    #[test]
    fn an_anchor_move_inside_the_same_load_cells_does_not_reload() {
        let (mut harness, scene) = harness(&[(1, NEAR, PLAIN)], &[], GroupLoadConfig::default());
        harness.enter(OWNER, scene, NEAR);
        harness.tick();
        let last =
            |harness: &Harness| harness.world.resource::<GroupReload>().0[&scene].last_pos[&OWNER];
        harness.move_anchor(OWNER, Vec3::new(160.0, 0.0, 190.0));
        assert_eq!(last(&harness), Vec2::new(150.0, 150.0));
        harness.move_anchor(OWNER, Vec3::new(210.0, 0.0, 150.0));
        assert_eq!(last(&harness), Vec2::new(210.0, 150.0));
    }

    #[test]
    fn an_anchor_move_across_a_load_cell_inside_one_sight_cell_reloads() {
        let setup = Setup {
            groups: &[(1, NEAR, PLAIN)],
            layout_begin: Vec2::new(55.0, 55.0),
            ..Setup::default()
        };

        let (from, to) = (Vec3::new(196.0, 0.0, 150.0), Vec3::new(204.0, 0.0, 150.0));
        let mut harness = Harness::new(setup);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, from);
        let avatar = harness.avatar(OWNER, scene, from);
        harness.tick();

        let sight = harness.world.get::<SceneSight>(scene).unwrap();
        assert_eq!(sight.eye(avatar, from), sight.eye(avatar, to));

        harness.walk(avatar, to);
        let record = &harness.world.resource::<GroupReload>().0[&scene];
        assert_eq!(record.last_pos[&OWNER], Vec2::new(204.0, 150.0));
    }

    const RELOAD_REGION: &str = r#"
regions = {
    { config_id = 1, shape = RegionShape.SPHERE, radius = 5, pos = { x = 160, y = 0, z = 160 }, is_trigger_reload_group = true },
}
init_config = { suite = 1 }
suites = { { regions = { 1 }, rand_weight = 100 } }
"#;

    #[test]
    fn a_reload_region_reloads_on_the_next_anchor_move() {
        let (mut harness, scene) =
            harness(&[(1, NEAR, RELOAD_REGION)], &[], GroupLoadConfig::default());

        harness.enter(OWNER, scene, NEAR);
        let avatar = harness.avatar(OWNER, scene, NEAR);
        harness.tick();
        harness.walk(avatar, Vec3::new(160.0, 0.0, 160.0));

        assert!(harness.world.resource::<GroupReload>().0[&scene].requested);
        let record = &harness.world.resource::<GroupReload>().0[&scene];
        assert_eq!(record.last_pos[&OWNER], Vec2::new(150.0, 150.0));

        harness.walk(avatar, Vec3::new(163.0, 0.0, 160.0));
        let record = &harness.world.resource::<GroupReload>().0[&scene];
        assert_eq!(record.last_pos[&OWNER], Vec2::new(163.0, 160.0));
        assert!(!record.requested);
    }

    #[test]
    fn scene_enter_done_sends_one_suite_notify_with_every_npc_group() {
        let groups = [(1, NEAR, PLAIN), (2, NEAR, NPC)];
        let (mut harness, scene) = harness(&groups, &[], GroupLoadConfig::default());

        harness.load(scene, 1);
        harness.load(scene, 2);
        harness.enter(OWNER, scene, NEAR);
        harness.sent::<GroupSuiteNotify>();

        emit(
            &mut harness.world,
            SceneEnterDone { uid: OWNER, scene_id: BIG_WORLD },
        );
        harness.settle();

        let sent = harness.sent::<GroupSuiteNotify>();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].0, Recipient::Player(OWNER));
        assert_eq!(sent[0].1.group_map, [(2, 1)].into_iter().collect());
    }

    fn enter_done_suites(config: GroupLoadConfig) -> BTreeMap<u32, u32> {
        let setup = Setup {
            groups: &[(2, NEAR, NPC), (3, FAR, NPC)],
            npc_born: &[(2, &[1]), (3, &[1]), (7001, &[1, 2]), (7002, &[2])],
            config,
            ..Setup::default()
        };

        let mut harness = Harness::new(setup);
        let scene = harness.big_world();
        harness.load(scene, 2);
        harness.enter(OWNER, scene, NEAR);
        harness.sent::<GroupSuiteNotify>();
        emit(
            &mut harness.world,
            SceneEnterDone { uid: OWNER, scene_id: BIG_WORLD },
        );
        harness.settle();
        let sent = harness.sent::<GroupSuiteNotify>();
        assert_eq!(sent.len(), 1);

        sent[0].1.group_map.clone()
    }

    #[test]
    fn scene_enter_done_leaves_unlisted_npc_born_groups_out_by_default() {
        let expected = [(2, 1)].into_iter().collect();
        assert_eq!(enter_done_suites(GroupLoadConfig::default()), expected);
    }

    #[test]
    fn scene_enter_done_adds_unlisted_npc_born_groups_at_suite_one_when_switched_on() {
        let config = GroupLoadConfig {
            unlisted_npc_born: true,
            ..GroupLoadConfig::default()
        };
        let expected = [(2, 1), (7001, 1)].into_iter().collect();

        assert_eq!(enter_done_suites(config), expected);
    }

    /// Activities 2001 and 5012 exist, and only 5012 is open.
    fn gate_with_only_5012_open() -> ActivityGroupGate {
        ActivityGroupGate {
            forbidding: HashMap::new(),
            cond_met: |_, _, _| false,
            activities: HashSet::from([2001, 5012]),
            activity_open: |_, _, activity| activity == 5012,
        }
    }

    #[test]
    fn an_unlisted_npc_born_group_of_an_activity_the_owner_has_not_open_is_left_out() {
        let setup = Setup {
            groups: &[(2, NEAR, NPC)],
            npc_born: &[(2, &[1]), (302001004, &[1]), (305012001, &[1])],
            config: GroupLoadConfig {
                unlisted_npc_born: true,
                ..GroupLoadConfig::default()
            },
            ..Setup::default()
        };
        let mut harness = Harness::new(setup);
        harness.world.insert_resource(gate_with_only_5012_open());
        let scene = harness.big_world();
        harness.load(scene, 2);
        harness.enter(OWNER, scene, NEAR);
        harness.sent::<GroupSuiteNotify>();

        let done = SceneEnterDone { uid: OWNER, scene_id: BIG_WORLD };
        emit(&mut harness.world, done);
        harness.settle();

        let sent = harness.sent::<GroupSuiteNotify>();
        let expected = [(2, 1), (305012001, 1)].into_iter().collect();
        assert_eq!(sent[0].1.group_map, expected);
    }

    #[test]
    fn a_listed_group_of_a_closed_activity_does_not_load_and_one_of_an_open_activity_does() {
        let groups = [
            (1, NEAR, PLAIN),
            (302001004, NEAR, EMPTY),
            (305012001, NEAR, EMPTY),
        ];
        let (mut harness, scene) = harness(&groups, &[], GroupLoadConfig::default());
        harness.world.insert_resource(gate_with_only_5012_open());

        harness.enter(OWNER, scene, NEAR);
        harness.tick();

        assert_eq!(loaded(&harness, scene), [1, 305012001]);
    }

    #[test]
    fn only_a_group_numbered_after_a_known_activity_belongs_to_it() {
        let activities = HashSet::from([2001, 5012]);
        let owner = |group| activity_of(GroupId(group), &activities);

        assert_eq!(owner(302001004), Some(2001));
        assert_eq!(owner(305012001), Some(5012));
        assert_eq!(owner(305003001), None);
        assert_eq!(owner(133001001), None);
    }

    #[test]
    fn a_listed_npc_born_group_without_lua_npcs_is_notified_like_an_npc_group() {
        let setup = Setup {
            groups: &[(1, NEAR, PLAIN), (2, NEAR, PLAIN)],
            npc_born: &[(1, &[1])],
            ..Setup::default()
        };

        let mut harness = Harness::new(setup);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, NEAR);
        harness.sent::<GroupSuiteNotify>();
        harness.tick();
        let sent = harness.sent::<GroupSuiteNotify>();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].1.group_map, [(1, 1)].into_iter().collect());

        let done = SceneEnterDone { uid: OWNER, scene_id: BIG_WORLD };
        emit(&mut harness.world, done);
        harness.settle();
        let sent = harness.sent::<GroupSuiteNotify>();
        assert_eq!(sent[0].1.group_map, [(1, 1)].into_iter().collect());

        harness.move_anchor(OWNER, FAR);
        harness.sent::<GroupUnloadNotify>();
        harness.advance(secs(10));
        harness.advance(secs(2));
        let sent = harness.sent::<GroupUnloadNotify>();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].1.group_list, [1]);
    }

    #[test]
    fn scene_enter_done_sends_an_empty_suite_notify_without_npc_groups() {
        let (mut harness, scene) = harness(&[(1, NEAR, PLAIN)], &[], GroupLoadConfig::default());
        harness.load(scene, 1);
        harness.enter(OWNER, scene, NEAR);
        harness.sent::<GroupSuiteNotify>();
        let done = SceneEnterDone { uid: OWNER, scene_id: BIG_WORLD };
        emit(&mut harness.world, done);
        harness.settle();
        let sent = harness.sent::<GroupSuiteNotify>();
        assert_eq!(sent.len(), 1);
        assert!(sent[0].1.group_map.is_empty());
    }

    #[test]
    fn a_dynamic_group_loads_only_while_registered() {
        let groups = [(3, NEAR, PLAIN)];
        let (mut harness, scene) = harness(
            &groups,
            &[(3, "dynamic_load = true")],
            GroupLoadConfig::default(),
        );

        harness.enter(OWNER, scene, NEAR);
        harness.tick();
        assert!(loaded(&harness, scene).is_empty());

        register_dynamic_group(&mut harness.world, OWNER, BIG_WORLD, GroupId(3), 0).unwrap();
        harness.settle();
        assert_eq!(loaded(&harness, scene), [3]);

        unregister_dynamic_group(
            &mut harness.world,
            OWNER,
            BIG_WORLD,
            GroupId(3),
            Unload::Now,
        );
        harness.settle();

        assert!(loaded(&harness, scene).is_empty());
    }

    #[test]
    fn a_daily_task_group_loads_at_the_revise_level_of_its_first_registration() {
        let (mut harness, scene) = harness(
            &[(3, NEAR, PLAIN)],
            &[(3, "dynamic_load = true")],
            GroupLoadConfig::default(),
        );
        harness.enter(OWNER, scene, NEAR);
        harness.tick();
        let daily = [GroupId(3)];

        register_daily_task_groups(&mut harness.world, OWNER, BIG_WORLD, &daily, 4).unwrap();
        register_daily_task_groups(&mut harness.world, OWNER, BIG_WORLD, &daily, 9).unwrap();
        harness.settle();

        let group = harness.group(scene, 3).unwrap();
        let records = harness.world.get::<GroupRecords>(group).unwrap();
        assert_eq!(records.revise_level, 4);
    }

    #[test]
    fn a_saved_group_keeps_its_saved_revise_level_over_the_registered_one() {
        let (mut harness, scene) = harness(&[(1, NEAR, PLAIN)], &[], GroupLoadConfig::default());
        let group = harness.load(scene, 1);
        let mut records = harness.world.get_mut::<GroupRecords>(group).unwrap();
        records.revise_level = 2;
        unload_group(&mut harness.world, group, UnloadReason::OutOfRange);
        harness.settle();

        register_daily_task_groups(&mut harness.world, OWNER, BIG_WORLD, &[GroupId(1)], 9).unwrap();
        let group = harness.load(scene, 1);

        let records = harness.world.get::<GroupRecords>(group).unwrap();
        assert_eq!(records.revise_level, 2);
    }

    #[test]
    fn a_daily_task_group_registered_again_loads_fresh_at_the_new_revise_level() {
        let (mut harness, scene) = harness(
            &[(3, NEAR, MONSTER)],
            &[(3, "dynamic_load = true")],
            GroupLoadConfig::default(),
        );
        harness.enter(OWNER, scene, NEAR);
        harness.tick();
        let daily = [GroupId(3)];
        register_daily_task_groups(&mut harness.world, OWNER, BIG_WORLD, &daily, 4).unwrap();
        harness.settle();

        let group = harness.group(scene, 3).unwrap();
        let monster = harness.member(group, MemberKind::Monster, 1).unwrap();
        harness.kill(monster);

        unregister_daily_task_groups(&mut harness.world, OWNER, BIG_WORLD, &daily);
        harness.settle();
        register_daily_task_groups(&mut harness.world, OWNER, BIG_WORLD, &daily, 9).unwrap();
        harness.settle();

        let group = harness.group(scene, 3).unwrap();
        let records = harness.world.get::<GroupRecords>(group).unwrap();
        assert_eq!(records.revise_level, 9);
        assert!(records.dead.is_empty());
        assert!(harness.member(group, MemberKind::Monster, 1).is_some());
    }

    #[test]
    fn unregistering_a_group_that_is_not_loaded_drops_its_save() {
        let (mut harness, scene) = harness(
            &[(3, NEAR, MONSTER)],
            &[(3, "dynamic_load = true")],
            GroupLoadConfig::default(),
        );
        let daily = [GroupId(3)];
        register_daily_task_groups(&mut harness.world, OWNER, BIG_WORLD, &daily, 4).unwrap();
        let group = harness.load(scene, 3);
        let monster = harness.member(group, MemberKind::Monster, 1).unwrap();
        harness.kill(monster);
        unload_group(&mut harness.world, group, UnloadReason::OutOfRange);
        harness.settle();
        assert!(harness.group(scene, 3).is_none());

        unregister_daily_task_groups(&mut harness.world, OWNER, BIG_WORLD, &daily);
        register_daily_task_groups(&mut harness.world, OWNER, BIG_WORLD, &daily, 9).unwrap();
        let group = harness.load(scene, 3);

        let records = harness.world.get::<GroupRecords>(group).unwrap();
        assert_eq!(records.revise_level, 9);
        assert!(harness.member(group, MemberKind::Monster, 1).is_some());
    }

    #[test]
    fn unregistering_a_dynamic_group_nobody_registered_still_drops_its_save() {
        let (mut harness, scene) = harness(
            &[(3, NEAR, MONSTER)],
            &[(3, "dynamic_load = true")],
            GroupLoadConfig::default(),
        );
        let daily = [GroupId(3)];
        register_daily_task_groups(&mut harness.world, OWNER, BIG_WORLD, &daily, 4).unwrap();
        let group = harness.load(scene, 3);
        let monster = harness.member(group, MemberKind::Monster, 1).unwrap();
        harness.kill(monster);
        unload_group(&mut harness.world, group, UnloadReason::OutOfRange);
        harness.settle();
        *harness.world.resource_mut::<DynamicGroups>() = DynamicGroups::default();

        unregister_daily_task_groups(&mut harness.world, OWNER, BIG_WORLD, &daily);
        register_daily_task_groups(&mut harness.world, OWNER, BIG_WORLD, &daily, 9).unwrap();
        let group = harness.load(scene, 3);

        let records = harness.world.get::<GroupRecords>(group).unwrap();
        assert_eq!(records.revise_level, 9);
        assert!(harness.member(group, MemberKind::Monster, 1).is_some());
    }

    #[test]
    fn a_save_before_an_unregistered_group_unloads_leaves_it_out() {
        let (mut harness, scene) = harness(
            &[(3, NEAR, MONSTER)],
            &[(3, "dynamic_load = true")],
            GroupLoadConfig::default(),
        );
        let daily = [GroupId(3)];
        register_daily_task_groups(&mut harness.world, OWNER, BIG_WORLD, &daily, 4).unwrap();
        let group = harness.load(scene, 3);
        let monster = harness.member(group, MemberKind::Monster, 1).unwrap();
        harness.kill(monster);

        unregister_daily_task_groups(&mut harness.world, OWNER, BIG_WORLD, &daily);
        crate::persist::collect_dirty_blocks(&mut harness.world).unwrap();

        let store = harness.world.resource::<BlockStore>();
        assert!(
            store
                .blocks()
                .all(|(_, groups)| !groups.contains_key(&GroupId(3)))
        );
    }

    #[test]
    fn a_replaced_group_unloads_when_its_replacement_loads() {
        let groups = [(10, NEAR, PLAIN), (11, NEAR, EMPTY)];
        let (mut harness, scene) = harness(
            &groups,
            &[(10, REPLACEABLE), (11, "dynamic_load = true")],
            GroupLoadConfig::default(),
        );

        harness.enter(OWNER, scene, NEAR);
        harness.tick();
        assert_eq!(loaded(&harness, scene), [10]);

        register_dynamic_group(&mut harness.world, OWNER, BIG_WORLD, GroupId(11), 0).unwrap();
        harness.settle();
        assert_eq!(loaded(&harness, scene), [11]);

        let replaced = harness.events::<GroupsReplaced>();
        assert_eq!(replaced.len(), 1);
        assert_eq!(
            (replaced[0].new, replaced[0].old.clone()),
            (GroupId(11), vec![GroupId(10)])
        );
    }

    #[test]
    fn a_dynamic_group_unregistered_and_registered_at_once_stays_loaded() {
        let (mut harness, scene) = harness(
            &[(3, NEAR, PLAIN)],
            &[(3, "dynamic_load = true")],
            GroupLoadConfig::default(),
        );
        harness.enter(OWNER, scene, NEAR);
        harness.tick();
        register_dynamic_group(&mut harness.world, OWNER, BIG_WORLD, GroupId(3), 0).unwrap();
        harness.settle();
        unregister_dynamic_group(
            &mut harness.world,
            OWNER,
            BIG_WORLD,
            GroupId(3),
            Unload::Now,
        );
        register_dynamic_group(&mut harness.world, OWNER, BIG_WORLD, GroupId(3), 0).unwrap();
        harness.settle();
        assert_eq!(loaded(&harness, scene), [3]);
    }

    #[test]
    fn a_group_that_is_not_replaceable_stays_beside_its_replacement_until_made_so() {
        let groups = [(10, NEAR, PLAIN), (11, NEAR, EMPTY)];
        let (mut harness, scene) = harness(
            &groups,
            &[(11, "dynamic_load = true")],
            GroupLoadConfig::default(),
        );
        harness.enter(OWNER, scene, NEAR);
        harness.tick();
        register_dynamic_group(&mut harness.world, OWNER, BIG_WORLD, GroupId(11), 0).unwrap();
        harness.settle();
        assert_eq!(loaded(&harness, scene), [10, 11]);

        let ten = harness.group(scene, 10).unwrap();
        set_group_replaceable(&mut harness.world, ten, true);
        harness.settle();
        assert_eq!(loaded(&harness, scene), [11]);
    }

    #[test]
    fn unregistering_a_replacing_group_brings_the_replaced_one_back() {
        let groups = [(10, NEAR, PLAIN), (11, NEAR, EMPTY)];
        let (mut harness, scene) = harness(
            &groups,
            &[(10, REPLACEABLE), (11, "dynamic_load = true")],
            GroupLoadConfig::default(),
        );
        harness.enter(OWNER, scene, NEAR);
        harness.tick();
        register_dynamic_group(&mut harness.world, OWNER, BIG_WORLD, GroupId(11), 0).unwrap();
        harness.settle();
        assert_eq!(loaded(&harness, scene), [11]);
        unregister_dynamic_group(
            &mut harness.world,
            OWNER,
            BIG_WORLD,
            GroupId(11),
            Unload::Now,
        );
        harness.settle();
        assert_eq!(loaded(&harness, scene), [10]);
    }

    #[test]
    fn a_replacement_left_for_range_hides_the_replaced_group_until_it_unloads() {
        let groups = [(10, NEAR, PLAIN), (11, NEAR, EMPTY)];
        let (mut harness, scene) = harness(
            &groups,
            &[(10, REPLACEABLE), (11, "dynamic_load = true")],
            GroupLoadConfig::default(),
        );
        harness.enter(OWNER, scene, NEAR);
        harness.tick();
        register_dynamic_group(&mut harness.world, OWNER, BIG_WORLD, GroupId(11), 0).unwrap();
        harness.settle();

        let eleven = GroupId(11);
        unregister_dynamic_group(
            &mut harness.world,
            OWNER,
            BIG_WORLD,
            eleven,
            Unload::WhenOutOfRange,
        );
        reload_scene(&mut harness.world, scene);
        harness.settle();
        assert_eq!(loaded(&harness, scene), [11]);

        harness.move_anchor(OWNER, FAR);
        harness.advance(secs(12));
        harness.move_anchor(OWNER, NEAR);
        assert_eq!(loaded(&harness, scene), [10]);
    }

    #[test]
    fn a_replacing_group_whose_registration_left_with_its_player_replaces_nothing() {
        let groups = [(10, NEAR, PLAIN), (11, NEAR, EMPTY)];
        let (mut harness, scene) = harness(
            &groups,
            &[(10, REPLACEABLE), (11, "dynamic_load = true")],
            GroupLoadConfig::default(),
        );
        harness.enter(OWNER, scene, NEAR);
        harness.tick();
        register_dynamic_group(&mut harness.world, OWNER, BIG_WORLD, GroupId(11), 0).unwrap();
        harness.settle();

        let player = harness.player(OWNER);
        crate::group::dynamic::drop_registrations(&mut harness.world, player);
        reload_scene(&mut harness.world, scene);
        harness.settle();

        assert!(loaded(&harness, scene).contains(&10));
    }

    #[test]
    fn a_registered_replacement_out_of_range_still_hides_the_replaced_group() {
        let groups = [(10, NEAR, PLAIN), (11, FAR, EMPTY)];
        let (mut harness, scene) = harness(
            &groups,
            &[(10, REPLACEABLE), (11, "dynamic_load = true")],
            GroupLoadConfig::default(),
        );
        register_dynamic_group(&mut harness.world, OWNER, BIG_WORLD, GroupId(11), 0).unwrap();

        harness.enter(OWNER, scene, NEAR);
        harness.tick();

        assert!(loaded(&harness, scene).is_empty());
    }

    #[test]
    fn a_forced_unregister_of_a_replacement_out_of_range_brings_the_replaced_group_back_at_once() {
        let groups = [(10, NEAR, PLAIN), (11, FAR, EMPTY)];
        let (mut harness, scene) = harness(
            &groups,
            &[(10, REPLACEABLE), (11, "dynamic_load = true")],
            GroupLoadConfig::default(),
        );
        register_dynamic_group(&mut harness.world, OWNER, BIG_WORLD, GroupId(11), 0).unwrap();
        harness.enter(OWNER, scene, NEAR);
        harness.tick();

        let eleven = GroupId(11);
        unregister_dynamic_group(&mut harness.world, OWNER, BIG_WORLD, eleven, Unload::Now);
        harness.settle();

        assert_eq!(loaded(&harness, scene), [10]);
    }

    #[test]
    fn a_registration_left_with_its_player_reloads_at_the_next_anchor_move() {
        let groups = [(10, NEAR, PLAIN), (11, FAR, EMPTY)];
        let (mut harness, scene) = harness(
            &groups,
            &[(10, REPLACEABLE), (11, "dynamic_load = true")],
            GroupLoadConfig::default(),
        );
        register_dynamic_group(&mut harness.world, OWNER, BIG_WORLD, GroupId(11), 0).unwrap();
        harness.enter(OWNER, scene, NEAR);
        harness.tick();

        let player = harness.player(OWNER);
        crate::group::dynamic::drop_registrations(&mut harness.world, player);
        harness.move_anchor(OWNER, Vec3::new(160.0, 0.0, 190.0));

        assert_eq!(loaded(&harness, scene), [10]);
    }

    #[test]
    fn a_registered_replacement_out_of_range_unloads_the_replaced_group_at_once() {
        let groups = [(10, NEAR, PLAIN), (11, FAR, EMPTY)];
        let (mut harness, scene) = harness(
            &groups,
            &[(10, REPLACEABLE), (11, "dynamic_load = true")],
            GroupLoadConfig::default(),
        );
        harness.enter(OWNER, scene, NEAR);
        harness.tick();
        assert_eq!(loaded(&harness, scene), [10]);

        register_dynamic_group(&mut harness.world, OWNER, BIG_WORLD, GroupId(11), 0).unwrap();
        harness.settle();

        assert!(loaded(&harness, scene).is_empty());
        let replaced = harness.events::<GroupsReplaced>();
        assert_eq!(replaced.len(), 1);
        assert_eq!(
            (replaced[0].new, replaced[0].old.clone()),
            (GroupId(11), vec![GroupId(10)])
        );
    }

    #[test]
    fn a_group_whose_replacement_is_itself_replaced_comes_back() {
        let groups = [(10, NEAR, PLAIN), (11, NEAR, EMPTY), (12, NEAR, EMPTY)];
        let dynamic_replaceable = "dynamic_load = true, \
            is_replaceable = { value = true, version = 0, new_bin_only = false }";
        let setup = Setup {
            groups: &groups,
            entry_keys: &[
                (10, REPLACEABLE),
                (11, dynamic_replaceable),
                (12, "dynamic_load = true"),
            ],
            replacements: "replacements = { { id = 11, replace_groups = { 10 } }, \
                { id = 12, replace_groups = { 11 } } }",
            ..Setup::default()
        };

        let mut harness = Harness::new(setup);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, NEAR);
        harness.tick();

        for group in [11, 12] {
            register_dynamic_group(&mut harness.world, OWNER, BIG_WORLD, GroupId(group), 0)
                .unwrap();
            harness.settle();
        }

        assert_eq!(loaded(&harness, scene), [10, 12]);
    }

    #[test]
    fn groups_out_of_range_unload_after_the_delay() {
        let groups = [(1, NEAR, PLAIN), (2, NEAR, NPC)];
        let (mut harness, scene) = harness(&groups, &[], GroupLoadConfig::default());

        harness.enter(OWNER, scene, NEAR);
        harness.tick();
        harness.move_anchor(OWNER, FAR);
        harness.sent::<GroupUnloadNotify>();
        harness.advance(secs(10));

        assert_eq!(loaded(&harness, scene), [1, 2]);
        harness.advance(secs(2));
        assert!(loaded(&harness, scene).is_empty());

        let sent = harness.sent::<GroupUnloadNotify>();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].1.group_list, [2]);
    }

    fn holds_group_1(world: &World, group: Entity) -> bool {
        world
            .get::<Group>(group)
            .is_some_and(|held| held.key.group == GroupId(1))
    }

    #[test]
    fn a_held_group_stays_loaded_out_of_range_until_the_hold_goes() {
        let groups = [(1, NEAR, PLAIN), (2, NEAR, PLAIN)];
        let (mut harness, scene) = harness(&groups, &[], GroupLoadConfig::default());
        harness
            .world
            .resource_mut::<GroupLoadHooks>()
            .unload_holds
            .push(holds_group_1);
        harness.enter(OWNER, scene, NEAR);
        harness.tick();
        harness.move_anchor(OWNER, FAR);

        harness.advance(secs(12));
        let held = loaded(&harness, scene);
        harness
            .world
            .resource_mut::<GroupLoadHooks>()
            .unload_holds
            .clear();
        harness.advance(secs(1));

        assert_eq!(held, [1]);
        assert!(loaded(&harness, scene).is_empty());
    }

    const BELL: &str = r#"
triggers = { { config_id = 11, name = "bell", event = EventType.EVENT_TIMER_EVENT, source = "", action = "action_bell", trigger_count = 0 } }
init_config = { suite = 1 }
suites = { { triggers = { "bell" }, rand_weight = 100 } }
function action_bell(context, evt) Record(context, evt.source_name) end
"#;

    #[test]
    fn a_group_out_of_range_stays_loaded_until_its_timer_fired() {
        let groups = [(1, NEAR, PLAIN), (7, NEAR, BELL)];
        let (mut harness, scene) = harness(&groups, &[], GroupLoadConfig::default());
        harness.enter(OWNER, scene, NEAR);
        harness.tick();
        let group = harness.group(scene, 7).unwrap();
        create_timer(&mut harness.world, group, "bell", secs(20)).unwrap();
        harness.move_anchor(OWNER, FAR);

        harness.advance(secs(15));
        let held = loaded(&harness, scene);
        harness.advance(secs(5));
        harness.advance(secs(1));

        assert_eq!(held, [7]);
        assert!(harness.log().contains(&"7 bell".to_owned()));
        assert!(loaded(&harness, scene).is_empty());
    }

    #[test]
    fn a_time_axis_does_not_keep_a_group_out_of_range_loaded() {
        let (mut harness, scene) = harness(&[(1, NEAR, PLAIN)], &[], GroupLoadConfig::default());
        harness.enter(OWNER, scene, NEAR);
        harness.tick();
        let group = harness.group(scene, 1).unwrap();
        init_time_axis(&mut harness.world, group, "a", &[60_000], AxisRepeat::Once).unwrap();
        harness.move_anchor(OWNER, FAR);

        harness.advance(secs(12));

        assert!(loaded(&harness, scene).is_empty());
    }

    #[test]
    fn a_timer_does_not_hold_a_group_the_world_mode_shuts_out() {
        let keys = [(1, "load_strategy = 1")];
        let (mut harness, scene) = harness(&[(1, NEAR, PLAIN)], &keys, GroupLoadConfig::default());
        harness.enter(OWNER, scene, NEAR);
        harness.tick();
        let group = harness.group(scene, 1).unwrap();
        create_timer(&mut harness.world, group, "bell", secs(60)).unwrap();
        harness.world.resource_mut::<WorldState>().mode = WorldMode::Multi;
        harness.move_anchor(OWNER, FAR);

        harness.advance(secs(12));

        assert!(loaded(&harness, scene).is_empty());
    }

    #[test]
    fn a_clock_set_back_still_unloads_a_group_out_of_range_after_the_delay() {
        let (mut harness, scene) = harness(&[(1, NEAR, PLAIN)], &[], GroupLoadConfig::default());
        harness.enter(OWNER, scene, NEAR);
        harness.tick();
        let start = harness.world.resource::<WallClock>().now();
        let shifted = start.saturating_add(secs(8 * 3600));
        harness.world.resource_mut::<WallClock>().set(shifted);
        harness.move_anchor(OWNER, FAR);
        harness.advance(secs(1));

        rewind_wall_clock(&mut harness.world, start);
        harness.advance(secs(12));

        assert!(loaded(&harness, scene).is_empty());
    }

    #[test]
    fn only_a_group_with_npcs_sends_a_suite_notify_on_load() {
        let groups = [(1, NEAR, PLAIN), (2, NEAR, NPC)];
        let (mut harness, scene) = harness(&groups, &[], GroupLoadConfig::default());
        harness.enter(OWNER, scene, NEAR);
        harness.sent::<GroupSuiteNotify>();
        harness.tick();
        let sent = harness.sent::<GroupSuiteNotify>();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].1.group_map, [(2, 1)].into_iter().collect());
    }

    #[test]
    fn a_despawned_scene_drops_its_groups_without_touching_a_live_copy() {
        const PING: &str = r#"
triggers = {
    { config_id = 1, name = "ping", event = EventType.EVENT_LUA_NOTIFY, source = "", action = "action_ping", trigger_count = 0 },
}
init_config = { suite = 1 }
suites = { { triggers = { "ping" }, rand_weight = 100 } }
function action_ping(context, evt) Record(context, "ping") end
"#;

        let (mut harness, _) = harness(&[(7, NEAR, PING)], &[], GroupLoadConfig::default());
        let old = harness.dungeon();
        let orphan = harness.load(old, 7);

        despawn_scene(&mut harness.world, old);
        let new = harness.dungeon();
        let group = harness.load(new, 7);
        harness.enter(OWNER, new, NEAR);
        harness.tick();
        harness.advance(secs(12));

        assert!(harness.world.get_entity(orphan).is_err());
        harness.raise(group, EventType::LuaNotify, ScriptEvent::default());
        assert_eq!(harness.log(), ["7 ping"]);
        assert!(!harness.world.resource::<GroupReload>().0.contains_key(&old));
    }

    #[test]
    fn a_despawned_scene_drops_its_groups_at_once() {
        let (mut harness, _) = harness(&[(7, NEAR, PLAIN)], &[], GroupLoadConfig::default());
        let dungeon = harness.dungeon();
        let group = harness.load(dungeon, 7);
        despawn_scene(&mut harness.world, dungeon);
        assert!(harness.world.get_entity(group).is_err());
    }

    #[test]
    fn the_unload_pass_drops_groups_of_a_scene_root_despawned_directly() {
        let (mut harness, _) = harness(&[(7, NEAR, PLAIN)], &[], GroupLoadConfig::default());
        let dungeon = harness.dungeon();
        let group = harness.load(dungeon, 7);
        harness.world.despawn(dungeon);
        harness.advance(secs(2));
        assert!(harness.world.get_entity(group).is_err());
        let reloads = &harness.world.resource::<GroupReload>().0;
        assert!(!reloads.contains_key(&dungeon));
    }

    fn loaded_in(mode: WorldMode, strategy: &str) -> Vec<u32> {
        let groups = [(1, NEAR, PLAIN), (4, NEAR, EMPTY)];
        let (mut harness, scene) = harness(&groups, &[(4, strategy)], GroupLoadConfig::default());
        harness.world.resource_mut::<WorldState>().mode = mode;
        harness.enter(OWNER, scene, NEAR);
        harness.tick();

        loaded(&harness, scene)
    }

    #[test]
    fn a_single_load_group_loads_only_out_of_coop() {
        assert_eq!(loaded_in(WorldMode::Single, "load_strategy = 1"), [1, 4]);
        assert_eq!(loaded_in(WorldMode::Multi, "load_strategy = 1"), [1]);
    }

    #[test]
    fn a_multi_load_group_loads_only_in_coop() {
        assert_eq!(loaded_in(WorldMode::Single, "load_strategy = 2"), [1]);
        assert_eq!(loaded_in(WorldMode::Multi, "load_strategy = 2"), [1, 4]);
    }

    #[test]
    fn a_group_with_a_world_level_limit_activity_still_loads() {
        let groups = [(1, NEAR, PLAIN), (4, NEAR, EMPTY)];
        let keys = [(4, "rely_start_world_level_limit_activity_id = 5")];
        let (mut harness, scene) = harness(&groups, &keys, GroupLoadConfig::default());
        harness.enter(OWNER, scene, NEAR);
        harness.tick();
        assert_eq!(loaded(&harness, scene), [1, 4]);
    }

    #[test]
    fn a_group_a_met_cond_of_the_owner_forbids_does_not_load() {
        let groups = [(1, NEAR, PLAIN), (4, NEAR, EMPTY), (5, NEAR, EMPTY)];
        let (mut harness, scene) = harness(&groups, &[], GroupLoadConfig::default());
        harness.world.insert_resource(ActivityGroupGate {
            forbidding: [(GroupId(4), vec![6, 7]), (GroupId(5), vec![6])].into(),
            cond_met: |world, player, cond| {
                cond == 7
                    && world
                        .get::<PlayerUid>(player)
                        .is_some_and(|uid| uid.0 == OWNER)
            },
            activities: HashSet::new(),
            activity_open: |_, _, _| false,
        });

        harness.enter(OWNER, scene, NEAR);
        harness.tick();
        assert_eq!(loaded(&harness, scene), [1, 5]);
    }

    #[test]
    fn a_met_cond_of_a_guest_does_not_forbid() {
        let groups = [(1, NEAR, PLAIN), (4, NEAR, EMPTY)];
        let (mut harness, scene) = harness(&groups, &[], GroupLoadConfig::default());
        harness.world.insert_resource(ActivityGroupGate {
            forbidding: [(GroupId(4), vec![7])].into(),
            cond_met: |world, player, _| {
                world
                    .get::<PlayerUid>(player)
                    .is_some_and(|uid| uid.0 != OWNER)
            },
            activities: HashSet::new(),
            activity_open: |_, _, _| false,
        });

        let registry = harness.registry().clone();
        registry
            .restore_player(
                &mut harness.world,
                GUEST,
                &SaveEnvelope::default(),
                WorldRole::Guest,
            )
            .unwrap();
        harness.enter(OWNER, scene, NEAR);
        harness.enter(GUEST, scene, NEAR);
        harness.tick();
        assert_eq!(loaded(&harness, scene), [1, 4]);
    }

    fn guest_in_scene(groups: &[(u32, Vec3, &str)]) -> (Harness, Entity) {
        let (mut harness, scene) = harness(groups, &[], GroupLoadConfig::default());
        let registry = harness.registry().clone();
        registry
            .restore_player(
                &mut harness.world,
                GUEST,
                &SaveEnvelope::default(),
                WorldRole::Guest,
            )
            .unwrap();

        (harness, scene)
    }

    #[test]
    fn no_group_is_valid_while_the_scene_owner_does_not_exist() {
        let (mut harness, scene) = guest_in_scene(&[(1, NEAR, PLAIN)]);
        let owner = harness.player(OWNER);
        harness.world.despawn(owner);

        harness.enter(GUEST, scene, NEAR);
        harness.tick();

        assert!(loaded(&harness, scene).is_empty());
    }

    #[test]
    fn a_held_scene_owner_still_exists_for_the_group_load() {
        let (mut harness, scene) = guest_in_scene(&[(1, NEAR, PLAIN)]);
        let owner = harness.player(OWNER);
        harness.world.entity_mut(owner).insert(Disconnected);

        harness.enter(GUEST, scene, NEAR);
        harness.tick();

        assert_eq!(loaded(&harness, scene), [1]);
    }

    fn exec(action: NewActivityActionType, params: &[&str]) -> ActivityCondExec {
        ActivityCondExec {
            exec_type: TypeName::Known(action),
            param: params.iter().map(|param| (*param).to_owned()).collect(),
        }
    }

    #[test]
    fn only_a_forbid_group_meet_exec_holds_a_group_back() {
        let first = ActivityCondRow {
            cond_id: 10018,
            meet_exec: vec![
                exec(NewActivityActionType::ForbidGroup, &["133104474"]),
                exec(NewActivityActionType::ActiveGroup, &["301001003"]),
            ],
            expire_exec: vec![exec(NewActivityActionType::ForbidGroup, &["302002901"])],
            ..ActivityCondRow::default()
        };

        let second = ActivityCondRow {
            cond_id: 500103,
            meet_exec: vec![exec(
                NewActivityActionType::ForbidGroup,
                &["133104474", "133003151"],
            )],
            ..ActivityCondRow::default()
        };

        let forbidding = forbidding_conds(&[first, second]);

        let expected: HashMap<GroupId, Vec<u32>> = [
            (GroupId(133104474), vec![10018, 500103]),
            (GroupId(133003151), vec![500103]),
        ]
        .into();
        assert_eq!(forbidding, expected);
    }

    #[test]
    fn a_group_named_again_in_one_cond_keeps_its_first_mention() {
        let row = ActivityCondRow {
            cond_id: 6,
            meet_exec: vec![
                exec(NewActivityActionType::ActiveGroup, &["4"]),
                exec(NewActivityActionType::ForbidGroup, &["4", "5", "5"]),
            ],
            ..ActivityCondRow::default()
        };
        let forbidding = forbidding_conds(&[row]);
        let expected: HashMap<GroupId, Vec<u32>> = [(GroupId(5), vec![6])].into();
        assert_eq!(forbidding, expected);
    }

    #[test]
    fn a_group_outside_its_life_cycle_does_not_load() {
        let groups = [(1, NEAR, PLAIN), (4, NEAR, EMPTY)];
        let keys = [
            (1, "life_cycle = { { from = 0, to = 6 } }"),
            (4, "life_cycle = { { from = 20, to = 24 } }"),
        ];
        let (mut harness, scene) = harness(&groups, &keys, GroupLoadConfig::default());
        harness.enter(OWNER, scene, NEAR);
        harness.tick();
        assert_eq!(loaded(&harness, scene), [1]);
    }

    #[test]
    fn a_weathers_group_loads_only_where_the_climate_is_listed() {
        let outside = Vec3::new(450.0, 0.0, 150.0);
        let groups = [
            (1, NEAR, PLAIN),
            (4, NEAR, EMPTY),
            (5, NEAR, EMPTY),
            (6, outside, EMPTY),
        ];
        let keys = [
            (4, "weathers = { 0 }"),
            (5, "weathers = { 0, 3 }"),
            (6, "weathers = { 0 }"),
        ];
        let (mut harness, scene) = harness(&groups, &keys, GroupLoadConfig::default());
        harness.enter(OWNER, scene, NEAR);
        harness.tick();
        assert_eq!(loaded(&harness, scene), [1, 5]);
        harness.move_anchor(OWNER, outside);
        assert_eq!(loaded(&harness, scene), [1, 5, 6]);
    }

    #[test]
    fn a_vision_type_group_loads_only_while_a_scene_player_holds_its_type() {
        let groups = [(1, NEAR, PLAIN), (5, NEAR, EMPTY), (6, NEAR, EMPTY)];
        let keys = [
            (5, "vision_type = 9, is_load_by_vision_type = true"),
            (6, "vision_type = 9"),
        ];
        let (mut harness, scene) = harness(&groups, &keys, GroupLoadConfig::default());
        let player = harness.enter(OWNER, scene, NEAR);
        harness.tick();
        assert_eq!(loaded(&harness, scene), [1, 6]);

        add_group_vision_types(&mut harness.world, player, &BTreeSet::from([9]));
        reload_now(&mut harness.world, scene);
        assert_eq!(loaded(&harness, scene), [1, 5, 6]);
    }

    #[test]
    fn a_vision_type_change_alone_does_not_reload() {
        let groups = [(1, NEAR, PLAIN), (5, NEAR, EMPTY)];
        let keys = [(5, "vision_type = 9, is_load_by_vision_type = true")];
        let (mut harness, scene) = harness(&groups, &keys, GroupLoadConfig::default());
        let player = harness.enter(OWNER, scene, NEAR);
        harness.tick();

        add_group_vision_types(&mut harness.world, player, &BTreeSet::from([9]));
        harness.tick();
        assert_eq!(loaded(&harness, scene), [1]);
    }

    #[test]
    fn a_registered_dynamic_group_unloads_out_of_range_after_the_delay() {
        let (mut harness, scene) = harness(
            &[(3, NEAR, PLAIN)],
            &[(3, "dynamic_load = true")],
            GroupLoadConfig::default(),
        );
        harness.enter(OWNER, scene, NEAR);
        harness.tick();
        register_dynamic_group(&mut harness.world, OWNER, BIG_WORLD, GroupId(3), 0).unwrap();
        harness.settle();
        assert_eq!(loaded(&harness, scene), [3]);
        harness.move_anchor(OWNER, FAR);
        harness.advance(secs(12));
        assert!(loaded(&harness, scene).is_empty());
    }

    #[test]
    fn unload_passes_respect_the_per_pass_cap() {
        let config = GroupLoadConfig {
            max_unloads_per_pass: 1,
            ..GroupLoadConfig::default()
        };

        let groups = [(1, NEAR, PLAIN), (2, NEAR, EMPTY)];
        let (mut harness, scene) = harness(&groups, &[], config);
        harness.enter(OWNER, scene, NEAR);
        harness.tick();
        harness.move_anchor(OWNER, FAR);
        harness.advance(secs(11));
        assert_eq!(loaded(&harness, scene).len(), 1);
        harness.advance(secs(1));
        assert!(loaded(&harness, scene).is_empty());
    }

    const REFRESHED: &str = r#"
variables = {
    { config_id = 1, name = "x", value = 0 },
    { config_id = 2, name = "kept", value = 0, no_refresh = true },
}
init_config = { suite = 1 }
suites = { { rand_weight = 100 }, { rand_weight = 100 } }
"#;

    /// Group 1 saved in suite 2 with both variables at 5, a chest record and a trigger count.
    fn saved_in_suite_two() -> (Harness, Entity) {
        saved_in_suite_two_of(REFRESHED, &[])
    }

    fn saved_in_suite_two_of(script: &str, keys: &[(u32, &str)]) -> (Harness, Entity) {
        let groups = [(1, NEAR, script)];
        let (mut harness, scene) = harness(&groups, keys, GroupLoadConfig::default());
        let group = harness.load(scene, 1);
        set_suite(&mut harness.world, group, 2, ChestRecords::Keep).unwrap();
        harness.settle();
        set_variable(&mut harness.world, group, "x", 5).unwrap();
        set_variable(&mut harness.world, group, "kept", 5).unwrap();
        let mut records = harness.world.get_mut::<GroupRecords>(group).unwrap();
        records.opened_chests.insert(ConfigId(9));
        records.trigger_counts.insert(ConfigId(3), 1);

        unload_group(&mut harness.world, group, UnloadReason::OutOfRange);
        harness.settle();

        (harness, scene)
    }

    fn assert_cleaned(harness: &Harness, group: Entity) {
        assert_eq!(variable(&harness.world, group, "x"), Some(0));
        assert_eq!(variable(&harness.world, group, "kept"), Some(5));
        let records = harness.world.get::<GroupRecords>(group).unwrap();
        assert!(records.opened_chests.is_empty());
        assert!(records.trigger_counts.is_empty());
    }

    fn target_suite_one(world: &mut World, group: Entity) {
        world.get_mut::<SuiteState>(group).unwrap().target = 1;
    }

    #[test]
    fn a_load_that_picks_another_suite_cleans_the_saved_state() {
        let (mut harness, scene) = saved_in_suite_two_of(REFRESHED, &EVERY_FIVE_MINUTES);
        harness.advance(secs(301));
        let mut hooks = harness.world.resource_mut::<GroupLoadHooks>();
        hooks.restored.push(target_suite_one);

        let group = harness.load(scene, 1);
        assert_eq!(harness.world.get::<SuiteState>(group).unwrap().main, 1);
        assert_cleaned(&harness, group);
    }

    #[test]
    fn a_target_inside_the_refresh_period_keeps_the_saved_suite_and_its_last_refresh() {
        let (mut harness, scene) = saved_in_suite_two_of(REFRESHED, &EVERY_FIVE_MINUTES);
        let last_refresh = harness.world.resource::<WallClock>().now();
        harness.advance(secs(299));
        let mut hooks = harness.world.resource_mut::<GroupLoadHooks>();
        hooks.restored.push(target_suite_one);

        let group = harness.load(scene, 1);

        let state = harness.world.get::<SuiteState>(group).unwrap();
        assert_eq!((state.main, state.target), (2, 1));
        assert_eq!(variable(&harness.world, group, "x"), Some(5));
        let records = harness.world.get::<GroupRecords>(group).unwrap();
        assert_eq!(records.last_refresh, last_refresh);
    }

    fn lose_the_saved_suite(world: &mut World, group: Entity) {
        world.get_mut::<SuiteState>(group).unwrap().main = 5;
    }

    #[test]
    fn a_saved_suite_the_script_lacks_loads_no_suite_and_cleans_the_saved_state() {
        let (mut harness, scene) = saved_in_suite_two();
        let mut hooks = harness.world.resource_mut::<GroupLoadHooks>();
        hooks.restored.push(lose_the_saved_suite);

        let group = harness.load(scene, 1);
        assert_eq!(harness.world.get::<SuiteState>(group).unwrap().main, 0);
        assert_cleaned(&harness, group);
    }

    /// Policy 1 of the test pack: `REFRESH_INTERVAL` every 300 s.
    const EVERY_FIVE_MINUTES: [(u32, &str); 1] = [(1, "refresh_id = 1")];

    const BANNED: &str = r#"
variables = {
    { config_id = 1, name = "x", value = 0 },
    { config_id = 2, name = "kept", value = 0, no_refresh = true },
}
init_config = { suite = 1 }
suites = { { rand_weight = 100 }, { rand_weight = 100, ban_refresh = true } }
"#;

    #[test]
    fn a_saved_suite_past_its_refresh_period_is_picked_again_and_cleaned() {
        let (mut harness, scene) = saved_in_suite_two_of(REFRESHED, &EVERY_FIVE_MINUTES);
        harness.advance(secs(301));

        let group = harness.load(scene, 1);

        assert_eq!(harness.world.get::<SuiteState>(group).unwrap().main, 1);
        assert_cleaned(&harness, group);
        let now = harness.world.resource::<WallClock>().now();
        assert_eq!(
            harness
                .world
                .get::<GroupRecords>(group)
                .unwrap()
                .last_refresh,
            now
        );
    }

    const ONEOFF_LOOT: &str = r#"
gadgets = {
    { config_id = 1, gadget_id = 1, pos = { x = 150, y = 0, z = 150 }, level = 1, isOneoff = true },
    { config_id = 2, gadget_id = 1, pos = { x = 150, y = 0, z = 150 }, level = 1, isOneoff = true },
    { config_id = 3, gadget_id = 1, pos = { x = 150, y = 0, z = 150 }, level = 1 },
    { config_id = 4, gadget_id = 1, pos = { x = 150, y = 0, z = 150 }, level = 1, isOneoff = true },
}
init_config = { suite = 1 }
suites = { { gadgets = { 1, 2, 3, 4 }, rand_weight = 100 } }
"#;

    /// Refreshes a save with chests 1 and 3 opened, 2 picked and 4 removed by a script.
    ///
    /// Answers its one-off records.
    fn oneoffs_of_an_old_save(entry: &str) -> Vec<u32> {
        let groups = [(1, NEAR, ONEOFF_LOOT)];
        let (mut harness, scene) = harness(&groups, &[(1, entry)], GroupLoadConfig::default());
        let group = harness.load(scene, 1);
        let now = harness.world.resource::<WallClock>().now();
        let mut records = harness.world.get_mut::<GroupRecords>(group).unwrap();
        records.opened_chests.extend([ConfigId(1), ConfigId(3)]);
        records.gather_refresh.insert(ConfigId(2), now);
        let gone = [1, 2, 3, 4].map(|config| (MemberKind::Gadget, ConfigId(config)));
        records.dead.extend(gone);
        unload_group(&mut harness.world, group, UnloadReason::OutOfRange);
        harness.settle();
        harness.advance(secs(301));

        let group = harness.load(scene, 1);

        let records = harness.world.get::<GroupRecords>(group).unwrap();
        assert!(records.dead.is_empty() && records.opened_chests.is_empty());
        let oneoffs = records.oneoff_dead.keys();

        oneoffs.map(|(_, config)| config.0).collect()
    }

    #[test]
    fn a_refresh_keeps_loot_taken_before_its_script_said_oneoff() {
        assert_eq!(oneoffs_of_an_old_save("refresh_id = 1"), [1, 2]);
    }

    #[test]
    fn an_old_save_recovers_no_oneoffs_where_the_entry_version_forgets_them() {
        let entry = "refresh_id = 1, \
            is_replaceable = { value = true, version = 1, new_bin_only = false }";
        assert!(oneoffs_of_an_old_save(entry).is_empty());
    }

    #[test]
    fn last_refresh_reads_the_loaded_group_then_the_saved_bin_then_zero() {
        let (mut harness, scene) = saved_in_suite_two_of(REFRESHED, &EVERY_FIVE_MINUTES);
        let saved_at = harness.world.resource::<WallClock>().now();
        assert_eq!(
            last_refresh(&harness.world, BIG_WORLD, GroupId(1)),
            saved_at
        );
        assert_eq!(
            last_refresh(&harness.world, BIG_WORLD, GroupId(99)),
            UnixMillis(0)
        );

        harness.advance(secs(301));
        harness.load(scene, 1);

        let now = harness.world.resource::<WallClock>().now();
        assert_eq!(last_refresh(&harness.world, BIG_WORLD, GroupId(1)), now);
    }

    #[test]
    fn a_saved_suite_inside_its_refresh_period_is_kept() {
        let (mut harness, scene) = saved_in_suite_two_of(REFRESHED, &EVERY_FIVE_MINUTES);
        harness.advance(secs(299));

        let group = harness.load(scene, 1);

        assert_eq!(harness.world.get::<SuiteState>(group).unwrap().main, 2);
        assert_eq!(variable(&harness.world, group, "x"), Some(5));
    }

    #[test]
    fn a_ban_refresh_suite_outlives_its_refresh_period() {
        let (mut harness, scene) = saved_in_suite_two_of(BANNED, &EVERY_FIVE_MINUTES);
        harness.advance(secs(301));

        let group = harness.load(scene, 1);

        assert_eq!(harness.world.get::<SuiteState>(group).unwrap().main, 2);
        assert_eq!(variable(&harness.world, group, "x"), Some(5));
    }

    #[test]
    fn a_refresh_id_without_a_policy_row_never_expires() {
        let keys = [(1, "refresh_id = 999")];
        let (mut harness, scene) = saved_in_suite_two_of(REFRESHED, &keys);
        harness.advance(secs(301));

        let group = harness.load(scene, 1);

        assert_eq!(harness.world.get::<SuiteState>(group).unwrap().main, 2);
    }

    const WORLD_BOSS: &str = r#"
variables = {
    { config_id = 1, name = "x", value = 0 },
    { config_id = 2, name = "kept", value = 0, no_refresh = true },
}
gadgets = {
    { config_id = 1, gadget_id = 1, pos = { x = 150, y = 0, z = 150 },
      boss_chest = { monster_config_id = 2, resin = 40, life_time = 600, take_num = 100 } },
}
init_config = { suite = 1 }
suites = { { rand_weight = 100 }, { rand_weight = 100 } }
"#;

    #[test]
    fn a_world_boss_group_reloads_refreshed_after_ten_seconds_whatever_its_policy_says() {
        for keys in [&EVERY_FIVE_MINUTES[..], &[]] {
            let (mut harness, scene) = saved_in_suite_two_of(WORLD_BOSS, keys);
            harness.advance(secs(10));

            let group = harness.load(scene, 1);

            assert_eq!(harness.world.get::<SuiteState>(group).unwrap().main, 1);
        }
    }

    #[test]
    fn a_world_boss_group_reloaded_sooner_keeps_its_suite() {
        let (mut harness, scene) = saved_in_suite_two_of(WORLD_BOSS, &EVERY_FIVE_MINUTES);
        harness.advance(secs(9));

        let group = harness.load(scene, 1);

        assert_eq!(harness.world.get::<SuiteState>(group).unwrap().main, 2);
    }

    const LOAD_PARAM: &str = r#"
variables = {
    { config_id = 1, name = "x", value = 0 },
    { config_id = 2, name = "kept", value = 0, no_refresh = true },
}
triggers = {
    { config_id = 1, name = "loaded", event = EventType.EVENT_GROUP_LOAD, source = "", action = "action_loaded", trigger_count = 0 },
}
init_config = { suite = 1 }
suites = { { triggers = { "loaded" }, rand_weight = 100 }, { triggers = { "loaded" }, rand_weight = 100 } }
function action_loaded(context, evt) Record(context, "loaded " .. evt.param1) end
"#;

    #[test]
    fn a_load_past_the_refresh_period_raises_group_load_with_param1_set() {
        let (mut harness, scene) = saved_in_suite_two_of(LOAD_PARAM, &EVERY_FIVE_MINUTES);
        harness.advance(secs(301));
        harness.log();

        harness.load(scene, 1);
        assert_eq!(harness.log(), ["1 loaded 1"]);
    }

    #[test]
    fn a_load_inside_the_refresh_period_raises_group_load_with_param1_clear() {
        let (mut harness, scene) = saved_in_suite_two_of(LOAD_PARAM, &EVERY_FIVE_MINUTES);
        harness.advance(secs(299));
        harness.log();

        harness.load(scene, 1);
        assert_eq!(harness.log(), ["1 loaded 0"]);
    }

    #[test]
    fn a_load_that_keeps_the_saved_suite_keeps_the_saved_state() {
        let (mut harness, scene) = saved_in_suite_two();
        let group = harness.load(scene, 1);
        assert_eq!(variable(&harness.world, group, "x"), Some(5));
        let records = harness.world.get::<GroupRecords>(group).unwrap();
        assert!(records.opened_chests.contains(&ConfigId(9)));
    }

    /// Group 133301038's two load triggers.
    ///
    /// Its boss library's refreshes to the init suite.
    const END_SUITE_LOAD: &str = r#"
triggers = {
    { config_id = 1038004, name = "GROUP_LOAD_38004", event = EventType.EVENT_GROUP_LOAD, source = "", condition = "", action = "action_EVENT_GROUP_LOAD_38004", trigger_count = 0 },
    { config_id = 50000001, name = "tri_BossBattleInit", event = EventType.EVENT_GROUP_LOAD, source = "", condition = "", action = "action_BossBattleInit", trigger_count = 0 },
}
init_config = { suite = 1, end_suite = 6, rand_suite = false }
suites = {
    { triggers = { "tri_BossBattleInit" }, rand_weight = 100 },
    { rand_weight = 100 },
    { rand_weight = 100 },
    { rand_weight = 100 },
    { rand_weight = 100 },
    { triggers = { "GROUP_LOAD_38004" }, rand_weight = 100 },
}
function action_EVENT_GROUP_LOAD_38004(context, evt) Record(context, "end suite") return 0 end
function action_BossBattleInit(context, evt) Record(context, "init") SetSuite(context, 1) return 0 end
"#;

    fn reloaded(harness: &mut Harness, scene: Entity, group: Entity) -> Entity {
        unload_group(&mut harness.world, group, UnloadReason::Gm);
        harness.settle();
        harness.log();

        harness.load(scene, 1)
    }

    #[test]
    fn a_gm_refresh_to_the_end_suite_runs_its_load_trigger_on_the_next_load() {
        let groups = [(1, NEAR, END_SUITE_LOAD)];
        let (mut harness, scene) = harness(&groups, &[], GroupLoadConfig::default());
        let group = harness.load(scene, 1);
        assert_eq!(harness.log(), ["1 init"]);

        let request = RefreshRequest {
            suite: SuiteRef::Index(6),
            exclude_current: false,
            chest_records: ChestRecords::Clear,
        };

        refresh(&mut harness.world, group, request).unwrap();
        harness.settle();
        let group = reloaded(&mut harness, scene, group);

        assert_eq!(harness.log(), ["1 end suite"]);
        assert_eq!(harness.world.get::<SuiteState>(group).unwrap().main, 6);
    }

    #[test]
    fn an_extra_end_suite_runs_its_load_trigger_before_the_init_suites_refresh() {
        let groups = [(1, NEAR, END_SUITE_LOAD)];
        let (mut harness, scene) = harness(&groups, &[], GroupLoadConfig::default());
        let group = harness.load(scene, 1);
        add_extra_suite(&mut harness.world, group, 6).unwrap();
        harness.settle();

        let group = reloaded(&mut harness, scene, group);

        assert_eq!(harness.log(), ["1 end suite", "1 init"]);
        assert_eq!(harness.world.get::<SuiteState>(group).unwrap().main, 1);
    }
}
