//! Official `SceneEncounterComp` and `SceneEncounterRandTask`: random tasks met while roaming.

use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::props::level;
use open_shen_player_quest::rand_task::{Payee, RandTaskHooks, reward};
use open_shen_player_watcher::{WatcherEvent, feed};
use open_shen_proto::game::remove_rand_task_info_notify::FinishReason;
use open_shen_proto::game::{AddRandTaskInfoNotify, RemoveRandTaskInfoNotify, Vector};
use open_shen_resources::{
    ConstValues, EnvironmentZone, ResourcePack, ZONE_RAND_QUEST, ZONE_RAND_TASK,
};
use open_shen_types::{DropId, GroupId, Uid, Vec3};
use open_shen_world_combat::StaminaHooks;
use open_shen_world_group::dynamic::{
    PatternPlace, PatternScripts, create_pattern_group, remove_pattern_group,
};
use open_shen_world_group::group::{Group, GroupKey, PatternGroupIndex};
use open_shen_world_scene::area::CurrentArea;
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::entity::Transform;
use open_shen_world_scene::kind::SceneKind;
use open_shen_world_scene::scene::SceneRoot;
use open_shen_world_scene::team::current_avatar;
use open_shen_world_scene::world::WorldState;
use tracing::{debug, warn};

const REFRESH: &str = "CONST_VALUE_RAND_TASK_REFRESH_PARAM";
const COMP: &str = "CONST_VALUE_RAND_TASK_COMP_PARAM";
const POINT: &str = "CONST_VALUE_RAND_TASK_POINT_PARAM";

/// Official `onTimer` skips a call within 5 s of the last.
const CHECK_EVERY: Duration = Duration::from_secs(5);

/// Official's fixed wait after a refused spot (`updateNextRefreshTime(30)`).
const REFUSED_SPOT_S: u32 = 30;

/// Official's getters over three const rows; which slot feeds which getter is an assumption.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct RandTaskRules {
    pub task_num: u32,
    pub min_cd_s: u32,
    pub max_cd_s: u32,
    /// Percent of a two-bit zone's rolls that pick a random task over a random quest.
    pub weight: u32,
    pub destroy_dist_m: u32,
    pub reward_max_num: u32,
    pub comp_max_num: u32,
    pub open_player_level: u32,
    pub min_dist_m: u32,
    pub point_min_dist_m: u32,
    pub point_max_dist_m: u32,
}

impl RandTaskRules {
    /// `REFRESH`: num, min cd, max cd, weight, destroy dist, reward cap; `COMP`: comp num, open
    /// level, min dist; `POINT`: point min and max dist.
    pub(crate) fn from_const_values(values: &ConstValues) -> Option<Self> {
        let refresh = |slot| values.u32_at(REFRESH, slot);
        let comp = |slot| values.u32_at(COMP, slot);
        let point = |slot| values.u32_at(POINT, slot);

        Some(Self {
            task_num: refresh(0)?,
            min_cd_s: refresh(1)?,
            max_cd_s: refresh(2)?,
            weight: refresh(3)?,
            destroy_dist_m: refresh(4)?,
            reward_max_num: refresh(5)?,
            comp_max_num: comp(0)?,
            open_player_level: comp(1)?,
            min_dist_m: comp(2)?,
            point_min_dist_m: point(0)?,
            point_max_dist_m: point(1)?,
        })
    }
}

/// Official `RandTaskInfo`; `group` is `None` when official's `createPatternGroup` gave 0.
#[derive(Clone, Copy, Debug, PartialEq)]
struct RandTaskInfo {
    rand_task_id: u32,
    zone_level: u32,
    group: Option<GroupId>,
    uid: Uid,
    pos: Vec3,
}

/// On a big world scene: its random tasks and the refresh clock, never saved, as official.
#[derive(Component, Clone, Debug, Default)]
pub(crate) struct RandTaskEncounter {
    tasks: Vec<RandTaskInfo>,
    last_pos: Option<Vec3>,
    /// Groups of finished or cleared tasks, removed once every avatar is far from them.
    leftover_groups: Vec<GroupId>,
    next_refresh_s: u64,
    last_zone_level: u32,
}

