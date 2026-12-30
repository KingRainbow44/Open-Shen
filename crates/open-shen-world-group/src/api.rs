use std::collections::{BTreeMap, BTreeSet};

use bevy_ecs::bundle::Bundle;
use open_shen_ecs::prelude::*;
use open_shen_lua::ScriptEvent;
use open_shen_types::{ConfigId, GroupId};
use open_shen_world_combat::set_hp_ratio;
use open_shen_world_scene::scene::SceneRoot;
use tracing::{debug, warn};

use crate::consts::EventType;
use crate::error::GroupError;
use crate::event::{GroupEvent, GroupTarget, raise};
use crate::group::dynamic::DynamicGroups;
use crate::group::home::is_home_scene;
use crate::group::{
    FromGroup, Group, GroupIndex, GroupKey, GroupLife, GroupMembers, GroupOrigin, MemberKind,
    PatternGroupIndex,
};
use crate::load::{
    FinishUnload, GroupReload, UnloadReason, WillUnloadPending, block_entry, is_dead,
    is_group_replaceable, is_valid, load_group_now, load_strategy_allows, on_finish_unload,
    replaced_in_scene, scene_groups, unload_group,
};
use crate::persist::DeadGroups;
use crate::records::{GroupRecords, record_deleted};
use crate::scripts::SceneGroups;
use crate::scripts::vm::{CurrentCall, lua_running};
use crate::spawn::{RemoveMode, SpawnSource, remove_member, spawn_member_with};
use crate::suite::{SuiteState, suite_script};

/// A block group wins over a pattern group holding the same id.
pub fn find_group(world: &World, scene: Entity, group: GroupId) -> Option<Entity> {
    let key = GroupKey { scene, group };
    world
        .resource::<GroupIndex>()
        .get(key)
        .or_else(|| world.resource::<PatternGroupIndex>().get(key))
}

/// Like [`find_group`], without a group already unloading.
pub fn find_active_group(world: &World, scene: Entity, group: GroupId) -> Option<Entity> {
    find_group(world, scene, group).filter(|found| {
        world
            .get::<Group>(*found)
            .is_some_and(|held| held.life == GroupLife::Active)
    })
}

pub fn member(world: &World, group: Entity, kind: MemberKind, config: ConfigId) -> Option<Entity> {
    world.get::<GroupMembers>(group)?.get(kind, config)
}

/// `ScriptLib.CreateMonster` and `CreateGadget`.
///
/// An existing member is returned as it is.
pub fn spawn_by_config(
    world: &mut World,
    group: Entity,
    kind: MemberKind,
    config: ConfigId,
) -> Result<Entity, GroupError> {
    if let Some(existing) = member(world, group, kind, config) {
        return Ok(existing);
    }

    spawn_by_config_with(world, group, kind, config, ())
}

/// Like `spawn_by_config`, with `extra` in the first appear.
///
/// A held member refuses.
pub fn spawn_by_config_with(
    world: &mut World,
    group: Entity,
    kind: MemberKind,
    config: ConfigId,
    extra: impl Bundle,
) -> Result<Entity, GroupError> {
    let held = world
        .get::<Group>(group)
        .ok_or(GroupError::NotAGroup(group))?;
    let script = held.script.clone();
    let group_id = held.key.group;
    if member(world, group, kind, config).is_some() {
        return Err(GroupError::MemberExists { group: group_id, config });
    }

    // A dead one-off is never spawned again.
    let oneoff_dead = world
        .get::<GroupRecords>(group)
        .is_some_and(|records| records.oneoff_dead.contains_key(&(kind, config)));
    if oneoff_dead {
        return Err(GroupError::OneoffDead { group: group_id, config });
    }

    let no_config = GroupError::NoSuchConfig { group: group_id, config };
    let (level, source) = match kind {
        MemberKind::Monster => script
            .monsters
            .iter()
            .find(|monster| monster.config_id == config)
            .map(|monster| (monster.level, SpawnSource::Monster(monster))),
        MemberKind::Gadget => script
            .gadgets
            .iter()
            .find(|gadget| gadget.config_id == config)
            .map(|gadget| (gadget.level, SpawnSource::Gadget(gadget))),
        MemberKind::Npc => script
            .npcs
            .iter()
            .find(|npc| npc.config_id == config)
            .map(|npc| (0, SpawnSource::Npc(npc))),
        MemberKind::Region => script
            .regions
            .iter()
            .find(|region| region.config_id == config)
            .map(|region| (0, SpawnSource::Region(region))),
    }
    .ok_or(no_config)?;

    spawn_member_with(world, group, level, source, extra)
}

