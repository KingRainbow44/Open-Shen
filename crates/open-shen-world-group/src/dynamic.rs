use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use open_shen_ecs::prelude::*;
use open_shen_lua::{BlockGroupEntry, ChunkKey, GroupScript, Vm};
use open_shen_types::{GroupId, SceneId, Uid, Vec3};
use tracing::{debug, error, warn};

use crate::error::GroupError;
use crate::group::{Group, GroupIndex, GroupKey, GroupLife, GroupOrigin, PatternGroupIndex};
use crate::load::{
    GroupReload, UnloadReason, UnregisterCleared, clear_group_bin, load_group, reload_scene,
    unload_group,
};
use crate::persist::BlockStore;
use crate::scripts::SceneScripts;
use open_shen_world_scene::kind::SceneKind;
use open_shen_world_scene::scene::scene_entity;

/// Runtime only, as official: login hooks (quest rollbacks and starts, daily tasks) register again.
#[derive(Resource, Debug, Default)]
pub struct DynamicGroups(BTreeMap<(SceneId, GroupId), DynamicEntry>);

#[derive(Debug, Default)]
pub struct DynamicEntry {
    pub owners: BTreeSet<Uid>,
    pub revise_level: u32,
}

impl DynamicGroups {
    pub fn holds(&self, scene: SceneId, group: GroupId) -> bool {
        self.0.contains_key(&(scene, group))
    }

    pub(crate) fn in_scene(&self, scene: SceneId) -> impl Iterator<Item = GroupId> + '_ {
        let keys = self.0.keys().filter(move |(held, _)| *held == scene);
        keys.map(|(_, group)| *group)
    }

    pub(crate) fn revise_level(&self, scene: SceneId, group: GroupId) -> u32 {
        self.0
            .get(&(scene, group))
            .map_or(0, |entry| entry.revise_level)
    }
}

/// How an unregistered group that is still loaded goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unload {
    /// Official forced unload: it goes at once.
    Now,
    /// It stays loaded and valid until out of range, and no save keeps it.
    WhenOutOfRange,
}

/// Marks a `dynamic_load` group loadable and reloads its scene; anything else is skipped.
pub fn register_dynamic_group(
    world: &mut World,
    uid: Uid,
    scene: SceneId,
    group: GroupId,
    revise_level: u32,
) -> Result<(), GroupError> {
    if !is_dynamic_load(world, scene, group) {
        debug!("group {group} of scene {scene} is not dynamic_load, not registered");
        return Ok(());
    }
    if of_other_world(world, scene) {
        debug!("group {group} of scene {scene} belongs to the other world task, not registered");
        return Ok(());
    }

    let mut dynamic = world.resource_mut::<DynamicGroups>();
    // Official skips a duplicate, so the first revise level stays and nothing reloads.
    if let Some(entry) = dynamic.0.get_mut(&(scene, group)) {
        entry.owners.insert(uid);
        return Ok(());
    }
    let entry = DynamicEntry {
        owners: BTreeSet::from([uid]),
        revise_level,
    };
    dynamic.0.insert((scene, group), entry);
    debug!("group {group} of scene {scene} registered by {uid}");

    let Some(scene_entity) = scene_entity(world, scene) else {
        return Ok(());
    };
    let key = GroupKey {
        scene: scene_entity,
        group,
    };
    let left_for_range = world
        .resource::<GroupIndex>()
        .get(key)
        .filter(|loaded| world.get::<UnregisterCleared>(*loaded).is_some());
    if let Some(loaded) = left_for_range {
        unload_group(world, loaded, UnloadReason::Unregistered);
    }

    if let Some(record) = world.resource_mut::<GroupReload>().0.get_mut(&scene_entity) {
        record.requested = true;
    }
    reload_scene(world, scene_entity);

    Ok(())
}