/// Official `updateNextRefreshTime`: a passed time or a sooner one is replaced.
fn next_refresh(now_s: u64, current_s: u64, cd_s: u32) -> u64 {
    let next = now_s + u64::from(cd_s);
    if now_s > current_s || next < current_s {
        next
    } else {
        current_s
    }
}

/// Official `calcRandTaskPos`: the first possible point in the ring, else the avatar without one.
fn task_pos(zone: &EnvironmentZone, avatar: Vec3, rules: &RandTaskRules) -> Option<Vec3> {
    if !zone.choose_possible_point || zone.possible_points.is_empty() {
        return Some(avatar);
    }

    let (min, max) = (rules.point_min_dist_m, rules.point_max_dist_m);
    zone.possible_points.iter().copied().find(|point| {
        // Official truncates the distance to whole meters before comparing.
        let dist = (*point - avatar).length() as u32;
        min < dist && dist < max
    })
}

/// Official `getNearestRandTaskPos`; a zone without points has none.
fn nearest_pos(zone: &EnvironmentZone, avatar: Vec3) -> Option<Vec3> {
    if !zone.choose_possible_point {
        return None;
    }

    let mut nearest: Option<(u32, Vec3)> = None;
    for point in &zone.possible_points {
        let dist = (*point - avatar).length() as u32;
        if nearest.is_none_or(|(best, _)| dist < best) {
            nearest = Some((dist, *point));
        }
    }

    nearest.map(|(_, point)| point)
}

/// Official `selectEncounterType`: the bits both allow, a two-bit zone rolled against `weight`.
fn encounter_bit(zone_bits: u32, zone_type: u32, roll: u32, weight: u32) -> u32 {
    match zone_bits & zone_type {
        bits if bits == ZONE_RAND_TASK | ZONE_RAND_QUEST => {
            if roll < weight {
                ZONE_RAND_TASK
            } else {
                ZONE_RAND_QUEST
            }
        }
        ZONE_RAND_TASK => ZONE_RAND_TASK,
        ZONE_RAND_QUEST => ZONE_RAND_QUEST,
        _ => 0,
    }
}

/// Official's distance test: far means no avatar within `dist_m` of `at`.
fn far_from_all(at: Vec3, avatars: &[Vec3], dist_m: u32) -> bool {
    avatars
        .iter()
        .all(|avatar| (*avatar - at).length() >= dist_m as f32)
}

pub(super) fn register(r: &mut Registrar) {
    r.init_world(|world, _| start(world));
}

fn start(world: &mut World) {
    let data = world.resource::<GameData>().0.clone();
    let Some(rules) = RandTaskRules::from_const_values(&data.item().const_values) else {
        debug!("no readable {REFRESH}, {COMP} and {POINT}, so no random task spawns");
        return;
    };
    world.insert_resource(rules);
    world.insert_resource(RandTaskHooks {
        finish: Some(finish_from_script),
    });

    let spec = TimerSpec {
        clock: Clock::Wall,
        delay: CHECK_EVERY,
        repeat: Repeat::Every(CHECK_EVERY),
        owner: world.resource::<WorldState>().root,
        callback: on_check,
        payload: 0,
    };
    if let Err(error) = schedule(world, spec) {
        warn!("random task check not scheduled, none spawn: {error}");
    }
}

fn on_check(world: &mut World, _: Fired) {
    let mut roots = world.query::<(Entity, &SceneRoot)>();
    let scenes: Vec<Entity> = roots
        .iter(world)
        .filter(|(_, root)| root.kind == SceneKind::BigWorld)
        .map(|(scene, _)| scene)
        .collect();
    for scene in scenes {
        check_scene(world, scene);
    }
}