/// Refreshes every monster for the quest exec `REFRESH_GROUP_MONSTER`, killing none.
pub fn refresh_all_monsters(world: &mut World, group: Entity) -> Result<(), GroupError> {
    let held = world
        .get::<Group>(group)
        .ok_or(GroupError::NotAGroup(group))?;
    let script = held.script.clone();
    let suite = world.get::<SuiteState>(group).map_or(0, |state| state.main);
    let in_suite = suite_script(&script, suite)
        .map(|suite| suite.monsters.clone())
        .ok_or(GroupError::NoSuchSuite { group: script.id, suite })?;

    fill_monsters_hp(world, group);
    respawn_first_dead_monster(world, group);

    for monster in &script.monsters {
        let config = monster.config_id;
        let alive = member(world, group, MemberKind::Monster, config).is_some();
        if in_suite.contains(&config) || alive {
            continue;
        }

        if let Err(error) = spawn_by_config(world, group, MemberKind::Monster, config) {
            warn!(
                "group {} monster refresh skipped {config}: {error}",
                script.id
            );
        }
    }

    Ok(())
}

/// Fills every monster member to full HP, notified.
fn fill_monsters_hp(world: &mut World, group: Entity) {
    let monsters: Vec<Entity> = world
        .get::<GroupMembers>(group)
        .map(|members| {
            members
                .of_kind(MemberKind::Monster)
                .map(|(_, entity)| entity)
                .collect()
        })
        .unwrap_or_default();
    for monster in monsters {
        set_hp_ratio(world, monster, 1.0);
    }
}

/// Respawns the first dead monster, only one per call.
fn respawn_first_dead_monster(world: &mut World, group: Entity) {
    let Some(records) = world.get::<GroupRecords>(group) else {
        return;
    };

    let first = records
        .dead
        .iter()
        .find(|key| key.0 == MemberKind::Monster && !records.oneoff_dead.contains_key(key))
        .copied();
    let Some((_, config)) = first else {
        return;
    };

    if let Err(error) = spawn_by_config(world, group, MemberKind::Monster, config) {
        warn!("dead monster {config} not respawned: {error}");
    }
}

/// `ScriptLib.RemoveEntityByConfigId` and `KillEntityByConfigId`.
///
/// A suite member stays dead.
pub fn remove_by_config(
    world: &mut World,
    group: Entity,
    kind: MemberKind,
    config: ConfigId,
    mode: RemoveMode,
) -> bool {
    let Some(entity) = member(world, group, kind, config) else {
        return false;
    };

    let from = world.get::<FromGroup>(entity).copied();
    remove_member(world, entity, mode);
    // `KillIfAlive` skips a region and an NPC, which stay listed.
    if let Some(from) = from
        && member(world, group, kind, config).is_none()
    {
        record_deleted(world, from);
    }

    true
}

/// `EVENT_LUA_NOTIFY`: the event type rides in `evt.event_type`.
pub fn notify_lua(world: &mut World, target: GroupTarget, evt: ScriptEvent) {
    let Some(kind) = EventType::from_code(evt.event_type) else {
        warn!("notify_lua with unknown event type {}", evt.event_type);
        return;
    };
    raise(world, GroupEvent::new(kind, target, evt));
}

/// Marks the group dead, saved on the owner.
///
/// False without an entry or when already dead.
pub fn set_group_dead(world: &mut World, scene: Entity, group: GroupId) -> bool {
    let Some(groups) = scene_groups(world, scene) else {
        return false;
    };

    let Some((_, entry)) = groups.entries.get(&group) else {
        return false;
    };

    if entry.dynamic_load {
        warn!("group {group} is dynamic_load, set dead anyway as official");
    }

    let scene_id = groups.scene.scene;
    let owner = world.resource::<WorldOwner>().uid;
    let Some(player) = world.resource::<PlayerIndex>().get(owner) else {
        return false;
    };

    let mut dead = world.get::<DeadGroups>(player).cloned().unwrap_or_default();
    if !dead.0.entry(scene_id).or_default().insert(group) {
        return false;
    }

    world.entity_mut(player).insert(dead);

    if let Some(loaded) = find_group(world, scene, group) {
        unload_group(world, loaded, UnloadReason::Dead);
    }

    true
}

pub fn is_group_dead(world: &World, scene: Entity, group: GroupId) -> bool {
    world
        .get::<SceneRoot>(scene)
        .is_some_and(|root| is_dead(world, root.id, group))
}