/// Once no owner holds it, the group's save goes (official `clearGroupBin`).
pub fn unregister_dynamic_group(
    world: &mut World,
    uid: Uid,
    scene: SceneId,
    group: GroupId,
    unload: Unload,
) {
    if !is_dynamic_load(world, scene, group) {
        return;
    }
    let mut dynamic = world.resource_mut::<DynamicGroups>();
    if let Some(entry) = dynamic.0.get_mut(&(scene, group)) {
        entry.owners.remove(&uid);
        if !entry.owners.is_empty() {
            return;
        }
        dynamic.0.remove(&(scene, group));
    }
    // Official clears an unregistered `dynamic_load` group too: a login reset has no entry.
    clear_group_bin(world, scene, group);

    let Some(scene_entity) = scene_entity(world, scene) else {
        return;
    };
    let loaded = world.resource::<GroupIndex>().get(GroupKey {
        scene: scene_entity,
        group,
    });
    if let Some(loaded) = loaded {
        world.entity_mut(loaded).insert(UnregisterCleared);
        if unload == Unload::Now {
            unload_group(world, loaded, UnloadReason::Unregistered);
        }
    }

    // Official reloads only a forced unregister; the other waits for the next reload.
    if unload == Unload::Now {
        reload_scene(world, scene_entity);
    }
}

/// A home world's login replays its owner's big world registrations; official keeps those apart.
fn of_other_world(world: &World, scene: SceneId) -> bool {
    if scene_entity(world, scene).is_some() {
        return false;
    }
    let Some(row) = world.resource::<GameData>().0.scene().scenes.get(scene) else {
        return false;
    };
    let kind = SceneKind::from_type(scene, row.scene_type);
    kind.is_ok_and(|kind| kind.world_kind() != world.resource::<WorldOwner>().kind)
}

fn is_dynamic_load(world: &World, scene: SceneId, group: GroupId) -> bool {
    world
        .get_resource::<SceneScripts>()
        .and_then(|scripts| scripts.0.get(&scene)?.entries.get(&group))
        .is_some_and(|(_, entry)| entry.dynamic_load)
}

/// Official `afterPlayerLogin`: a saved `dynamic_load` group nobody registered loses its save.
pub fn clear_unregistered_dynamic_saves(world: &mut World) {
    let Some(scripts) = world.get_resource::<SceneScripts>() else {
        return;
    };
    let store = world.resource::<BlockStore>();
    let dynamic = world.resource::<DynamicGroups>();
    // By group id alone, as official `getSceneIdByGroupId`: a block save names no scene.
    let registered = |group: &GroupId| dynamic.0.keys().any(|(_, held)| held == group);

    let mut stale = Vec::new();
    for (scene, groups) in scripts.0.iter() {
        if of_other_world(world, *scene) {
            continue;
        }
        for (group, (block, entry)) in &groups.entries {
            let saved = store.group(*block, *group).is_some();
            if entry.dynamic_load && saved && !registered(group) {
                stale.push((*scene, *group));
            }
        }
    }

    for (scene, group) in stale {
        debug!("group {group} of scene {scene}: saved but not registered at login, cleared");
        clear_group_bin(world, scene, group);
    }
}

/// `PlayerPhase::Leaving`: a reused world starts the next login with none of the player's.
pub(crate) fn drop_registrations(world: &mut World, player: Entity) {
    let Some(&PlayerUid(uid)) = world.get::<PlayerUid>(player) else {
        return;
    };

    let mut dropped = BTreeSet::new();
    // Saves stay: the next login's cleanup drops the ones nobody registers again.
    world
        .resource_mut::<DynamicGroups>()
        .0
        .retain(|(scene, _), entry| {
            entry.owners.remove(&uid);
            let held = !entry.owners.is_empty();
            if !held {
                dropped.insert(*scene);
            }
            held
        });

    for scene in dropped {
        let Some(scene) = scene_entity(world, scene) else {
            continue;
        };
        if let Some(record) = world.resource_mut::<GroupReload>().0.get_mut(&scene) {
            record.requested = true;
        }
    }
}

/// 060's `RegisterDailyTaskGroups`: dynamic groups owned by the uid.
pub fn register_daily_task_groups(
    world: &mut World,
    uid: Uid,
    scene: SceneId,
    groups: &[GroupId],
    revise_level: u32,
) -> Result<(), GroupError> {
    for group in groups {
        register_dynamic_group(world, uid, scene, *group, revise_level)?;
    }
    Ok(())
}