/// Official `SceneEncounterComp::onTimer` for one scene.
fn check_scene(world: &mut World, scene: Entity) {
    let Some(rules) = world.get_resource::<RandTaskRules>().copied() else {
        return;
    };
    let players = players_in(world, scene);
    if players.is_empty() {
        return;
    }
    let owner_uid = world.resource::<WorldState>().owner;
    let Some(owner) = world.resource::<PlayerIndex>().get(owner_uid) else {
        return;
    };
    if level(world, owner) < rules.open_player_level {
        return;
    }
    ensure_encounter(world, scene);
    destroy_remote(world, scene, &rules);

    let held = world
        .get::<RandTaskEncounter>(scene)
        .cloned()
        .unwrap_or_default();
    let count = held.tasks.len() as u32;
    // The random quest encounter is not built, so it holds no slot.
    if count >= rules.task_num || count >= rules.comp_max_num {
        return;
    }
    let now_s = world.resource::<WallClock>().now().as_secs();
    if held.next_refresh_s == 0 || now_s < held.next_refresh_s {
        return;
    }
    // Official `onWorldPlayerChange`: a world with guests meets random tasks only.
    let zone_type = if world.resource::<PlayerIndex>().len() > 1 {
        ZONE_RAND_TASK
    } else {
        ZONE_RAND_TASK | ZONE_RAND_QUEST
    };
    let data = world.resource::<GameData>().0.clone();
    let Some((player, avatar, zone)) =
        first_in_zone(world, &data, scene, &players, zone_type, &rules)
    else {
        return;
    };

    if let Some(mut held) = world.get_mut::<RandTaskEncounter>(scene) {
        held.last_zone_level = zone.level;
    }
    let roll = world.resource_mut::<WorldRng>().range(0..=100);
    match encounter_bit(zone.zone_bits, zone_type, roll, rules.weight) {
        ZONE_RAND_TASK => enter_zone(world, scene, player, avatar, zone, &rules),
        ZONE_RAND_QUEST => debug!("random quest encounter picked, which is not built"),
        _ => {}
    }
}

/// Every player in `scene` with a current avatar and its position, by uid.
fn players_in(world: &mut World, scene: Entity) -> Vec<(Entity, Vec3)> {
    let mut presences = world.query::<(Entity, &ScenePresence, &PlayerUid)>();
    let mut players: Vec<(Uid, Entity)> = presences
        .iter(world)
        .filter(|(_, presence, _)| presence.scene == scene)
        .map(|(player, _, uid)| (uid.0, player))
        .collect();
    players.sort();

    players
        .into_iter()
        .filter_map(|(_, player)| {
            let avatar = current_avatar(world, player)?;
            Some((player, world.get::<Transform>(avatar)?.pos))
        })
        .collect()
}

/// Official `onTimer`'s player scan: the first one out of alert, levelled, in a zone of the type.
fn first_in_zone<'a>(
    world: &World,
    data: &'a ResourcePack,
    scene: Entity,
    players: &[(Entity, Vec3)],
    zone_type: u32,
    rules: &RandTaskRules,
) -> Option<(Entity, Vec3, &'a EnvironmentZone)> {
    let scene_id = world.get::<SceneRoot>(scene)?.id;
    let zones = data.scene().environment_zones.get(&scene_id)?;
    let in_alert = world
        .get_resource::<StaminaHooks>()
        .and_then(|hooks| hooks.in_monster_alert);

    for &(player, avatar) in players {
        if in_alert.is_some_and(|in_alert| in_alert(world, player)) {
            continue;
        }
        if level(world, player) < rules.open_player_level {
            continue;
        }
        let area = world
            .get::<CurrentArea>(player)
            .map_or(0, |area| area.level1.0);
        if let Some(zone) = zones.find(area, avatar, zone_type) {
            return Some((player, avatar, zone));
        }
    }

    None
}