/// Recovers a dead group, only leaving the dead set.
///
/// The next reload loads it if valid.
pub fn recover_dead_group(world: &mut World, scene: Entity, group: GroupId) -> bool {
    let Some(scene_id) = world.get::<SceneRoot>(scene).map(|root| root.id) else {
        return false;
    };

    let owner = world.resource::<WorldOwner>().uid;
    let Some(player) = world.resource::<PlayerIndex>().get(owner) else {
        return false;
    };

    let Some(mut dead) = world.get_mut::<DeadGroups>(player) else {
        return false;
    };

    dead.0
        .get_mut(&scene_id)
        .is_some_and(|groups| groups.remove(&group))
}

/// A dynamic registration in this scene.
pub fn is_group_registered(world: &World, scene: Entity, group: GroupId) -> bool {
    world
        .get::<SceneRoot>(scene)
        .is_some_and(|root| world.resource::<DynamicGroups>().holds(root.id, group))
}

/// Whether the groups may register.
///
/// No group replaces another, and none ends replaced by a registered one.
pub fn can_register_groups(world: &World, scene: Entity, groups: &[GroupId]) -> bool {
    let Some(scripts) = scene_groups(world, scene) else {
        return true;
    };

    let replaces = |group: &GroupId| scripts.replaces.get(group).into_iter().flatten();
    if groups
        .iter()
        .any(|group| replaces(group).any(|old| groups.contains(old)))
    {
        return false;
    }

    let mut nodes: Vec<GroupId> = world
        .resource::<DynamicGroups>()
        .in_scene(scripts.scene.scene)
        .collect();
    for group in groups {
        if !nodes.contains(group) {
            nodes.push(*group);
        }
    }

    let replaced = replaced_groups(world, scene, &scripts, &nodes);

    !groups.iter().any(|group| replaced.contains(group))
}

/// A group replaced only by replaced groups stays.
pub(crate) fn replaced_groups(
    world: &World,
    scene: Entity,
    scripts: &SceneGroups,
    nodes: &[GroupId],
) -> BTreeSet<GroupId> {
    let mut incoming: BTreeMap<GroupId, usize> = nodes.iter().map(|group| (*group, 0)).collect();
    let mut edges: BTreeMap<GroupId, Vec<GroupId>> = BTreeMap::new();
    for new in nodes {
        for old in scripts.replaces.get(new).into_iter().flatten() {
            let Some(count) = incoming.get_mut(old) else {
                continue;
            };

            if is_group_replaceable(world, scene, scripts, *old) {
                *count += 1;
                edges.entry(*new).or_default().push(*old);
            }
        }
    }

    let mut open: Vec<GroupId> = incoming
        .iter()
        .filter(|(_, count)| **count == 0)
        .map(|(group, _)| *group)
        .collect();
    let mut replaced = BTreeSet::new();
    while let Some(group) = open.pop() {
        let stays = !replaced.contains(&group);
        for old in edges.get(&group).into_iter().flatten() {
            if stays {
                replaced.insert(*old);
            }

            let Some(count) = incoming.get_mut(old) else {
                continue;
            };

            *count -= 1;
            if *count == 0 {
                open.push(*old);
            }
        }
    }

    replaced
}

/// Whether a group that isn't loaded loads once a player is near.
pub fn loads_again(world: &World, scene: Entity, group: GroupId) -> bool {
    let reloads = &world.resource::<GroupReload>().0;
    let replaced = reloads
        .get(&scene)
        .is_some_and(|record| record.replaced.contains(&group));

    !replaced && scene_groups(world, scene).is_some_and(|groups| is_valid(world, &groups, group))
}