pub fn unregister_daily_task_groups(
    world: &mut World,
    uid: Uid,
    scene: SceneId,
    groups: &[GroupId],
) {
    for group in groups {
        unregister_dynamic_group(world, uid, scene, *group, Unload::Now);
    }
}

/// Pattern group scripts by pattern id, from the pack's `Scripts/RandTask/pattern_<id>.lua`.
#[derive(Resource, Clone, Default)]
pub struct PatternScripts(pub Arc<HashMap<u32, PatternScript>>);

pub struct PatternScript {
    pub entry: BlockGroupEntry,
    pub script: Arc<GroupScript>,
    /// The chunk every group of this pattern runs, under the group's own id.
    pub path: Arc<str>,
}

const LAST_PATTERN_GROUP_ID: u32 = 9999;

const PATTERN_PREFIX: &str = "RandTask/pattern_";

/// Official `loadAllPatternGroupScriptConfig`: each `RandTask/pattern_<id>.lua` among `paths`.
pub fn load_pattern_scripts<'a>(
    vm: &mut Vm,
    paths: impl IntoIterator<Item = &'a str>,
) -> PatternScripts {
    let mut patterns = HashMap::new();
    for path in paths {
        let Some(pattern_id) = pattern_id(path) else {
            continue;
        };
        // 019 logs a failed load once per path.
        let Ok(script) = vm.load_group_at(GroupId(pattern_id), path) else {
            continue;
        };
        if !script.npcs.is_empty() {
            error!("pattern {pattern_id} has npcs, which a pattern group cannot hold; skipped");
            continue;
        }
        let pattern = PatternScript {
            entry: pattern_entry(GroupId(pattern_id)),
            script,
            path: path.into(),
        };
        patterns.insert(pattern_id, pattern);
    }
    // The startup `Vm` runs no trigger: each world's own `Vm` loads a chunk per pattern group.
    for pattern_id in patterns.keys() {
        vm.unload(&ChunkKey::Group(GroupId(*pattern_id)));
    }

    PatternScripts(Arc::new(patterns))
}

/// `RandTask/pattern_<id>.lua`, official's `^pattern_(\d+).lua$` in that folder.
fn pattern_id(path: &str) -> Option<u32> {
    let digits = path.strip_prefix(PATTERN_PREFIX)?.strip_suffix(".lua")?;
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }

    digits.parse().ok()
}

/// Official's pattern group info: block 0 at the origin, never dynamic.
fn pattern_entry(id: GroupId) -> BlockGroupEntry {
    BlockGroupEntry {
        id,
        pos: Vec3::ZERO,
        area: None,
        refresh_id: None,
        dynamic_load: false,
        replaceable: None,
        business_type: None,
        vision_type: None,
        load_strategy: None,
        life_cycle: Vec::new(),
        weathers: Vec::new(),
        activity_id: None,
        force_unload_nodelay: false,
        unload_when_disconnect: false,
        is_ignore_world_level_revise: false,
        is_load_by_vision_type: false,
        register_events: Vec::new(),
        chain_condition: None,
        force_clean_sub_entity: false,
        group_tags: Vec::new(),
    }
}

/// Where a pattern group sits: its members at their script positions moved by `pos`.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub struct PatternPlace {
    pub pos: Vec3,
    pub revise_level: u32,
}