/// Official `SceneEncounterRandTask::onEnterEnvZone`.
fn enter_zone(
    world: &mut World,
    scene: Entity,
    player: Entity,
    avatar: Vec3,
    zone: &EnvironmentZone,
    rules: &RandTaskRules,
) {
    let data = world.resource::<GameData>().0.clone();
    let Some(rand_task_id) = pick_task(world, &data, zone) else {
        return;
    };
    if data.quest().rand_task.tasks.get(rand_task_id).is_none() {
        warn!("rand task {rand_task_id} of a zone has no row");
        return;
    }
    if !has_pattern(world, rand_task_id) {
        debug!("rand task {rand_task_id} has no pattern script, skipped");
        return;
    }
    let held = world
        .get::<RandTaskEncounter>(scene)
        .cloned()
        .unwrap_or_default();
    if held
        .tasks
        .iter()
        .any(|task| task.rand_task_id == rand_task_id)
    {
        return;
    }
    let Some(pos) = task_pos(zone, avatar, rules) else {
        delay_refresh(world, scene, REFUSED_SPOT_S);
        return;
    };
    let min_dist = rules.min_dist_m as f32;
    let near_task = held
        .tasks
        .iter()
        .any(|task| (task.pos - pos).length() < min_dist);
    let near_last = held
        .last_pos
        .is_some_and(|last| (last - pos).length() < min_dist);
    if near_task || near_last {
        delay_refresh(world, scene, REFUSED_SPOT_S);
        return;
    }

    let uid = world.get::<PlayerUid>(player).map_or(Uid(0), |uid| uid.0);
    let revise_level = data.quest().rand_task.revise_level(zone.level);
    let info = spawn(
        world,
        scene,
        rand_task_id,
        zone.level,
        revise_level,
        uid,
        pos,
    );
    let count = world.get_mut::<RandTaskEncounter>(scene).map(|mut held| {
        held.tasks.push(info);
        held.last_pos = Some(pos);
        held.tasks.len() as u32
    });
    notify_added(world, scene, &info);
    if count.is_some_and(|count| count < rules.task_num) {
        delay_refresh_random(world, scene, rules);
    }
}

fn pick_task(world: &mut World, data: &ResourcePack, zone: &EnvironmentZone) -> Option<u32> {
    let mut rng = world.resource_mut::<WorldRng>();
    if !zone.task_type.is_empty() {
        let tasks = &data.quest().rand_task;
        return tasks.task_of_content(&zone.task_type, |count| rng.below(count));
    }

    let count = u32::try_from(zone.task_ids.len())
        .ok()
        .filter(|&count| count > 0)?;
    zone.task_ids.get(rng.below(count) as usize).copied()
}

fn has_pattern(world: &World, rand_task_id: u32) -> bool {
    world
        .get_resource::<PatternScripts>()
        .is_some_and(|scripts| scripts.0.contains_key(&rand_task_id))
}

/// Official `createPatternGroup(rand_task_id, pos, revise_level, 0)`; a failure keeps the task.
fn spawn(
    world: &mut World,
    scene: Entity,
    rand_task_id: u32,
    zone_level: u32,
    revise_level: u32,
    uid: Uid,
    pos: Vec3,
) -> RandTaskInfo {
    let place = PatternPlace { pos, revise_level };
    let group = match create_pattern_group(world, scene, rand_task_id, 0, place) {
        Ok(group) => Some(group),
        Err(error) => {
            warn!("rand task {rand_task_id}: no pattern group: {error}");
            None
        }
    };

    RandTaskInfo {
        rand_task_id,
        zone_level,
        group,
        uid,
        pos,
    }
}

/// Official `destroyRemoteRandTask`: tasks and leftover groups no avatar is near go.
fn destroy_remote(world: &mut World, scene: Entity, rules: &RandTaskRules) {
    let avatars: Vec<Vec3> = players_in(world, scene)
        .into_iter()
        .map(|(_, pos)| pos)
        .collect();
    let Some(held) = world.get::<RandTaskEncounter>(scene).cloned() else {
        return;
    };

    let (remote, kept): (Vec<_>, Vec<_>) = held
        .tasks
        .iter()
        .partition(|task| far_from_all(task.pos, &avatars, rules.destroy_dist_m));
    let leftover: Vec<GroupId> = held
        .leftover_groups
        .iter()
        .copied()
        .filter(|group| match group_pos(world, scene, *group) {
            Some(at) => far_from_all(at, &avatars, rules.destroy_dist_m),
            None => true,
        })
        .collect();
    if remote.is_empty() && leftover.is_empty() {
        return;
    }

    if let Some(mut held) = world.get_mut::<RandTaskEncounter>(scene) {
        held.tasks = kept.into_iter().copied().collect();
        held.leftover_groups
            .retain(|group| !leftover.contains(group));
    }
    for task in &remote {
        if let Some(group) = task.group {
            remove_pattern_group(world, scene, group);
        }
        notify_removed(world, scene, task, false, FinishReason::DISTANCE);
        debug!("rand task {} removed by distance", task.rand_task_id);
    }
    for group in leftover {
        remove_pattern_group(world, scene, group);
    }
    if !remote.is_empty() {
        delay_refresh_random(world, scene, rules);
    }
}