/// A loaded group, else one loaded now, even while Lua runs.
pub fn find_or_load_group(world: &mut World, scene: Entity, group: GroupId) -> Option<Entity> {
    if let Some(loaded) = find_group(world, scene, group) {
        if !finishes_on_find(world, loaded) {
            return Some(loaded);
        }

        // A single-call unload never shows this copy to a find: finish it, load afresh.
        on_finish_unload(world, &FinishUnload(loaded));
        if let Some(reloaded) = find_group(world, scene, group) {
            return Some(reloaded);
        }
    }

    // A home group loads only with its scene's set, never on a find.
    if is_home_scene(world, scene) {
        return None;
    }

    let groups = scene_groups(world, scene)?;
    let (_, entry) = block_entry(world, &groups, group)?;
    let scene_id = groups.scene.scene;
    if is_dead(world, scene_id, group) {
        return None;
    }

    if !load_strategy_allows(world, entry.load_strategy) {
        return None;
    }

    let registered = world.resource::<DynamicGroups>().holds(scene_id, group);
    if entry.dynamic_load && !registered {
        return None;
    }

    let loaded: BTreeSet<GroupId> = world
        .resource::<GroupIndex>()
        .of_scene(scene)
        .into_iter()
        .map(|(id, _)| id)
        .collect();
    if replaced_in_scene(world, scene, &groups, &loaded).contains_key(&group) {
        return None;
    }

    let origin = if entry.dynamic_load {
        GroupOrigin::Dynamic
    } else if groups.entries.contains_key(&group) {
        GroupOrigin::Block
    } else {
        GroupOrigin::Overlay
    };

    match load_group_now(world, scene, group, origin) {
        Ok(loaded) => Some(loaded),
        Err(error) => {
            debug!("group {group} not loaded on find: {error}");
            None
        }
    }
}