/// Official `createPatternGroup`; a parent quest of 0 owns nothing, so it is never refused.
pub fn create_pattern_group(
    world: &mut World,
    scene: Entity,
    pattern_id: u32,
    parent_quest: u32,
    place: PatternPlace,
) -> Result<GroupId, GroupError> {
    let known = world
        .get_resource::<PatternScripts>()
        .is_some_and(|scripts| scripts.0.contains_key(&pattern_id));
    if !known {
        return Err(GroupError::NoPatternScript(pattern_id));
    }
    if find_pattern_group(world, scene, pattern_id, parent_quest).is_some() {
        warn!("parent quest {parent_quest} already has a pattern {pattern_id} group, refused");
        return Err(GroupError::PatternGroupExists {
            parent_quest,
            pattern_id,
        });
    }

    let index = world.resource::<PatternGroupIndex>();
    let last = index.last_id.get(&scene).copied().unwrap_or_default();
    let live = |id| {
        index
            .get(GroupKey {
                scene,
                group: GroupId(id),
            })
            .is_some()
    };
    let id = next_pattern_id(last, live).ok_or(GroupError::PatternIdsExhausted(scene))?;
    let mut index = world.resource_mut::<PatternGroupIndex>();
    index.last_id.insert(scene, id);

    let origin = GroupOrigin::Pattern {
        pattern_id,
        parent_quest,
    };
    world.insert_resource(place);
    let loaded = load_group(world, scene, GroupId(id), origin);
    world.remove_resource::<PatternPlace>();
    loaded?;

    Ok(GroupId(id))
}

/// Official `findPatternGroupByParentQuest`: one live group per parent and pattern, none for 0.
pub fn find_pattern_group(
    world: &World,
    scene: Entity,
    pattern_id: u32,
    parent_quest: u32,
) -> Option<GroupId> {
    if parent_quest == 0 {
        return None;
    }

    let owned = GroupOrigin::Pattern {
        pattern_id,
        parent_quest,
    };
    world
        .resource::<PatternGroupIndex>()
        .of_scene(scene)
        .filter_map(|group| world.get::<Group>(group))
        .find(|held| held.origin == owned && held.life == GroupLife::Active)
        .map(|held| held.key.group)
}

/// Official `removePatternGroup`; the id is free again once the unload finishes.
pub fn remove_pattern_group(world: &mut World, scene: Entity, group: GroupId) {
    let key = GroupKey { scene, group };
    let Some(loaded) = world.resource::<PatternGroupIndex>().get(key) else {
        debug!("no pattern group {group} to remove");
        return;
    };
    unload_group(world, loaded, UnloadReason::Unregistered);
}