/// Official `Group::getPosition` of a live pattern group.
fn group_pos(world: &World, scene: Entity, group: GroupId) -> Option<Vec3> {
    let key = GroupKey { scene, group };
    let entity = world.resource::<PatternGroupIndex>().get(key)?;
    world.get::<Group>(entity).map(|held| held.entry.pos)
}

/// 053's `FinishRandTask` past its checks: `None` when no task of the id created the group.
fn finish_from_script(
    world: &mut World,
    scene: Entity,
    group: GroupId,
    rand_task_id: u32,
    is_succ: bool,
) -> Option<i64> {
    let created = world.get::<RandTaskEncounter>(scene).is_some_and(|held| {
        held.tasks
            .iter()
            .any(|task| task.rand_task_id == rand_task_id && task.group == Some(group))
    });
    if !created {
        debug!("group {group} was not created by rand task {rand_task_id}");
        return None;
    }

    Some(finish(world, scene, rand_task_id, is_succ))
}

/// Official `SceneEncounterRandTask::finishRandTask`: -1 for an unknown task.
fn finish(world: &mut World, scene: Entity, rand_task_id: u32, is_succ: bool) -> i64 {
    let Some(rules) = world.get_resource::<RandTaskRules>().copied() else {
        return -1;
    };
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.quest().rand_task.tasks.get(rand_task_id) else {
        warn!("rand task {rand_task_id} has no row, not finished");
        return -1;
    };
    let Some(task) = take_task(world, scene, rand_task_id) else {
        return -1;
    };

    notify_removed(world, scene, &task, is_succ, FinishReason::FINISH);
    let drop_id = data.quest().rand_task.drop_id(row.reward, task.zone_level);
    if let Some(drop_id) = drop_id.filter(|_| is_succ) {
        pay(world, scene, drop_id, rules.reward_max_num);
    }
    delay_refresh_random(world, scene, &rules);

    0
}

/// Official pays the players around the task; that range is unread, so the whole scene is paid.
fn pay(world: &mut World, scene: Entity, drop_id: DropId, cap: u32) {
    let owner_uid = world.resource::<WorldState>().owner;
    for (player, _) in players_in(world, scene) {
        let host = world
            .get::<PlayerUid>(player)
            .is_some_and(|uid| uid.0 == owner_uid);
        let payee = if host { Payee::Host } else { Payee::Guest };
        if reward(world, player, drop_id, cap, payee) {
            feed(world, player, &WatcherEvent::RandTaskFinished);
        }
    }
}

/// Takes the task off the scene, its group left for `destroy_remote`.
fn take_task(world: &mut World, scene: Entity, rand_task_id: u32) -> Option<RandTaskInfo> {
    let mut held = world.get_mut::<RandTaskEncounter>(scene)?;
    let index = held
        .tasks
        .iter()
        .position(|task| task.rand_task_id == rand_task_id)?;
    let task = held.tasks.remove(index);
    held.leftover_groups.extend(task.group);

    Some(task)
}

/// Official `tryCreateRandTaskByGm`: clears the scene's tasks, then one at the nearest point.
pub(crate) fn create_by_gm(
    world: &mut World,
    player: Entity,
    rand_task_id: u32,
) -> Result<(), String> {
    let data = world.resource::<GameData>().0.clone();
    if data.quest().rand_task.tasks.get(rand_task_id).is_none() {
        return Err(format!("no rand task {rand_task_id}"));
    }
    if !has_pattern(world, rand_task_id) {
        return Err(format!("rand task {rand_task_id} has no pattern script"));
    }
    let presence = world
        .get::<ScenePresence>(player)
        .copied()
        .ok_or("the player is in no scene")?;
    if presence.kind != SceneKind::BigWorld {
        return Err("the player is not in a world scene".into());
    }
    let scene = presence.scene;
    let avatar = current_avatar(world, player)
        .and_then(|avatar| world.get::<Transform>(avatar))
        .map(|at| at.pos)
        .ok_or("the player has no current avatar")?;
    let scene_id = world
        .get::<SceneRoot>(scene)
        .map(|root| root.id)
        .ok_or("the player's scene is gone")?;
    let area = world
        .get::<CurrentArea>(player)
        .map_or(0, |area| area.level1.0);
    let zone = data
        .scene()
        .environment_zones
        .get(&scene_id)
        .and_then(|zones| zones.find(area, avatar, ZONE_RAND_TASK))
        .ok_or("no random task zone here")?;
    let Some(pos) = nearest_pos(zone, avatar) else {
        delay_refresh(world, scene, REFUSED_SPOT_S);
        return Err("the zone has no possible point".into());
    };

    ensure_encounter(world, scene);
    clear(world, scene);
    let uid = world.get::<PlayerUid>(player).map_or(Uid(0), |uid| uid.0);
    let revise_level = data.quest().rand_task.revise_level(zone.level);
    let info = spawn(
        world,
        scene,
        rand_task_id,
        zone.level,
        revise_level,
        uid,
        pos,
    );
    if info.group.is_none() {
        return Err(format!(
            "rand task {rand_task_id}: the pattern group failed"
        ));
    }
    if let Some(mut held) = world.get_mut::<RandTaskEncounter>(scene) {
        held.tasks.push(info);
    }
    notify_added(world, scene, &info);

    Ok(())
}

