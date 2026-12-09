//! Random tasks and random quests met while roaming a big world scene.

use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::props::level;
use open_shen_player_quest::event::ParentQuestStateChanged;
use open_shen_player_quest::random;
use open_shen_player_quest::random::task::{Payee, RandTaskHooks, reward};
use open_shen_player_quest::state::ParentQuestState;
use open_shen_player_watcher::{WatcherEvent, feed};
use open_shen_proto::game::remove_rand_task_info_notify::FinishReason;
use open_shen_proto::game::{AddRandTaskInfoNotify, RemoveRandTaskInfoNotify, Vector};
use open_shen_resources::{
    ConstValues, EnvironmentZone, ResourcePack, ZONE_RAND_QUEST, ZONE_RAND_TASK,
};
use open_shen_types::{DropId, GroupId, MainQuestId, SceneId, Uid, Vec3};
use open_shen_world_combat::StaminaHooks;
use open_shen_world_group::group::dynamic::{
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
const QUEST: &str = "CONST_VALUE_RAND_TASK_QEST_PARAM";

/// A scene is checked at most once in this interval.
const CHECK_EVERY: Duration = Duration::from_secs(5);

/// Wait before the next try after a refused spot.
const REFUSED_SPOT_S: u32 = 30;

/// Read from three const rows.
///
/// Which slot feeds which field is an assumption.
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
    /// `REFRESH`: num, min cd, max cd, weight, destroy dist, reward cap. `COMP`: comp num, open
    /// level, min dist. `POINT`: point min and max dist.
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

/// Read from the `QUEST` const row.
///
/// The slot order is an assumption, like `REFRESH`'s.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct RandQuestRules {
    pub quest_num: u32,
    pub cd_s: u32,
    /// The entrance of a zone listing none.
    pub entrance_id: u32,
    /// The `RandTaskRewardConfigData` row a finished random quest drops from.
    pub reward_id: u32,
}