/// Official `genPatternGroupId`: one past `last`, 9999 wrapping to 1, skipping live ids.
fn next_pattern_id(last: u32, live: impl Fn(u32) -> bool) -> Option<u32> {
    let mut id = last;
    for _ in 0..LAST_PATTERN_GROUP_ID {
        id = if id >= LAST_PATTERN_GROUP_ID {
            1
        } else {
            id + 1
        };
        if !live(id) {
            return Some(id);
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use open_shen_lua::{ChunkKey, SandboxSpec, ScriptCache, VmLimits};
    use open_shen_world_scene::entity::Transform;

    use super::*;
    use crate::api::find_active_group;
    use crate::group::MemberKind;
    use crate::persist::{collect_dirty_blocks, insert_loaded_blocks};
    use crate::records::GroupRecords;
    use crate::testing::{BIG_WORLD, Harness, OWNER, Setup};
    use crate::vm::ScriptVm;

    const MONSTER: &str = r#"
monsters = { { config_id = 1, monster_id = 1, pos = { x = 150, y = 0, z = 150 } } }
init_config = { suite = 1 }
suites = { { monsters = { 1 }, rand_weight = 100 } }
"#;

    const NEAR: Vec3 = Vec3::new(150.0, 0.0, 150.0);
    const FAR: Vec3 = Vec3::new(1550.0, 0.0, 1550.0);
    const THREE: GroupId = GroupId(3);

    fn harness(entry_keys: &[(u32, &str)]) -> (Harness, Entity) {
        let setup = Setup {
            groups: &[(3, NEAR, MONSTER)],
            entry_keys,
            ..Setup::default()
        };
        let mut harness = Harness::new(setup);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, NEAR);
        harness.tick();
        (harness, scene)
    }

    fn dynamic() -> (Harness, Entity) {
        harness(&[(3, "dynamic_load = true")])
    }

    /// Registered at revise level 4 and loaded, with its monster killed.
    fn loaded_with_a_kill() -> (Harness, Entity, Entity) {
        let (mut harness, scene) = dynamic();
        register_dynamic_group(&mut harness.world, OWNER, BIG_WORLD, THREE, 4).unwrap();
        harness.settle();
        let group = harness.group(scene, 3).unwrap();
        let monster = harness.member(group, MemberKind::Monster, 1).unwrap();
        harness.kill(monster);
        (harness, scene, group)
    }

    fn saved(harness: &Harness) -> bool {
        let store = harness.world.resource::<BlockStore>();
        store
            .blocks()
            .any(|(_, groups)| groups.contains_key(&THREE))
    }

    #[test]
    fn a_group_that_is_not_dynamic_load_is_not_registered() {
        let (mut harness, _) = harness(&[]);
        register_dynamic_group(&mut harness.world, OWNER, BIG_WORLD, THREE, 4).unwrap();
        assert!(
            !harness
                .world
                .resource::<DynamicGroups>()
                .holds(BIG_WORLD, THREE)
        );
    }

    #[test]
    fn a_duplicate_registration_keeps_the_first_revise_level_and_the_loaded_group() {
        let (mut harness, scene) = dynamic();
        register_dynamic_group(&mut harness.world, OWNER, BIG_WORLD, THREE, 4).unwrap();
        harness.settle();
        let group = harness.group(scene, 3).unwrap();

        register_dynamic_group(&mut harness.world, OWNER, BIG_WORLD, THREE, 9).unwrap();
        harness.settle();

        assert_eq!(harness.group(scene, 3), Some(group));
        let dynamic = harness.world.resource::<DynamicGroups>();
        assert_eq!(dynamic.revise_level(BIG_WORLD, THREE), 4);
    }

    #[test]
    fn an_unregister_left_for_range_keeps_the_group_until_it_leaves_range_and_drops_its_save() {
        let (mut harness, scene, group) = loaded_with_a_kill();
        let unload = Unload::WhenOutOfRange;
        unregister_dynamic_group(&mut harness.world, OWNER, BIG_WORLD, THREE, unload);
        reload_scene(&mut harness.world, scene);
        harness.advance(Duration::from_secs(20));
        assert_eq!(harness.group(scene, 3), Some(group));

        collect_dirty_blocks(&mut harness.world).unwrap();
        assert!(!saved(&harness));

        harness.move_anchor(OWNER, FAR);
        harness.advance(Duration::from_secs(20));
        assert!(harness.group(scene, 3).is_none());

        harness.move_anchor(OWNER, NEAR);
        assert!(harness.group(scene, 3).is_none());
        assert!(!saved(&harness));
    }

    #[test]
    fn a_group_registered_again_after_an_unregister_left_for_range_loads_fresh() {
        let (mut harness, scene, group) = loaded_with_a_kill();
        let unload = Unload::WhenOutOfRange;
        unregister_dynamic_group(&mut harness.world, OWNER, BIG_WORLD, THREE, unload);
        register_dynamic_group(&mut harness.world, OWNER, BIG_WORLD, THREE, 9).unwrap();
        harness.settle();

        let again = harness.group(scene, 3).unwrap();
        assert_ne!(again, group);
        let records = harness.world.get::<GroupRecords>(again).unwrap();
        assert_eq!(records.revise_level, 9);
        assert!(records.dead.is_empty());
        assert!(harness.member(again, MemberKind::Monster, 1).is_some());
    }

    #[test]
    fn an_active_lookup_skips_the_copy_a_registration_is_unloading() {
        let (mut harness, scene, group) = loaded_with_a_kill();
        let unload = Unload::WhenOutOfRange;
        unregister_dynamic_group(&mut harness.world, OWNER, BIG_WORLD, THREE, unload);
        register_dynamic_group(&mut harness.world, OWNER, BIG_WORLD, THREE, 9).unwrap();

        let unloading = find_active_group(&harness.world, scene, THREE);
        harness.settle();
        let fresh = find_active_group(&harness.world, scene, THREE);

        assert_eq!(harness.group(scene, 3), fresh);
        assert_eq!(unloading, None);
        assert!(fresh.is_some_and(|fresh| fresh != group));
    }

    #[test]
    fn a_login_clears_the_save_of_a_dynamic_group_left_unregistered() {
        let (mut harness, _, _) = loaded_with_a_kill();
        harness.move_anchor(OWNER, FAR);
        harness.advance(Duration::from_secs(20));

        clear_unregistered_dynamic_saves(&mut harness.world);
        let kept_while_registered = saved(&harness);
        harness.world.resource_mut::<DynamicGroups>().0.clear();
        clear_unregistered_dynamic_saves(&mut harness.world);

        assert!(kept_while_registered);
        assert!(!saved(&harness));
    }

    #[test]
    fn a_login_on_the_world_a_player_left_clears_the_save_their_registration_kept() {
        let (mut harness, scene, _) = loaded_with_a_kill();
        harness.move_anchor(OWNER, FAR);
        harness.advance(Duration::from_secs(20));
        let registry = harness.registry().clone();

        let envelope = registry.extract_player(&mut harness.world, OWNER).unwrap();
        let role = WorldRole::Owner;
        registry
            .restore_player(&mut harness.world, OWNER, &envelope, role)
            .unwrap();
        clear_unregistered_dynamic_saves(&mut harness.world);
        harness.enter(OWNER, scene, NEAR);
        harness.settle();

        assert!(!saved(&harness));
        assert!(harness.group(scene, 3).is_none());
    }

    #[test]
    fn a_login_keeps_the_save_of_a_group_that_is_not_dynamic_load() {
        let (mut harness, scene) = harness(&[]);
        let group = harness.group(scene, 3).unwrap();
        let monster = harness.member(group, MemberKind::Monster, 1).unwrap();
        harness.kill(monster);
        harness.move_anchor(OWNER, FAR);
        harness.advance(Duration::from_secs(20));

        clear_unregistered_dynamic_saves(&mut harness.world);

        assert!(saved(&harness));
    }

    /// A home world whose block store holds the owner's saved big world group 3.
    fn home_with_a_big_world_save() -> Harness {
        let setup = Setup {
            groups: &[(3, NEAR, MONSTER)],
            entry_keys: &[(3, "dynamic_load = true")],
            world: WorldKind::Home,
            ..Setup::default()
        };
        let mut harness = Harness::new(setup);
        let scripts = harness.world.resource::<SceneScripts>().0.clone();
        let block = scripts[&BIG_WORLD].entries[&THREE].0;
        let saved = BTreeMap::from([(THREE, SaveEnvelope::default())]);
        insert_loaded_blocks(&mut harness.world, vec![(block, saved)]);
        harness
    }

    #[test]
    fn a_home_world_registers_no_big_world_group() {
        let mut harness = home_with_a_big_world_save();

        register_dynamic_group(&mut harness.world, OWNER, BIG_WORLD, THREE, 4).unwrap();

        let dynamic = harness.world.resource::<DynamicGroups>();
        assert!(!dynamic.holds(BIG_WORLD, THREE));
    }

    #[test]
    fn a_home_world_login_keeps_the_owners_big_world_dynamic_saves() {
        let mut harness = home_with_a_big_world_save();

        clear_unregistered_dynamic_saves(&mut harness.world);

        assert!(saved(&harness));
    }

    #[test]
    fn a_forced_unregister_unloads_the_group_at_once() {
        let (mut harness, scene, _) = loaded_with_a_kill();
        unregister_dynamic_group(&mut harness.world, OWNER, BIG_WORLD, THREE, Unload::Now);
        harness.settle();
        assert!(harness.group(scene, 3).is_none());
        assert!(!saved(&harness));
    }

    const PATTERN: &str = r#"
monsters = { { config_id = 1, monster_id = 1, pos = { x = 150, y = 0, z = 150 } } }
init_config = { suite = 1 }
suites = { { monsters = { 1 }, rand_weight = 100 } }
"#;

    /// Pattern 40 is block group 9's script, which sits out of range and never loads.
    fn patterned() -> (Harness, Entity) {
        let setup = Setup {
            groups: &[(9, FAR, PATTERN)],
            ..Setup::default()
        };
        let mut harness = Harness::new(setup);
        let scene = harness.big_world();
        let groups = harness.world.resource::<SceneScripts>().0[&BIG_WORLD].clone();
        let entry = groups.entries[&GroupId(9)].1.clone();
        let path = format!("Scene/{BIG_WORLD}/scene{BIG_WORLD}_group9.lua");
        let script = harness
            .world
            .resource::<crate::vm::ScriptInputs>()
            .cache
            .group(&path)
            .unwrap();
        let path = path.into();
        let patterns = [(
            40,
            PatternScript {
                entry,
                script,
                path,
            },
        )]
        .into();
        harness
            .world
            .insert_resource(PatternScripts(Arc::new(patterns)));
        (harness, scene)
    }

    fn pattern_group(harness: &Harness, scene: Entity, id: GroupId) -> Option<Entity> {
        let key = GroupKey { scene, group: id };
        harness.world.resource::<PatternGroupIndex>().get(key)
    }

    #[test]
    fn a_removed_pattern_group_unloads_and_frees_its_id() {
        let (mut harness, scene) = patterned();
        let id = create_pattern_group(&mut harness.world, scene, 40, 500, PatternPlace::default())
            .unwrap();
        harness.settle();
        let group = pattern_group(&harness, scene, id).unwrap();
        let monster = harness.member(group, MemberKind::Monster, 1).unwrap();
        assert_eq!(id, GroupId(1));
        assert!(harness.group(scene, 1).is_none());

        remove_pattern_group(&mut harness.world, scene, id);
        harness.settle();

        assert!(pattern_group(&harness, scene, id).is_none());
        assert!(harness.world.get_entity(monster).is_err());
        let index = harness.world.resource::<PatternGroupIndex>();
        assert_eq!(index.last_id[&scene], 1);
        harness
            .world
            .resource_mut::<PatternGroupIndex>()
            .last_id
            .insert(scene, LAST_PATTERN_GROUP_ID);
        let again =
            create_pattern_group(&mut harness.world, scene, 40, 500, PatternPlace::default())
                .unwrap();
        assert_eq!(again, GroupId(1));
    }

    #[test]
    fn a_pattern_group_is_found_by_its_parent_quest_and_pattern() {
        let (mut harness, scene) = patterned();
        let first =
            create_pattern_group(&mut harness.world, scene, 40, 500, PatternPlace::default())
                .unwrap();
        let second =
            create_pattern_group(&mut harness.world, scene, 40, 600, PatternPlace::default())
                .unwrap();
        create_pattern_group(&mut harness.world, scene, 40, 0, PatternPlace::default()).unwrap();

        let find = |pattern_id, parent_quest| {
            find_pattern_group(&harness.world, scene, pattern_id, parent_quest)
        };
        assert_eq!(find(40, 500), Some(first));
        assert_eq!(find(40, 600), Some(second));
        assert_eq!(find(41, 500), None);
        assert_eq!(find(40, 700), None);
        assert_eq!(find(40, 0), None);
    }

    #[test]
    fn a_despawned_scene_takes_its_pattern_id_counter_with_it() {
        let (mut harness, _) = patterned();
        let dungeon = harness.dungeon();
        let id = create_pattern_group(&mut harness.world, dungeon, 40, 0, PatternPlace::default())
            .unwrap();

        open_shen_world_scene::scene::despawn_scene(&mut harness.world, dungeon);

        assert!(pattern_group(&harness, dungeon, id).is_none());
        let index = harness.world.resource::<PatternGroupIndex>();
        assert!(!index.last_id.contains_key(&dungeon));
    }

    #[test]
    fn pattern_ids_wrap_after_9999_and_skip_live_ones() {
        assert_eq!(next_pattern_id(0, |_| false), Some(1));
        assert_eq!(next_pattern_id(9998, |id| id == 9999 || id == 1), Some(2));
        assert_eq!(next_pattern_id(9999, |_| false), Some(1));
        assert_eq!(next_pattern_id(5, |_| true), None);
    }

    #[test]
    fn a_second_pattern_group_for_one_parent_quest_is_refused() {
        let (mut harness, scene) = patterned();
        create_pattern_group(&mut harness.world, scene, 40, 500, PatternPlace::default()).unwrap();

        let second =
            create_pattern_group(&mut harness.world, scene, 40, 500, PatternPlace::default());
        assert!(matches!(
            second,
            Err(GroupError::PatternGroupExists {
                parent_quest: 500,
                pattern_id: 40
            })
        ));
        let unowned = [0, 0].map(|_| {
            create_pattern_group(&mut harness.world, scene, 40, 0, PatternPlace::default())
        });
        assert!(unowned.iter().all(Result::is_ok));
        let unknown =
            create_pattern_group(&mut harness.world, scene, 41, 600, PatternPlace::default());
        assert!(matches!(unknown, Err(GroupError::NoPatternScript(41))));
    }

    #[test]
    fn a_pattern_group_sits_at_its_place_with_its_revise_level_and_runs_its_own_chunk() {
        let (mut harness, scene) = patterned();
        let place = PatternPlace {
            pos: Vec3::new(10.0, 1.0, 20.0),
            revise_level: 7,
        };
        let id = create_pattern_group(&mut harness.world, scene, 40, 0, place).unwrap();
        harness.settle();

        let group = pattern_group(&harness, scene, id).unwrap();
        let monster = harness.member(group, MemberKind::Monster, 1).unwrap();
        let at = harness.world.get::<Transform>(monster).unwrap().pos;
        assert_eq!(at, Vec3::new(160.0, 1.0, 170.0));
        let held = harness.world.get::<Group>(group).unwrap();
        assert_eq!(held.entry.pos, FAR + place.pos);
        let records = harness.world.get::<GroupRecords>(group).unwrap();
        assert_eq!(records.revise_level, 7);
        let vm = &harness.world.resource::<ScriptVm>().0;
        assert!(vm.is_loaded(&ChunkKey::Group(id)));

        remove_pattern_group(&mut harness.world, scene, id);
        harness.settle();
        let vm = &harness.world.resource::<ScriptVm>().0;
        assert!(!vm.is_loaded(&ChunkKey::Group(id)));
    }

    #[test]
    fn pattern_scripts_load_from_their_folder_and_a_pattern_with_npcs_is_refused() {
        let monster = "\
monsters = { { config_id = 1, monster_id = 1, pos = { x = 1, y = 0, z = 2 } } }
init_config = { suite = 1 }
suites = { { monsters = { 1 } } }";
        let npc = "\
npcs = { { config_id = 1, npc_id = 1, pos = { x = 1, y = 0, z = 2 } } }
init_config = { suite = 1 }
suites = { { npcs = { 1 } } }";
        let files = [
            ("RandTask/pattern_40.lua", monster),
            ("RandTask/pattern_41.lua", npc),
            ("RandTask/pattern_x.lua", monster),
            ("RandTask/other_42.lua", monster),
            ("Scene/3/scene3_group43.lua", monster),
        ];
        let cache = ScriptCache::preload(
            files.map(|(path, source)| (path.to_owned(), source.as_bytes().to_vec())),
        );
        let sandbox = SandboxSpec {
            constants: crate::consts::SANDBOX_TABLES.to_vec(),
        };
        let mut vm = Vm::new(cache, &sandbox, VmLimits::default()).unwrap();

        let scripts = load_pattern_scripts(&mut vm, files.map(|(path, _)| path));

        let ids: Vec<u32> = scripts.0.keys().copied().collect();
        assert_eq!(ids, [40]);
        let pattern = &scripts.0[&40];
        assert_eq!(pattern.entry.id, GroupId(40));
        assert_eq!(pattern.entry.pos, Vec3::ZERO);
        assert_eq!(&*pattern.path, "RandTask/pattern_40.lua");
        assert_eq!(pattern.script.monsters.len(), 1);
    }

    #[test]
    fn find_group_looks_in_the_pattern_groups_second() {
        let (mut harness, scene) = patterned();
        let id = create_pattern_group(&mut harness.world, scene, 40, 0, PatternPlace::default())
            .unwrap();

        let found = crate::api::find_group(&harness.world, scene, id);
        assert_eq!(found, pattern_group(&harness, scene, id));
        assert!(found.is_some());
    }
}