/// Official `SceneEncounterRandTask::clear`: every task leaves, its group kept as a leftover.
fn clear(world: &mut World, scene: Entity) {
    let Some(rules) = world.get_resource::<RandTaskRules>().copied() else {
        return;
    };
    let Some(mut held) = world.get_mut::<RandTaskEncounter>(scene) else {
        return;
    };
    if held.tasks.is_empty() {
        return;
    }
    let tasks = std::mem::take(&mut held.tasks);
    let groups = tasks.iter().filter_map(|task| task.group);
    held.leftover_groups.extend(groups);

    for task in &tasks {
        notify_removed(world, scene, task, false, FinishReason::CLEAR);
    }
    delay_refresh_random(world, scene, &rules);
}

/// Official's comp starts with its refresh due at once.
fn ensure_encounter(world: &mut World, scene: Entity) {
    if world.get::<RandTaskEncounter>(scene).is_some() {
        return;
    }

    let now_s = world.resource::<WallClock>().now().as_secs();
    let fresh = RandTaskEncounter {
        next_refresh_s: now_s,
        ..RandTaskEncounter::default()
    };
    world.entity_mut(scene).insert(fresh);
}

/// Official `getLastZoneLevel`, the pattern exec's fallback revise level.
pub(crate) fn last_zone_level(world: &World, scene: Entity) -> u32 {
    world
        .get::<RandTaskEncounter>(scene)
        .map_or(0, |held| held.last_zone_level)
}

fn delay_refresh(world: &mut World, scene: Entity, cd_s: u32) {
    let now_s = world.resource::<WallClock>().now().as_secs();
    if let Some(mut held) = world.get_mut::<RandTaskEncounter>(scene) {
        held.next_refresh_s = next_refresh(now_s, held.next_refresh_s, cd_s);
    }
}

fn delay_refresh_random(world: &mut World, scene: Entity, rules: &RandTaskRules) {
    let range = rules.min_cd_s.min(rules.max_cd_s)..=rules.max_cd_s;
    let cd_s = world.resource_mut::<WorldRng>().range(range);
    delay_refresh(world, scene, cd_s);
}

fn notify_added(world: &mut World, scene: Entity, task: &RandTaskInfo) {
    let notify = AddRandTaskInfoNotify {
        rand_task_id: task.rand_task_id,
        pos: Some(vector(task.pos)),
        ..AddRandTaskInfoNotify::default()
    };
    send(
        world,
        Recipient::Scene {
            scene,
            except: None,
        },
        notify,
    );
}

fn notify_removed(
    world: &mut World,
    scene: Entity,
    task: &RandTaskInfo,
    is_succ: bool,
    reason: FinishReason,
) {
    let notify = RemoveRandTaskInfoNotify {
        rand_task_id: task.rand_task_id,
        is_succ,
        reason,
        ..RemoveRandTaskInfoNotify::default()
    };
    send(
        world,
        Recipient::Scene {
            scene,
            except: None,
        },
        notify,
    );
}

