use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_types::{GroupId, SceneId, Uid};
use tracing::debug;

use crate::error::GroupError;
use crate::group::{GroupIndex, GroupKey};
use crate::load::{
    GroupReload, UnloadReason, UnregisterCleared, clear_group_bin, reload_scene, unload_group,
};
use crate::persist::BlockStore;
use crate::scripts::SceneScripts;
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
    let Some(loaded) = loaded else {
        return;
    };
    world.entity_mut(loaded).insert(UnregisterCleared);
    if unload == Unload::Now {
        unload_group(world, loaded, UnloadReason::Unregistered);
    }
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

    // Saves stay: the next login's cleanup drops the ones nobody registers again.
    world.resource_mut::<DynamicGroups>().0.retain(|_, entry| {
        entry.owners.remove(&uid);
        !entry.owners.is_empty()
    });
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

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use open_shen_types::Vec3;

    use super::*;
    use crate::api::find_active_group;
    use crate::group::MemberKind;
    use crate::persist::collect_dirty_blocks;
    use crate::records::GroupRecords;
    use crate::testing::{BIG_WORLD, Harness, OWNER, Setup};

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

    #[test]
    fn a_forced_unregister_unloads_the_group_at_once() {
        let (mut harness, scene, _) = loaded_with_a_kill();
        unregister_dynamic_group(&mut harness.world, OWNER, BIG_WORLD, THREE, Unload::Now);
        harness.settle();
        assert!(harness.group(scene, 3).is_none());
        assert!(!saved(&harness));
    }
}