/// Unloading, unless its own Lua runs or a Lua call holds back its pending will-unload.
fn finishes_on_find(world: &World, group: Entity) -> bool {
    let unloading = world
        .get::<Group>(group)
        .is_some_and(|held| held.life == GroupLife::Unloading);
    let own_call = world
        .get_resource::<CurrentCall>()
        .is_some_and(|call| call.group == group);
    let stuck = lua_running(world) && world.get::<WillUnloadPending>(group).is_some();

    unloading && !own_call && !stuck
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use open_shen_types::Vec3;
    use open_shen_world_combat::{FightProps, HpChange, HpReason, Life, change_hp};
    use open_shen_world_scene::world::{WorldMode, WorldState};

    use super::*;
    use crate::group::dynamic::register_dynamic_group;
    use crate::scripts::vm::{ScriptInputs, run_lua_call};
    use crate::testing::{BIG_WORLD, Harness, OWNER, Setup};

    const PLAIN: &str = "init_config = { suite = 1 }\nsuites = { { rand_weight = 100 } }";

    const LOADED: &str = r#"
triggers = {
    { config_id = 1, name = "loaded", event = EventType.EVENT_GROUP_LOAD, source = "", action = "action_loaded", trigger_count = 0 },
}
init_config = { suite = 1 }
suites = { { triggers = { "loaded" }, rand_weight = 100 } }
function action_loaded(context, evt) Record(context, "loaded") end
"#;

    const FINDER: &str = r#"
triggers = {
    { config_id = 1, name = "find", event = EventType.EVENT_LUA_NOTIFY, source = "", action = "action_find", trigger_count = 0 },
}
init_config = { suite = 1 }
suites = { { triggers = { "find" }, rand_weight = 100 } }
function action_find(context, evt)
    Record(context, "found " .. tostring(FindOrLoad(context, 8)))
end
"#;

    const WILL_UNLOAD: &str = r#"
triggers = {
    { config_id = 1, name = "will_unload", event = EventType.EVENT_GROUP_WILL_UNLOAD, source = "", action = "action_will_unload", trigger_count = 0 },
}
init_config = { suite = 1 }
suites = { { triggers = { "will_unload" }, rand_weight = 100 } }
function action_will_unload(context, evt) Record(context, "will unload") end
"#;

    const SELF_FINDER: &str = r#"
triggers = {
    { config_id = 1, name = "will_unload", event = EventType.EVENT_GROUP_WILL_UNLOAD, source = "", action = "action_will_unload", trigger_count = 0 },
}
init_config = { suite = 1 }
suites = { { triggers = { "will_unload" }, rand_weight = 100 } }
function action_will_unload(context, evt)
    Record(context, "found " .. tostring(FindOrLoad(context, 8)))
end
"#;

    const POS: Vec3 = Vec3::new(150.0, 0.0, 150.0);

    fn harness(groups: &[(u32, Vec3, &str)], entry_keys: &[(u32, &str)]) -> (Harness, Entity) {
        let setup = Setup {
            groups,
            entry_keys,
            replacements: "replacements = { { id = 11, replace_groups = { 10 } } }",
            ..Setup::default()
        };
        let mut harness = Harness::new(setup);
        let scene = harness.big_world();

        (harness, scene)
    }

    #[test]
    fn set_group_dead_is_false_without_an_entry_or_when_already_dead() {
        let (mut harness, scene) = harness(&[(7, POS, PLAIN)], &[]);
        harness.load(scene, 7);
        assert!(set_group_dead(&mut harness.world, scene, GroupId(7)));
        harness.settle();
        assert!(harness.group(scene, 7).is_none());
        assert!(is_group_dead(&harness.world, scene, GroupId(7)));
        assert!(!set_group_dead(&mut harness.world, scene, GroupId(7)));
        assert!(!set_group_dead(&mut harness.world, scene, GroupId(99)));
        assert!(!is_group_dead(&harness.world, scene, GroupId(99)));
    }

    #[test]
    fn a_recovered_dead_group_is_no_longer_dead() {
        let (mut harness, scene) = harness(&[(7, POS, PLAIN)], &[]);
        assert!(!recover_dead_group(&mut harness.world, scene, GroupId(7)));
        set_group_dead(&mut harness.world, scene, GroupId(7));
        assert!(recover_dead_group(&mut harness.world, scene, GroupId(7)));
        assert!(!is_group_dead(&harness.world, scene, GroupId(7)));
        assert!(find_or_load_group(&mut harness.world, scene, GroupId(7)).is_some());
    }

    #[test]
    fn find_or_load_loads_an_entry_once_and_never_a_dead_or_unregistered_one() {
        let groups = [(7, POS, PLAIN), (8, POS, PLAIN), (9, POS, PLAIN)];
        let (mut harness, scene) = harness(&groups, &[(8, "dynamic_load = true")]);

        let seven = find_or_load_group(&mut harness.world, scene, GroupId(7)).unwrap();
        assert_eq!(harness.group(scene, 7), Some(seven));
        assert_eq!(
            find_or_load_group(&mut harness.world, scene, GroupId(7)),
            Some(seven)
        );
        assert!(find_or_load_group(&mut harness.world, scene, GroupId(8)).is_none());
        assert!(!is_group_registered(&harness.world, scene, GroupId(8)));

        register_dynamic_group(&mut harness.world, OWNER, BIG_WORLD, GroupId(8), 0).unwrap();
        assert!(is_group_registered(&harness.world, scene, GroupId(8)));
        assert!(find_or_load_group(&mut harness.world, scene, GroupId(8)).is_some());

        set_group_dead(&mut harness.world, scene, GroupId(9));
        assert!(find_or_load_group(&mut harness.world, scene, GroupId(9)).is_none());
        assert!(find_or_load_group(&mut harness.world, scene, GroupId(99)).is_none());
    }

    #[test]
    fn find_or_load_swaps_a_copy_still_unloading_for_a_fresh_one() {
        let (mut harness, scene) = harness(&[(7, POS, PLAIN)], &[]);
        let old = harness.load(scene, 7);
        unload_group(&mut harness.world, old, UnloadReason::OutOfRange);

        let fresh = find_or_load_group(&mut harness.world, scene, GroupId(7)).unwrap();
        harness.settle();

        assert_ne!(fresh, old);
        assert!(harness.world.get_entity(old).is_err());
        let life = harness.world.get::<Group>(fresh).map(|held| held.life);
        assert_eq!(life, Some(GroupLife::Active));
        assert_eq!(harness.group(scene, 7), Some(fresh));
    }

    #[test]
    fn find_or_load_runs_the_will_unload_a_lua_call_deferred_before_the_fresh_copy() {
        let (mut harness, scene) = harness(&[(7, POS, WILL_UNLOAD)], &[]);
        let old = harness.load(scene, 7);
        run_lua_call(&mut harness.world, |_, world| {
            unload_group(world, old, UnloadReason::OutOfRange);
        })
        .unwrap();

        let fresh = find_or_load_group(&mut harness.world, scene, GroupId(7));
        harness.settle();

        assert!(fresh.is_some_and(|fresh| fresh != old));
        assert_eq!(harness.log(), ["7 will unload"]);
    }

    #[test]
    fn find_or_load_runs_group_load_before_it_returns() {
        let (mut harness, scene) = harness(&[(7, POS, LOADED)], &[]);
        find_or_load_group(&mut harness.world, scene, GroupId(7)).unwrap();

        assert_eq!(harness.log(), ["7 loaded"]);
    }

    #[test]
    fn another_groups_lua_finds_a_fresh_copy_of_a_group_still_unloading() {
        let (mut harness, scene) = harness(&[(7, POS, FINDER), (8, POS, LOADED)], &[]);
        let seven = harness.load(scene, 7);
        let old = harness.load(scene, 8);
        harness.log();
        let notify = GroupEvent::new(
            EventType::LuaNotify,
            GroupTarget::Group(seven),
            ScriptEvent::default(),
        );
        raise(&mut harness.world, notify);

        unload_group(&mut harness.world, old, UnloadReason::OutOfRange);
        harness.settle();

        assert_eq!(harness.log(), ["7 found true", "8 loaded"]);
        assert!(harness.group(scene, 8).is_some_and(|fresh| fresh != old));
    }

    #[test]
    fn a_groups_own_will_unload_finds_the_copy_still_unloading() {
        let (mut harness, scene) = harness(&[(8, POS, SELF_FINDER)], &[]);
        let old = harness.load(scene, 8);

        unload_group(&mut harness.world, old, UnloadReason::OutOfRange);
        harness.settle();

        assert_eq!(harness.log(), ["8 found true"]);
        assert!(harness.group(scene, 8).is_none());
    }

    #[test]
    fn find_or_load_refuses_a_group_of_the_other_mode() {
        let (mut harness, scene) = harness(&[(7, POS, PLAIN)], &[(7, "load_strategy = 2")]);
        assert!(find_or_load_group(&mut harness.world, scene, GroupId(7)).is_none());
        harness.world.resource_mut::<WorldState>().mode = WorldMode::Multi;
        assert!(find_or_load_group(&mut harness.world, scene, GroupId(7)).is_some());
    }

    #[test]
    fn a_group_loads_again_unless_unregistered_dead_or_replaced() {
        let replaceable = "is_replaceable = { value = true, version = 0, new_bin_only = false }";
        let dynamic = "dynamic_load = true";
        let groups = [7, 8, 10, 11].map(|id| (id, POS, PLAIN));
        let keys = [(8, dynamic), (10, replaceable), (11, dynamic)];
        let (mut harness, scene) = harness(&groups, &keys);
        let again = |harness: &Harness| {
            [7, 8, 10].map(|id| loads_again(&harness.world, scene, GroupId(id)))
        };
        assert_eq!(again(&harness), [true, false, true]);

        for id in [8, 11] {
            register_dynamic_group(&mut harness.world, OWNER, BIG_WORLD, GroupId(id), 0).unwrap();
        }

        set_group_dead(&mut harness.world, scene, GroupId(7));
        assert_eq!(again(&harness), [false, true, false]);
    }

    #[test]
    fn find_or_load_skips_a_replaceable_group_whose_replacement_is_registered() {
        let replaceable = "is_replaceable = { value = true, version = 0, new_bin_only = false }";
        let dynamic = (11, "dynamic_load = true");
        for (keys, found) in [
            (vec![(10, replaceable), dynamic], false),
            (vec![dynamic], true),
        ] {
            let (mut harness, scene) = harness(&[(10, POS, PLAIN), (11, POS, PLAIN)], &keys);
            register_dynamic_group(&mut harness.world, OWNER, BIG_WORLD, GroupId(11), 0).unwrap();

            let ten = find_or_load_group(&mut harness.world, scene, GroupId(10));

            assert_eq!(ten.is_some(), found);
        }
    }

    #[test]
    fn find_or_load_loads_a_group_whose_replacement_is_loaded_but_not_registered() {
        let replaceable = "is_replaceable = { value = true, version = 0, new_bin_only = false }";
        let (mut harness, scene) =
            harness(&[(10, POS, PLAIN), (11, POS, PLAIN)], &[(10, replaceable)]);
        harness.load(scene, 11);

        let ten = find_or_load_group(&mut harness.world, scene, GroupId(10));

        assert!(ten.is_some());
    }

    const CHAIN: &str = "replacements = { { id = 11, replace_groups = { 10 } }, \
        { id = 12, replace_groups = { 11 } } }";
    const REPLACEABLE: &str =
        "is_replaceable = { value = true, version = 0, new_bin_only = false }";
    const DYNAMIC: &str = "dynamic_load = true";
    const DYNAMIC_REPLACEABLE: &str = "dynamic_load = true, \
        is_replaceable = { value = true, version = 0, new_bin_only = false }";

    fn chain(entry_keys: &[(u32, &str)], registered: &[u32]) -> (Harness, Entity) {
        let groups = [(10, POS, PLAIN), (11, POS, PLAIN), (12, POS, PLAIN)];
        let setup = Setup {
            groups: &groups,
            entry_keys,
            replacements: CHAIN,
            ..Setup::default()
        };

        let mut harness = Harness::new(setup);
        let scene = harness.big_world();
        for group in registered {
            register_dynamic_group(&mut harness.world, OWNER, BIG_WORLD, GroupId(*group), 0)
                .unwrap();
        }

        (harness, scene)
    }

    #[test]
    fn a_set_where_one_group_replaces_another_cannot_register() {
        let (harness, scene) = chain(&[(10, REPLACEABLE), (11, DYNAMIC)], &[]);
        let ids = |groups: &[u32]| groups.iter().copied().map(GroupId).collect::<Vec<_>>();
        assert!(!can_register_groups(&harness.world, scene, &ids(&[10, 11])));
        assert!(can_register_groups(&harness.world, scene, &ids(&[10])));
    }

    #[test]
    fn a_registered_replacement_refuses_only_a_replaceable_group() {
        let (harness, scene) = chain(&[(10, REPLACEABLE), (11, DYNAMIC)], &[11]);
        assert!(!can_register_groups(&harness.world, scene, &[GroupId(10)]));
        let (harness, scene) = chain(&[(11, DYNAMIC)], &[11]);
        assert!(can_register_groups(&harness.world, scene, &[GroupId(10)]));
    }

    #[test]
    fn a_registered_replacement_that_is_itself_replaced_refuses_nothing() {
        let keys = [(10, REPLACEABLE), (11, DYNAMIC_REPLACEABLE), (12, DYNAMIC)];
        let (harness, scene) = chain(&keys, &[11, 12]);
        assert!(can_register_groups(&harness.world, scene, &[GroupId(10)]));
        assert!(!can_register_groups(&harness.world, scene, &[GroupId(11)]));
    }

    #[test]
    fn an_unregistered_replacement_refuses_nothing() {
        let (harness, scene) = chain(&[(10, REPLACEABLE), (11, DYNAMIC)], &[]);
        assert!(can_register_groups(&harness.world, scene, &[GroupId(10)]));
    }

    const MONSTERS: &str = r#"
monsters = {
    { config_id = 1, monster_id = 1, pos = { x = 150, y = 0, z = 150 }, level = 1 },
    { config_id = 2, monster_id = 1, pos = { x = 150, y = 0, z = 150 }, level = 1 },
    { config_id = 3, monster_id = 1, pos = { x = 150, y = 0, z = 150 }, level = 1, isOneoff = true },
    { config_id = 4, monster_id = 1, pos = { x = 150, y = 0, z = 150 }, level = 1 },
}
init_config = { suite = 1 }
suites = { { monsters = { 1, 2, 3 }, rand_weight = 100 } }
"#;

    fn monsters_alive(harness: &Harness, group: Entity) -> Vec<u32> {
        (1..=4)
            .filter(|config| {
                harness
                    .member(group, MemberKind::Monster, *config)
                    .is_some()
            })
            .collect()
    }

    #[test]
    fn refresh_all_monsters_spawns_the_monsters_outside_the_suite() {
        let (mut harness, scene) = harness(&[(7, POS, MONSTERS)], &[]);
        let group = harness.load(scene, 7);
        assert_eq!(monsters_alive(&harness, group), [1, 2, 3]);

        refresh_all_monsters(&mut harness.world, group).unwrap();
        harness.settle();

        assert_eq!(monsters_alive(&harness, group), [1, 2, 3, 4]);
    }

    #[test]
    fn refresh_all_monsters_respawns_only_the_first_dead_monster() {
        let (mut harness, scene) = harness(&[(7, POS, MONSTERS)], &[]);
        let group = harness.load(scene, 7);
        for config in [3, 2, 1] {
            let monster = harness.member(group, MemberKind::Monster, config).unwrap();
            harness.kill(monster);
        }

        refresh_all_monsters(&mut harness.world, group).unwrap();
        harness.settle();

        assert_eq!(monsters_alive(&harness, group), [1, 4]);
        let records = harness.world.get::<GroupRecords>(group).unwrap();
        let dead: Vec<_> = records.dead.iter().map(|(_, config)| config.0).collect();
        assert_eq!(dead, [2, 3]);
    }

    const ONEOFF_FIRST: &str = r#"
monsters = {
    { config_id = 1, monster_id = 1, pos = { x = 150, y = 0, z = 150 }, level = 1, isOneoff = true },
    { config_id = 2, monster_id = 1, pos = { x = 150, y = 0, z = 150 }, level = 1 },
    { config_id = 3, monster_id = 1, pos = { x = 150, y = 0, z = 150 }, level = 1 },
}
init_config = { suite = 1 }
suites = { { monsters = { 1, 2, 3 }, rand_weight = 100 } }
"#;

    #[test]
    fn refresh_all_monsters_passes_over_a_dead_one_off_to_the_next_dead_monster() {
        let (mut harness, scene) = harness(&[(7, POS, ONEOFF_FIRST)], &[]);
        let group = harness.load(scene, 7);
        for config in [1, 2, 3] {
            let monster = harness.member(group, MemberKind::Monster, config).unwrap();
            harness.kill(monster);
        }

        refresh_all_monsters(&mut harness.world, group).unwrap();
        harness.settle();

        assert_eq!(monsters_alive(&harness, group), [2]);
    }

    const OUTSIDE_FIRST: &str = r#"
monsters = {
    { config_id = 1, monster_id = 1, pos = { x = 150, y = 0, z = 150 }, level = 1 },
    { config_id = 2, monster_id = 1, pos = { x = 150, y = 0, z = 150 }, level = 1 },
}
init_config = { suite = 1 }
suites = { { monsters = { 2 }, rand_weight = 100 } }
"#;

    #[test]
    fn refresh_all_monsters_respawns_a_dead_suite_monster_over_a_dead_outside_one() {
        let (mut harness, scene) = harness(&[(7, POS, OUTSIDE_FIRST)], &[]);
        let group = harness.load(scene, 7);
        spawn_by_config(&mut harness.world, group, MemberKind::Monster, ConfigId(1)).unwrap();
        harness.settle();
        for config in [1, 2] {
            let monster = harness.member(group, MemberKind::Monster, config).unwrap();
            harness.kill(monster);
        }

        refresh_all_monsters(&mut harness.world, group).unwrap();
        harness.settle();

        assert_eq!(monsters_alive(&harness, group), [1, 2]);
        let records = harness.world.get::<GroupRecords>(group).unwrap();
        assert!(records.dead.is_empty());
    }

    #[test]
    fn refresh_all_monsters_clears_the_dead_record_of_a_monster_it_brings_back() {
        let (mut harness, scene) = harness(&[(7, POS, MONSTERS)], &[]);
        let group = harness.load(scene, 7);
        refresh_all_monsters(&mut harness.world, group).unwrap();
        harness.settle();
        for config in [4, 1] {
            let monster = harness.member(group, MemberKind::Monster, config).unwrap();
            harness.kill(monster);
        }

        refresh_all_monsters(&mut harness.world, group).unwrap();
        harness.settle();

        assert_eq!(monsters_alive(&harness, group), [1, 2, 3, 4]);
        let records = harness.world.get::<GroupRecords>(group).unwrap();
        assert!(records.dead.is_empty());
    }

    #[test]
    fn refresh_all_monsters_fills_the_living_monsters_hp() {
        let (mut harness, scene) = harness(&[(7, POS, MONSTERS)], &[]);
        let group = harness.load(scene, 7);
        let monster = harness.member(group, MemberKind::Monster, 1).unwrap();
        harness.give_hp(monster, 100.0);
        harness.world.entity_mut(monster).insert(Life::ALIVE);
        change_hp(
            &mut harness.world,
            monster,
            HpChange::new(-60.0, HpReason::SubGm),
        );

        refresh_all_monsters(&mut harness.world, group).unwrap();

        let props = harness.world.get::<FightProps>(monster).unwrap();
        assert_eq!(props.cur_hp(), 100.0);
    }

    #[test]
    fn find_or_load_inside_a_lua_call_loads_the_chunk_in_the_call() {
        let (mut harness, scene) = harness(&[(7, POS, FINDER), (8, POS, LOADED)], &[]);
        let seven = harness.load(scene, 7);
        harness.log();
        harness.raise(seven, EventType::LuaNotify, ScriptEvent::default());
        assert_eq!(harness.log(), ["7 found true", "8 loaded"]);
        assert!(harness.group(scene, 8).is_some());
    }

    #[test]
    fn find_or_load_inside_a_lua_call_loads_a_group_whose_script_the_cache_dropped() {
        let (mut harness, scene) = harness(&[(7, POS, FINDER), (8, POS, LOADED)], &[]);
        let seven = harness.load(scene, 7);
        harness.log();
        let cache = harness.world.resource::<ScriptInputs>().cache.clone();
        cache.evict_idle(Duration::ZERO, Instant::now());

        harness.raise(seven, EventType::LuaNotify, ScriptEvent::default());

        assert_eq!(harness.log(), ["7 found true", "8 loaded"]);
        assert!(harness.group(scene, 8).is_some());
    }
}