fn vector(at: Vec3) -> Vector {
    Vector {
        x: at.x,
        y: at.y,
        z: at.z,
        ..Vector::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rules() -> RandTaskRules {
        RandTaskRules {
            task_num: 1,
            min_cd_s: 3600,
            max_cd_s: 7200,
            weight: 50,
            destroy_dist_m: 100,
            reward_max_num: 10,
            comp_max_num: 1,
            open_player_level: 14,
            min_dist_m: 60,
            point_min_dist_m: 40,
            point_max_dist_m: 80,
        }
    }

    fn zone(choose: bool, points: &[Vec3]) -> EnvironmentZone {
        EnvironmentZone {
            choose_possible_point: choose,
            possible_points: points.to_vec(),
            ..EnvironmentZone::default()
        }
    }

    #[test]
    fn the_rules_read_their_slots_of_the_three_rows() {
        let json = r#"[
            {"name": "CONST_VALUE_RAND_TASK_REFRESH_PARAM",
                "value": ["1", "3600", "7200", "50", "100", "10"]},
            {"name": "CONST_VALUE_RAND_TASK_COMP_PARAM", "value": ["1", "14", "60", "", "", ""]},
            {"name": "CONST_VALUE_RAND_TASK_POINT_PARAM", "value": ["40", "80", "", "", "", ""]}
        ]"#;
        let path = "ConstValueExcelConfigData.json";
        let values = ConstValues::from_rows(path, serde_json::from_str(json).unwrap()).unwrap();

        assert_eq!(RandTaskRules::from_const_values(&values), Some(rules()));
        let empty = ConstValues::default();
        assert_eq!(RandTaskRules::from_const_values(&empty), None);
    }

    #[test]
    fn a_task_takes_the_first_point_in_the_ring_or_the_avatar_without_points() {
        let avatar = Vec3::ZERO;
        let near = Vec3::new(30.0, 0.0, 0.0);
        let first = Vec3::new(0.0, 0.0, 50.0);
        let second = Vec3::new(70.0, 0.0, 0.0);
        let rules = rules();

        let picked = task_pos(&zone(true, &[near, first, second]), avatar, &rules);
        assert_eq!(picked, Some(first));
        assert_eq!(task_pos(&zone(true, &[near]), avatar, &rules), None);
        assert_eq!(
            task_pos(&zone(false, &[first]), avatar, &rules),
            Some(avatar)
        );
        assert_eq!(task_pos(&zone(true, &[]), avatar, &rules), Some(avatar));
    }

    #[test]
    fn the_gm_spot_is_the_nearest_point_and_none_without_points() {
        let points = [Vec3::new(50.0, 0.0, 0.0), Vec3::new(0.0, 0.0, 20.0)];

        assert_eq!(
            nearest_pos(&zone(true, &points), Vec3::ZERO),
            Some(points[1])
        );
        assert_eq!(nearest_pos(&zone(false, &points), Vec3::ZERO), None);
        assert_eq!(nearest_pos(&zone(true, &[]), Vec3::ZERO), None);
    }

    #[test]
    fn the_next_refresh_moves_only_when_passed_or_sooner() {
        assert_eq!(next_refresh(100, 50, 30), 130);
        assert_eq!(next_refresh(100, 200, 30), 130);
        assert_eq!(next_refresh(100, 120, 30), 120);
    }

    #[test]
    fn a_two_bit_zone_rolls_against_the_weight_and_guests_see_tasks_only() {
        let both = ZONE_RAND_TASK | ZONE_RAND_QUEST;

        assert_eq!(encounter_bit(both, both, 49, 50), ZONE_RAND_TASK);
        assert_eq!(encounter_bit(both, both, 50, 50), ZONE_RAND_QUEST);
        assert_eq!(encounter_bit(both, ZONE_RAND_TASK, 99, 50), ZONE_RAND_TASK);
        assert_eq!(encounter_bit(ZONE_RAND_QUEST, ZONE_RAND_TASK, 0, 50), 0);
    }

    #[test]
    fn a_task_is_remote_only_when_every_avatar_is_at_least_the_distance_away() {
        let at = Vec3::ZERO;
        let far = Vec3::new(100.0, 0.0, 0.0);
        let near = Vec3::new(99.0, 0.0, 0.0);

        assert!(far_from_all(at, &[far], 100));
        assert!(!far_from_all(at, &[far, near], 100));
        assert!(far_from_all(at, &[], 100));
    }
}