impl RandQuestRules {
    /// `QUEST`: quest num, cd, entrance, reward id (1, 3600, 102, 1000 in 7.2).
    pub(crate) fn from_const_values(values: &ConstValues) -> Option<Self> {
        let quest = |slot| values.u32_at(QUEST, slot);

        Some(Self {
            quest_num: quest(0)?,
            cd_s: quest(1)?,
            entrance_id: quest(2)?,
            reward_id: quest(3)?,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct RandQuestInfo {
    zone_level: u32,
    parent: MainQuestId,
    template_id: MainQuestId,
}

/// `group` is `None` when no pattern group could be created.
#[derive(Clone, Copy, Debug, PartialEq)]
struct RandTaskInfo {
    rand_task_id: u32,
    zone_level: u32,
    group: Option<GroupId>,
    uid: Uid,
    pos: Vec3,
}

/// A big world scene's random tasks and refresh clock, never saved.
#[derive(Component, Clone, Debug, Default)]
pub(crate) struct RandTaskEncounter {
    tasks: Vec<RandTaskInfo>,
    /// The owner's random parents, dropped by a relog.
    quests: Vec<RandQuestInfo>,
    last_pos: Option<Vec3>,
    /// Groups of finished or cleared tasks, removed once every avatar is far from them.
    leftover_groups: Vec<GroupId>,
    next_refresh_s: u64,
    last_zone_level: u32,
}

/// Replaces the refresh time when it has passed or the new one is sooner.
fn next_refresh(now_s: u64, current_s: u64, cd_s: u32) -> u64 {
    let next = now_s + u64::from(cd_s);
    if now_s > current_s || next < current_s {
        next
    } else {
        current_s
    }
}

/// The first possible point in the ring around the avatar.
///
/// A zone without possible points uses the avatar's own spot.
fn task_pos(zone: &EnvironmentZone, avatar: Vec3, rules: &RandTaskRules) -> Option<Vec3> {
    if !zone.choose_possible_point || zone.possible_points.is_empty() {
        return Some(avatar);
    }

    let (min, max) = (rules.point_min_dist_m, rules.point_max_dist_m);

    zone.possible_points.iter().copied().find(|point| {
        // The distance is truncated to whole meters before comparing.
        let dist = (*point - avatar).length() as u32;
        min < dist && dist < max
    })
}

/// The zone's possible point nearest the avatar.
///
/// A zone without points has none.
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

/// The encounter bit the zone and the world both allow.
///
/// A zone allowing both is rolled against `weight`.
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

/// Whether a task or quest slot is free and the comp is not full.
fn has_slot(rules: &RandTaskRules, quest_num: u32, tasks: u32, quests: u32) -> bool {
    let remain = rules.task_num.saturating_sub(tasks) + quest_num.saturating_sub(quests);
    remain > 0 && tasks + quests < rules.comp_max_num
}

/// One of the zone's entrances, else the const's.
fn quest_entrance(entrances: &[u32], fallback: u32, below: &mut dyn FnMut(u32) -> u32) -> u32 {
    match u32::try_from(entrances.len()) {
        Ok(count) if count > 0 => entrances[below(count) as usize],
        _ => fallback,
    }
}

/// True when no avatar is within `dist_m` of `at`.
fn far_from_all(at: Vec3, avatars: &[Vec3], dist_m: u32) -> bool {
    avatars
        .iter()
        .all(|avatar| (*avatar - at).length() >= dist_m as f32)
}

pub(in crate::seam) fn register(r: &mut Registrar) {
    r.init_world(|world, _| start(world));
    r.on_event(rand_quest_ended);
}

fn start(world: &mut World) {
    let data = world.resource::<GameData>().0.clone();
    let Some(rules) = RandTaskRules::from_const_values(&data.item().const_values) else {
        debug!("no readable {REFRESH}, {COMP} and {POINT}, so no random task spawns");
        return;
    };

    world.insert_resource(rules);
    match RandQuestRules::from_const_values(&data.item().const_values) {
        Some(quest_rules) => world.insert_resource(quest_rules),
        None => debug!("no readable {QUEST}, so no random quest is met"),
    }

    world.insert_resource(RandTaskHooks { finish: Some(finish_from_script) });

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
    let mut scenes: Vec<(SceneId, Entity)> = roots
        .iter(world)
        .filter(|(_, root)| root.kind == SceneKind::BigWorld)
        .map(|(scene, root)| (root.id, scene))
        .collect();
    // Each scene draws from the one world RNG, so the draws follow this order.
    scenes.sort_unstable();
    for (_, scene) in scenes {
        check_scene(world, scene);
    }
}

/// Checks one scene for a random task or quest to meet.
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

    // A world with guests meets random tasks only.
    let with_guests = world.resource::<PlayerIndex>().len() > 1;
    if with_guests {
        clear_quests(world, scene);
    }

    if !refresh_due(world, scene, &rules) {
        return;
    }

    let zone_type = if with_guests {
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
        ZONE_RAND_QUEST => enter_quest_zone(world, scene, player, zone),
        _ => {}
    }
}

/// Whether the scene has a free task or quest slot and its refresh time has come.
fn refresh_due(world: &World, scene: Entity, rules: &RandTaskRules) -> bool {
    let held = world
        .get::<RandTaskEncounter>(scene)
        .cloned()
        .unwrap_or_default();
    let quest_num = world
        .get_resource::<RandQuestRules>()
        .map_or(0, |quest_rules| quest_rules.quest_num);
    let (tasks, quests) = (held.tasks.len() as u32, held.quests.len() as u32);
    if !has_slot(rules, quest_num, tasks, quests) {
        return false;
    }

    let now_s = world.resource::<WallClock>().now().as_secs();

    held.next_refresh_s != 0 && now_s >= held.next_refresh_s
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

/// The first player out of monster alert, levelled enough and in a zone of the type.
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

/// Meets a random task in the zone, unless the scene is full or the spot is refused.
fn enter_zone(
    world: &mut World,
    scene: Entity,
    player: Entity,
    avatar: Vec3,
    zone: &EnvironmentZone,
    rules: &RandTaskRules,
) {
    let data = world.resource::<GameData>().0.clone();
    let held_tasks = world
        .get::<RandTaskEncounter>(scene)
        .map_or(0, |held| held.tasks.len() as u32);
    if held_tasks >= rules.task_num {
        return;
    }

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

    if is_near_known(&held, pos, rules.min_dist_m) {
        delay_refresh(world, scene, REFUSED_SPOT_S);
        return;
    }

    start_task(world, scene, player, rand_task_id, zone, pos, rules);
}

/// Whether `pos` is within `min_dist_m` of a held task or of the last spot used.
fn is_near_known(held: &RandTaskEncounter, pos: Vec3, min_dist_m: u32) -> bool {
    let min_dist = min_dist_m as f32;
    let near_task = held
        .tasks
        .iter()
        .any(|task| (task.pos - pos).length() < min_dist);
    let near_last = held
        .last_pos
        .is_some_and(|last| (last - pos).length() < min_dist);

    near_task || near_last
}

fn start_task(
    world: &mut World,
    scene: Entity,
    player: Entity,
    rand_task_id: u32,
    zone: &EnvironmentZone,
    pos: Vec3,
    rules: &RandTaskRules,
) {
    let data = world.resource::<GameData>().0.clone();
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

/// The owner meets one random parent quest.
fn enter_quest_zone(world: &mut World, scene: Entity, player: Entity, zone: &EnvironmentZone) {
    let Some(quest_rules) = world.get_resource::<RandQuestRules>().copied() else {
        return;
    };

    let owner = world.resource::<WorldState>().owner;
    if world.get::<PlayerUid>(player).map(|uid| uid.0) != Some(owner) {
        warn!("a random quest zone met by a guest of {owner}, skipped");
        return;
    }

    let held = world
        .get::<RandTaskEncounter>(scene)
        .map_or(0, |held| held.quests.len() as u32);
    if held >= quest_rules.quest_num {
        return;
    }

    let entrance_id = {
        let mut rng = world.resource_mut::<WorldRng>();
        let entrances = &zone.random_quest_entrance_ids;
        quest_entrance(entrances, quest_rules.entrance_id, &mut |n| rng.below(n))
    };

    let Some((parent, template_id)) = create_quest(world, player, entrance_id) else {
        delay_refresh(world, scene, REFUSED_SPOT_S);
        return;
    };

    let info = RandQuestInfo { zone_level: zone.level, parent, template_id };
    let count = world.get_mut::<RandTaskEncounter>(scene).map(|mut held| {
        held.quests.push(info);
        held.quests.len() as u32
    });

    debug!("random quest {parent} of template {template_id} met");
    if count.is_some_and(|count| count < quest_rules.quest_num) {
        delay_refresh(world, scene, quest_rules.cd_s);
    }
}

/// Accepts a rolled random quest, held back while a pattern it spawns has no script.
fn create_quest(
    world: &mut World,
    player: Entity,
    entrance_id: u32,
) -> Option<(MainQuestId, MainQuestId)> {
    let rolled = random::roll(world, player, entrance_id)?;
    let template_id = rolled.info().template_id;
    let missing: Vec<u32> = rolled
        .pattern_ids()
        .into_iter()
        .filter(|&pattern| !has_pattern(world, pattern))
        .collect();
    if !missing.is_empty() {
        debug!("random template {template_id} waits on pattern scripts {missing:?}");
        return None;
    }

    Some((random::accept(world, player, rolled), template_id))
}

/// Pays and clears a random parent quest that finished or failed.
fn rand_quest_ended(world: &mut World, event: &ParentQuestStateChanged) {
    if !random::is_random_parent(event.main_id) {
        return;
    }

    let succeeded = match event.state {
        ParentQuestState::Finished => true,
        ParentQuestState::Failed => false,
        _ => return,
    };

    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };

    let Some((scene, info)) = take_quest(world, event.main_id) else {
        return;
    };

    if succeeded {
        pay_quest(world, player, info.zone_level);
    }

    if let Some(quest_rules) = world.get_resource::<RandQuestRules>().copied() {
        delay_refresh(world, scene, quest_rules.cd_s);
    }

    random::fail_and_remove(world, player, info.parent);
}

/// Pays only the owner, under the rand task cap and without a watcher event.
fn pay_quest(world: &mut World, player: Entity, zone_level: u32) {
    let (Some(rules), Some(quest_rules)) = (
        world.get_resource::<RandTaskRules>().copied(),
        world.get_resource::<RandQuestRules>().copied(),
    ) else {
        return;
    };

    let data = world.resource::<GameData>().0.clone();
    let Some(drop_id) = data
        .quest()
        .rand_task
        .drop_id(quest_rules.reward_id, zone_level)
    else {
        warn!("random quest reward {} has no drop", quest_rules.reward_id);
        return;
    };

    reward(world, player, drop_id, rules.reward_max_num, Payee::Host);
}

/// Takes a random parent off the scene that met it.
fn take_quest(world: &mut World, parent: MainQuestId) -> Option<(Entity, RandQuestInfo)> {
    let mut encounters = world.query::<(Entity, &mut RandTaskEncounter)>();
    for (scene, mut held) in encounters.iter_mut(world) {
        if let Some(index) = held.quests.iter().position(|quest| quest.parent == parent) {
            return Some((scene, held.quests.remove(index)));
        }
    }

    None
}

/// Fails and removes every random parent quest.
fn clear_quests(world: &mut World, scene: Entity) {
    let owner = world.resource::<WorldState>().owner;
    let Some(player) = world.resource::<PlayerIndex>().get(owner) else {
        return;
    };

    let Some(mut held) = world.get_mut::<RandTaskEncounter>(scene) else {
        return;
    };

    if held.quests.is_empty() {
        return;
    }

    let quests = std::mem::take(&mut held.quests);

    for quest in &quests {
        random::fail_and_remove(world, player, quest.parent);
    }

    if let Some(quest_rules) = world.get_resource::<RandQuestRules>().copied() {
        delay_refresh(world, scene, quest_rules.cd_s);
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

/// Creates the task's pattern group at `pos`.
///
/// A failure keeps the task without a group.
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

    RandTaskInfo { rand_task_id, zone_level, group, uid, pos }
}

/// Removes tasks and leftover groups no avatar is near.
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

/// The position of a live pattern group.
fn group_pos(world: &World, scene: Entity, group: GroupId) -> Option<Vec3> {
    let key = GroupKey { scene, group };
    let entity = world.resource::<PatternGroupIndex>().get(key)?;

    world.get::<Group>(entity).map(|held| held.entry.pos)
}

/// The script's `FinishRandTask` past its checks.
///
/// `None` when no task of the id created the group.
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

/// Finishes the task and pays the scene on success.
///
/// Answers -1 for an unknown task.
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

/// Pays the whole scene, as the range of players around the task is unread.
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

/// Clears the scene's tasks, then meets one at the zone point nearest the player.
pub(crate) fn create_by_gm(
    world: &mut World,
    player: Entity,
    rand_task_id: u32,
) -> Result<(), String> {
    let data = world.resource::<GameData>().0.clone();
    if data.quest().rand_task.tasks.get(rand_task_id).is_none() {
        return Err(format!("No random task has the id {rand_task_id}."));
    }

    if !has_pattern(world, rand_task_id) {
        return Err(format!(
            "Random task {rand_task_id} has no script, so it cannot spawn."
        ));
    }

    let (scene, avatar, zone) = gm_zone(world, &data, player)?;
    let Some(pos) = nearest_pos(zone, avatar) else {
        delay_refresh(world, scene, REFUSED_SPOT_S);
        return Err("The random task zone here has no free point. Try again elsewhere.".into());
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
            "The group of random task {rand_task_id} failed to load."
        ));
    }

    if let Some(mut held) = world.get_mut::<RandTaskEncounter>(scene) {
        held.tasks.push(info);
    }
    notify_added(world, scene, &info);

    Ok(())
}

/// The player's scene and avatar position, and the random task zone they stand in.
fn gm_zone<'a>(
    world: &World,
    data: &'a ResourcePack,
    player: Entity,
) -> Result<(Entity, Vec3, &'a EnvironmentZone), String> {
    let presence = world
        .get::<ScenePresence>(player)
        .copied()
        .ok_or("The player is not in a scene. Try again once their scene has loaded.")?;
    if presence.kind != SceneKind::BigWorld {
        return Err("The player is not in the open world. Random tasks spawn only there.".into());
    }

    let scene = presence.scene;
    let avatar = current_avatar(world, player)
        .and_then(|avatar| world.get::<Transform>(avatar))
        .map(|at| at.pos)
        .ok_or("The player has no current avatar.")?;
    let scene_id = world
        .get::<SceneRoot>(scene)
        .map(|root| root.id)
        .ok_or("The player's scene is gone. Try again once it has loaded.")?;
    let area = world
        .get::<CurrentArea>(player)
        .map_or(0, |area| area.level1.0);
    let zone = data
        .scene()
        .environment_zones
        .get(&scene_id)
        .and_then(|zones| zones.find(area, avatar, ZONE_RAND_TASK))
        .ok_or("The player stands in no random task zone. Try again inside one.")?;

    Ok((scene, avatar, zone))
}

/// Every task leaves, its group kept as a leftover.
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

/// A new encounter starts with its refresh due at once.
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

/// The pattern exec's fallback revise level.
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
    send(world, Recipient::Scene { scene, except: None }, notify);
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
    send(world, Recipient::Scene { scene, except: None }, notify);
}

fn vector(at: Vec3) -> Vector {
    Vector { x: at.x, y: at.y, z: at.z, ..Vector::default() }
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
    fn the_quest_rules_read_the_quest_const_row() {
        let json = r#"[{"name": "CONST_VALUE_RAND_TASK_QEST_PARAM",
            "value": ["1", "3600", "102", "1000", "", ""]}]"#;
        let path = "ConstValueExcelConfigData.json";
        let values = ConstValues::from_rows(path, serde_json::from_str(json).unwrap()).unwrap();

        let read = RandQuestRules::from_const_values(&values);

        let expected = RandQuestRules {
            quest_num: 1,
            cd_s: 3600,
            entrance_id: 102,
            reward_id: 1000,
        };

        assert_eq!(read, Some(expected));
        assert_eq!(
            RandQuestRules::from_const_values(&ConstValues::default()),
            None
        );
    }

    #[test]
    fn a_random_quest_takes_a_slot_beside_the_tasks_under_the_comp_cap() {
        let mut rules = rules();
        rules.comp_max_num = 2;

        assert!(has_slot(&rules, 1, 0, 0));
        assert!(has_slot(&rules, 1, 1, 0));
        assert!(!has_slot(&rules, 1, 1, 1));
        assert!(!has_slot(&rules, 0, 1, 0));
        rules.comp_max_num = 1;
        assert!(!has_slot(&rules, 1, 1, 0));
    }

    #[test]
    fn a_zone_without_entrances_takes_the_const_entrance() {
        let mut last = |count| count - 1;

        assert_eq!(quest_entrance(&[101, 105], 102, &mut last), 105);
        assert_eq!(quest_entrance(&[], 102, &mut last), 102);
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
