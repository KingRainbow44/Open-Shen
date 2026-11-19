use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_types::{GroupId, SceneId, Uid};

use crate::error::GroupError;
use crate::group::{Group, GroupIndex, GroupKey, GroupLife};
use crate::load::{
    GroupReload, UnloadReason, UnregisterCleared, clear_group_bin, reload_scene, unload_group,
};
use crate::scripts::SceneScripts;
use open_shen_world_scene::scene::scene_entity;

/// Runtime only, as official: quest state registers again on `PlayerPhase::Spawned` (058).
#[derive(Resource, Debug, Default)]
pub struct DynamicGroups(BTreeMap<(SceneId, GroupId), DynamicEntry>);

#[derive(Debug, Default)]
pub struct DynamicEntry {
    pub suite: Option<u32>,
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

/// Marks a `dynamic_load` group loadable and reloads its scene; `suite` becomes the target.
pub fn register_dynamic_group(
    world: &mut World,
    uid: Uid,
    scene: SceneId,
    group: GroupId,
    suite: Option<u32>,
) -> Result<(), GroupError> {
    register(world, uid, scene, group, suite, 0)
}

/// Official keeps the first registration's revise level; it applies to a load with no save.
fn register(
    world: &mut World,
    uid: Uid,
    scene: SceneId,
    group: GroupId,
    suite: Option<u32>,
    revise_level: u32,
) -> Result<(), GroupError> {
    let mut dynamic = world.resource_mut::<DynamicGroups>();
    let entry = dynamic
        .0
        .entry((scene, group))
        .or_insert_with(|| DynamicEntry {
            revise_level,
            ..DynamicEntry::default()
        });
    entry.owners.insert(uid);
    if suite.is_some() {
        entry.suite = suite;
    }
    let Some(scene_entity) = scene_entity(world, scene) else {
        return Ok(());
    };
    let loaded = world
        .resource::<GroupIndex>()
        .get(GroupKey {
            scene: scene_entity,
            group,
        })
        .filter(|loaded| {
            world
                .get::<Group>(*loaded)
                .is_some_and(|held| held.life == GroupLife::Active)
        });
    match (loaded, suite) {
        (Some(loaded), Some(suite)) => {
            crate::suite::set_suite(world, loaded, suite, crate::suite::ChestRecords::Keep)?;
        }
        (Some(_), None) => {}
        (None, _) => {
            if let Some(record) = world.resource_mut::<GroupReload>().0.get_mut(&scene_entity) {
                record.requested = true;
            }
            reload_scene(world, scene_entity);
        }
    }
    Ok(())
}

/// Once no owner holds it, the group's save goes (official `clearGroupBin`) and it unloads.
pub fn unregister_dynamic_group(world: &mut World, uid: Uid, scene: SceneId, group: GroupId) {
    let mut dynamic = world.resource_mut::<DynamicGroups>();
    if let Some(entry) = dynamic.0.get_mut(&(scene, group)) {
        entry.owners.remove(&uid);
        if !entry.owners.is_empty() {
            return;
        }
        dynamic.0.remove(&(scene, group));
    } else if !is_dynamic_load(world, scene, group) {
        // Official clears an unregistered `dynamic_load` group too: a login reset has no entry.
        return;
    }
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
        unload_group(world, loaded, UnloadReason::Unregistered);
    }
}

fn is_dynamic_load(world: &World, scene: SceneId, group: GroupId) -> bool {
    world
        .get_resource::<SceneScripts>()
        .and_then(|scripts| scripts.0.get(&scene)?.entries.get(&group))
        .is_some_and(|(_, entry)| entry.dynamic_load)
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
        register(world, uid, scene, *group, None, revise_level)?;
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
        unregister_dynamic_group(world, uid, scene, *group);
    }
}

/// The suite a registration asked for becomes the loading group's target, once.
pub(crate) fn take_target(world: &mut World, scene: SceneId, group: GroupId) -> Option<u32> {
    world
        .resource_mut::<DynamicGroups>()
        .0
        .get_mut(&(scene, group))
        .and_then(|entry| entry.suite.take())
}
