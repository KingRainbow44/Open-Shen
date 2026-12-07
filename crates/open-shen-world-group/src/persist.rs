use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::persist::snapshot;
use open_shen_ecs::prelude::*;
use open_shen_protobuf::Message;
use open_shen_resources::GatherSaveType;
use open_shen_types::{BlockId, ConfigId, GroupId, SceneId, UnixMillis};
use open_shen_world_scene::scene::SceneRoot;
use tracing::debug;

use crate::api::spawn_by_config;
use crate::error::GroupError;
use crate::group::{Group, GroupIndex, GroupMembers, MemberKind};
use crate::load::{UnloadReason, UnregisterCleared, keeps_seeds, unload_group};
use crate::pool_tide::FromMonsterPool;
use crate::proto::{GroupIdList, GroupStateCompBin, MemberRef, OneoffRecord, SceneGroupsCompBin};
use crate::records::GroupRecords;
use crate::suite::{SuiteState, suite_script};
use crate::trigger::TriggerTable;
use crate::variable::Variables;

pub const GROUP_STATE: PersistEntry = PersistEntry {
    tag: "world-group/group",
    scope: PersistScope::Group,
    schema: SchemaVersion(1),
    steps: &[],
    changed: group_state_changed,
    save: save_group_state,
    load: load_group_state,
};

pub const SCENE_GROUPS: PersistEntry = PersistEntry {
    tag: "world-group/scene-groups",
    scope: PersistScope::WorldOwner,
    schema: SchemaVersion(1),
    steps: &[],
    changed: changed_on_root::<DeadGroups>,
    save: save_scene_groups,
    load: load_scene_groups,
};

/// On the world owner: groups `SetGroupDead` killed for good, by scene.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct DeadGroups(pub(crate) BTreeMap<SceneId, BTreeSet<GroupId>>);

impl DeadGroups {
    pub fn contains(&self, scene: SceneId, group: GroupId) -> bool {
        self.0
            .get(&scene)
            .is_some_and(|groups| groups.contains(&group))
    }
}

/// The host's block rows.
///
/// Guests' blocks are never loaded.
#[derive(Resource, Debug, Default)]
pub struct BlockStore(BTreeMap<BlockId, BlockState>);

#[derive(Debug, Default)]
pub struct BlockState {
    pub groups: BTreeMap<GroupId, SaveEnvelope>,
    pub dirty: bool,
}

#[derive(Debug, PartialEq)]
pub struct DirtyBlock {
    pub block: BlockId,
    pub groups: BTreeMap<GroupId, SaveEnvelope>,
}

impl BlockStore {
    pub fn group(&self, block: BlockId, group: GroupId) -> Option<&SaveEnvelope> {
        self.0.get(&block)?.groups.get(&group)
    }

    pub fn blocks(&self) -> impl Iterator<Item = (BlockId, &BTreeMap<GroupId, SaveEnvelope>)> {
        self.0.iter().map(|(block, state)| (*block, &state.groups))
    }

    pub(crate) fn store(&mut self, block: BlockId, group: GroupId, envelope: SaveEnvelope) {
        let state = self.0.entry(block).or_default();
        state.groups.insert(group, envelope);
        state.dirty = true;
    }

    pub(crate) fn remove(&mut self, block: BlockId, group: GroupId) {
        if let Some(state) = self.0.get_mut(&block)
            && state.groups.remove(&group).is_some()
        {
            state.dirty = true;
        }
    }
}

/// Called with the owner's block rows at each login.
///
/// A block already held is newer.
pub fn insert_loaded_blocks(
    world: &mut World,
    blocks: Vec<(BlockId, BTreeMap<GroupId, SaveEnvelope>)>,
) {
    let mut store = world.resource_mut::<BlockStore>();
    for (block, groups) in blocks {
        store
            .0
            .entry(block)
            .or_insert(BlockState { groups, dirty: false });
    }
}

/// Snapshots dirty loaded groups of block scenes into the store, then takes every dirty block.
pub fn collect_dirty_blocks(world: &mut World) -> Result<Vec<DirtyBlock>, GroupError> {
    let roots: Vec<(Entity, BlockId)> = {
        let mut query = world.query::<(Entity, &Group)>();
        query
            .iter(world)
            .filter(|(_, group)| !keeps_seeds(group.scene_kind))
            .map(|(entity, group)| (entity, group.block))
            .collect()
    };

    for (group, block) in roots {
        crate::load::store_group(world, group, block)?;
    }

    let mut store = world.resource_mut::<BlockStore>();
    let mut dirty = Vec::new();
    for (block, state) in &mut store.0 {
        if state.dirty {
            state.dirty = false;
            dirty.push(DirtyBlock { block: *block, groups: state.groups.clone() });
        }
    }

    Ok(dirty)
}

/// After a save dbgate never acknowledged.
pub fn mark_block_dirty(world: &mut World, block: BlockId) {
    if let Some(state) = world.resource_mut::<BlockStore>().0.get_mut(&block) {
        state.dirty = true;
    }
}

/// A dungeon or home scene's groups, kept by their owner instead of the block store.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GroupSeeds(pub BTreeMap<GroupId, SaveEnvelope>);

/// On an instance scene: the seeds `load_group` restores from, updated on unload.
#[derive(Component, Clone, Debug, Default)]
pub struct InstanceSeeds(pub GroupSeeds);

/// Every group root of the scene, over the seeds of groups not loaded now.
pub fn snapshot_groups(world: &mut World, scene: Entity) -> Result<GroupSeeds, GroupError> {
    let mut seeds = world
        .get::<InstanceSeeds>(scene)
        .map(|held| held.0.clone())
        .unwrap_or_default();
    let registry = world.resource::<RegistryRef>().0.clone();
    for (group_id, group) in world.resource::<GroupIndex>().of_scene(scene) {
        if world.get::<UnregisterCleared>(group).is_some() {
            continue;
        }
        let envelope = snapshot(world, registry.persist(), group)?.envelope;
        seeds.0.insert(group_id, envelope);
    }

    Ok(seeds)
}

/// The seeds take the place of the block store for that scene's groups.
pub fn load_instance_groups(world: &mut World, scene: Entity, seeds: &GroupSeeds) {
    world.entity_mut(scene).insert(InstanceSeeds(seeds.clone()));
}

/// Starts an instance over: groups unload unsaved and reload fresh, its dead groups recover.
pub fn reset_instance_groups(world: &mut World, scene: Entity) {
    world.entity_mut(scene).insert(InstanceSeeds::default());
    forget_dead_groups(world, scene);
    for (_, group) in world.resource::<GroupIndex>().of_scene(scene) {
        world.entity_mut(group).insert(UnregisterCleared);
        unload_group(world, group, UnloadReason::Replaced);
    }
}

/// The dead set lives on the scene, so a new dungeon scene starts without one.
fn forget_dead_groups(world: &mut World, scene: Entity) {
    let Some(scene_id) = world.get::<SceneRoot>(scene).map(|root| root.id) else {
        return;
    };

    let owner = world.resource::<WorldOwner>().uid;
    let Some(player) = world.resource::<PlayerIndex>().get(owner) else {
        return;
    };

    if let Some(mut dead) = world.get_mut::<DeadGroups>(player) {
        dead.0.remove(&scene_id);
    }
}

fn group_state_changed(cx: &DirtyCx) -> bool {
    changed_on_root::<SuiteState>(cx)
        || changed_on_root::<Variables>(cx)
        || changed_on_root::<GroupRecords>(cx)
        || changed_on_root::<TriggerTable>(cx)
        || changed_on_root::<GroupMembers>(cx)
}

/// The variables whose value differs from what the group script declares.
fn changed_variables(root: &EntityRef) -> BTreeMap<String, i64> {
    let mut variables = BTreeMap::new();
    if let (Some(held), Some(group)) = (root.get::<Variables>(), root.get::<Group>()) {
        for (name, value) in &held.0 {
            let declared = group
                .script
                .variables
                .iter()
                .find(|variable| &variable.name == name)
                .map(|variable| variable.value);
            if declared != Some(*value) {
                variables.insert(name.clone(), *value);
            }
        }
    }

    variables
}

fn save_group_state(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let root = cx.root();
    let state = root.get::<SuiteState>().cloned().unwrap_or_default();
    let records = root.get::<GroupRecords>().cloned().unwrap_or_default();
    let flow = root
        .get::<Group>()
        .is_some_and(|group| group.script.init_config.is_flow());
    if flow {
        // The suite enters its disk again at load, so nothing else stays.
        let bin = GroupStateCompBin {
            suite: state.main,
            last_refresh_ms: records.last_refresh.0,
            revise_level: records.revise_level,
            is_replaceable: records.is_replaceable,
            replaceable_version: records.replaceable_version,
            ..GroupStateCompBin::default()
        };
        bin.encode(out);

        return Ok(());
    }

    // Step 1: Merge the live trigger counts and the changed variables.
    let mut trigger_counts = records.trigger_counts.clone();
    if let Some(table) = root.get::<TriggerTable>() {
        trigger_counts.extend(table.counts());
    }

    let variables = changed_variables(&root);

    // Step 2: Encode the records into the save.
    let bin = GroupStateCompBin {
        suite: state.main,
        target_suite: state.target,
        extra_suites: state.extra.iter().copied().collect(),
        variables: variables.into_iter().collect(),
        dead: records.dead.iter().map(|key| member_ref(*key)).collect(),
        oneoff_dead: records
            .oneoff_dead
            .iter()
            .map(|(key, version)| OneoffRecord {
                member: Some(member_ref(*key)),
                version: *version,
                ..OneoffRecord::default()
            })
            .collect(),
        opened_chests: records.opened_chests.iter().map(|id| id.0).collect(),
        gather_refresh_ms: records
            .gather_refresh
            .iter()
            .map(|(id, at)| (id.0, at.0))
            .collect(),
        gather_save_refresh_ms: records
            .gather_save_refresh
            .iter()
            .map(|(save_type, at)| (*save_type as u32, at.0))
            .collect(),
        trigger_counts: trigger_counts
            .iter()
            .map(|(id, count)| (id.0, *count))
            .collect(),
        last_refresh_ms: records.last_refresh.0,
        revise_level: records.revise_level,
        is_replaceable: records.is_replaceable,
        replaceable_version: records.replaceable_version,
        persistent_extra: root
            .get::<GroupMembers>()
            .map(|members| {
                members
                    .of_kind(MemberKind::Monster)
                    .filter(|(_, monster)| cx.world().get::<FromMonsterPool>(*monster).is_none())
                    .map(|(id, _)| id.0)
                    .collect()
            })
            .unwrap_or_default(),
        ..GroupStateCompBin::default()
    };

    bin.encode(out);

    Ok(())
}

fn load_group_state(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let bin = GroupStateCompBin::decode(bytes)?;
    let state = SuiteState {
        main: bin.suite,
        target: bin.target_suite,
        extra: bin.extra_suites.iter().copied().collect(),
    };

    let records = GroupRecords {
        dead: bin.dead.iter().filter_map(member_key).collect(),
        oneoff_dead: bin
            .oneoff_dead
            .iter()
            .filter_map(|record| Some((member_key(record.member.as_ref()?)?, record.version)))
            .collect(),
        opened_chests: bin.opened_chests.iter().copied().map(ConfigId).collect(),
        gather_refresh: bin
            .gather_refresh_ms
            .iter()
            .map(|(id, at)| (ConfigId(*id), UnixMillis(*at)))
            .collect(),
        gather_save_refresh: bin
            .gather_save_refresh_ms
            .iter()
            .map(|(value, at)| (GatherSaveType::from_value(*value), UnixMillis(*at)))
            .filter(|(save_type, _)| *save_type != GatherSaveType::None)
            .collect(),
        trigger_counts: bin
            .trigger_counts
            .iter()
            .map(|(id, count)| (ConfigId(*id), *count))
            .collect(),
        last_refresh: UnixMillis(bin.last_refresh_ms),
        revise_level: bin.revise_level,
        is_replaceable: bin.is_replaceable,
        replaceable_version: bin.replaceable_version,
    };

    let variables = Variables(bin.variables.into_iter().collect());
    let monsters = SavedMonsters(bin.persistent_extra.into_iter().map(ConfigId).collect());
    let root = cx.root();
    cx.world()
        .entity_mut(root)
        .insert((state, records, variables, monsters));

    Ok(())
}

/// Read at load, gone once the entities or the clean ran.
#[derive(Component, Debug, Default)]
pub(crate) struct SavedMonsters(pub Vec<ConfigId>);

/// Spawns saved monsters the main suite lacks.
///
/// Consumes `SavedMonsters`.
pub(crate) fn respawn_saved_monsters(world: &mut World, group: Entity) {
    // Step 1: Pick the saved monsters to respawn.
    let Some(SavedMonsters(saved)) = world.entity_mut(group).take::<SavedMonsters>() else {
        return;
    };

    let (Some(held), Some(state), Some(records)) = (
        world.get::<Group>(group),
        world.get::<SuiteState>(group),
        world.get::<GroupRecords>(group),
    ) else {
        return;
    };

    let suite = suite_script(&held.script, state.main);
    let in_suite = |config: &ConfigId| suite.is_some_and(|script| script.monsters.contains(config));

    // Filter out dead one-off monsters.
    let dead_oneoff = |config: &ConfigId| {
        records
            .oneoff_dead
            .contains_key(&(MemberKind::Monster, *config))
    };

    let respawn: Vec<ConfigId> = saved
        .into_iter()
        .filter(|config| !in_suite(config) && !dead_oneoff(config))
        .collect();

    // Step 2: Spawn them.
    for config in respawn {
        if let Err(error) = spawn_by_config(world, group, MemberKind::Monster, config) {
            debug!("saved monster {config} dropped: {error}");
        }
    }
}

fn save_scene_groups(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let dead = cx.root().get::<DeadGroups>().cloned().unwrap_or_default();
    let bin = SceneGroupsCompBin {
        dead_groups: dead
            .0
            .iter()
            .map(|(scene, groups)| {
                let list = GroupIdList {
                    groups: groups.iter().map(|group| group.0).collect(),
                    ..GroupIdList::default()
                };
                (scene.0, list)
            })
            .collect(),
        ..SceneGroupsCompBin::default()
    };
    bin.encode(out);

    Ok(())
}

fn load_scene_groups(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let bin = SceneGroupsCompBin::decode(bytes)?;
    let dead = DeadGroups(
        bin.dead_groups
            .into_iter()
            .map(|(scene, list)| {
                let groups = list.groups.into_iter().map(GroupId).collect();
                (SceneId(scene), groups)
            })
            .collect(),
    );
    let root = cx.root();
    cx.world().entity_mut(root).insert(dead);

    Ok(())
}

fn member_ref((kind, config): (MemberKind, ConfigId)) -> MemberRef {
    let kind = match kind {
        MemberKind::Monster => 1,
        MemberKind::Gadget => 2,
        MemberKind::Npc => 3,
        MemberKind::Region => 0,
    };
    MemberRef { kind, config_id: config.0, ..MemberRef::default() }
}

pub(crate) fn member_key(member: &MemberRef) -> Option<(MemberKind, ConfigId)> {
    let kind = match member.kind {
        1 => MemberKind::Monster,
        2 => MemberKind::Gadget,
        3 => MemberKind::Npc,
        _ => return None,
    };
    Some((kind, ConfigId(member.config_id)))
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::time::Duration;

    use open_shen_types::Vec3;
    use open_shen_world_scene::scene::despawn_scene;

    use super::*;
    use crate::api::{is_group_dead, set_group_dead};
    use crate::load::{UnloadReason, unload_group};
    use crate::proto::SCHEMA_LOCK;
    use crate::spawn::RemoveMode;
    use crate::testing::{BIG_WORLD, Harness, OWNER, Setup};
    use crate::variable::{set_variable, variable};

    const GROUP: &str = r#"
variables = { { config_id = 1, name = "x", value = 0 }, { config_id = 2, name = "y", value = 4 } }
triggers = {
    { config_id = 11, name = "once", event = EventType.EVENT_TIMER_EVENT, source = "", action = "action_once", trigger_count = 2 },
}
init_config = { suite = 1 }
suites = { { triggers = { "once" }, rand_weight = 100 }, { rand_weight = 100 } }
function action_once(context, evt) Record(context, "once") end
"#;

    fn harness() -> (Harness, Entity) {
        let setup = Setup {
            groups: &[(7, Vec3::new(150.0, 0.0, 150.0), GROUP)],
            ..Setup::default()
        };
        let mut harness = Harness::new(setup);
        let scene = harness.big_world();

        (harness, scene)
    }

    fn home_harness() -> (Harness, Entity) {
        let setup = Setup {
            groups: &[(7, Vec3::new(150.0, 0.0, 150.0), GROUP)],
            world: WorldKind::Home,
            ..Setup::default()
        };
        let mut harness = Harness::new(setup);
        let home = harness.home();

        (harness, home)
    }

    fn unload(harness: &mut Harness, group: Entity) {
        unload_group(&mut harness.world, group, UnloadReason::OutOfRange);
        harness.settle();
    }

    #[test]
    fn schema_matches_the_lock_file() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("proto/schema.lock");
        open_shen_protobuf_compiler::lock::check(&path, SCHEMA_LOCK);
    }

    #[test]
    fn a_group_round_trips_through_the_block_store() {
        let (mut harness, scene) = harness();
        let group = harness.load(scene, 7);
        set_variable(&mut harness.world, group, "x", 3).unwrap();
        crate::suite::add_extra_suite(&mut harness.world, group, 2).unwrap();
        crate::load::set_group_replaceable(&mut harness.world, group, true);
        harness.raise(
            group,
            crate::consts::EventType::TimerEvent,
            Default::default(),
        );
        unload(&mut harness, group);
        let saved = harness
            .world
            .resource::<BlockStore>()
            .group(BlockId(1), GroupId(7));
        assert!(saved.is_some());

        let group = harness.load(scene, 7);
        assert_eq!(variable(&harness.world, group, "x"), Some(3));
        assert_eq!(variable(&harness.world, group, "y"), Some(4));
        let state = harness.world.get::<SuiteState>(group).unwrap();
        assert_eq!(
            (state.main, state.extra.iter().copied().collect::<Vec<_>>()),
            (1, vec![2])
        );
        let table = harness.world.get::<TriggerTable>(group).unwrap();
        assert_eq!(table.slot("once").unwrap().count, 1);
        assert!(
            harness
                .world
                .get::<GroupRecords>(group)
                .unwrap()
                .is_replaceable
        );
    }

    #[test]
    fn a_replaceable_flag_set_by_script_survives_a_reload_over_its_entry() {
        let setup = Setup {
            groups: &[(7, Vec3::new(150.0, 0.0, 150.0), GROUP)],
            entry_keys: &[(
                7,
                "is_replaceable = { value = false, version = 0, new_bin_only = false }",
            )],
            ..Setup::default()
        };

        let mut harness = Harness::new(setup);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        crate::load::set_group_replaceable(&mut harness.world, group, true);
        unload(&mut harness, group);

        let group = harness.load(scene, 7);
        let records = harness.world.get::<GroupRecords>(group).unwrap();
        assert_eq!(
            (records.is_replaceable, records.replaceable_version),
            (true, 1)
        );
    }

    const FLOW: &str = r#"
variables = { { config_id = 1, name = "x", value = 0 } }
triggers = {
    { config_id = 11, name = "once", event = EventType.EVENT_TIMER_EVENT, source = "", action = "action_once", trigger_count = 2 },
}
init_config = { io_type = 1, suite = 1 }
suite_disk = {
    [1] = { triggers = { "once" }, variables = { } },
    [2] = { triggers = { "once" }, variables = { } },
}
function action_once(context, evt) Record(context, "once") end
"#;

    #[test]
    fn a_flow_group_saves_only_its_suite() {
        let setup = Setup {
            groups: &[(7, Vec3::new(150.0, 0.0, 150.0), FLOW)],
            ..Setup::default()
        };

        let mut harness = Harness::new(setup);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        crate::suite::go_to_flow_suite(&mut harness.world, group, 2).unwrap();
        set_variable(&mut harness.world, group, "x", 3).unwrap();
        unload(&mut harness, group);

        let group = harness.load(scene, 7);
        assert_eq!(harness.world.get::<SuiteState>(group).unwrap().main, 2);
        assert_eq!(variable(&harness.world, group, "x"), Some(0));
    }

    const EXTRA: &str = r#"
monsters = {
    { config_id = 1, monster_id = 1, pos = { x = 150, y = 0, z = 150 } },
    { config_id = 2, monster_id = 1, pos = { x = 150, y = 0, z = 150 } },
    { config_id = 3, monster_id = 1, pos = { x = 150, y = 0, z = 150 } },
}
init_config = { suite = 1 }
suites = { { monsters = { 1 }, rand_weight = 100 }, { rand_weight = 100 } }
"#;

    fn extra_harness() -> (Harness, Entity) {
        let setup = Setup {
            groups: &[(7, Vec3::new(150.0, 0.0, 150.0), EXTRA)],
            ..Setup::default()
        };
        let mut harness = Harness::new(setup);
        let scene = harness.big_world();

        (harness, scene)
    }

    #[test]
    fn a_monster_made_outside_the_suites_comes_back_at_load_unless_it_died() {
        let (mut harness, scene) = extra_harness();
        let group = harness.load(scene, 7);
        for config in [2, 3] {
            spawn_by_config(
                &mut harness.world,
                group,
                MemberKind::Monster,
                ConfigId(config),
            )
            .unwrap();
        }

        let three = harness.member(group, MemberKind::Monster, 3).unwrap();
        harness.kill(three);
        unload(&mut harness, group);

        let group = harness.load(scene, 7);
        assert!(harness.member(group, MemberKind::Monster, 1).is_some());
        assert!(harness.member(group, MemberKind::Monster, 2).is_some());
        assert!(harness.member(group, MemberKind::Monster, 3).is_none());
    }

    #[test]
    fn a_monster_made_after_a_periodic_save_still_comes_back_at_load() {
        let (mut harness, scene) = extra_harness();
        let group = harness.load(scene, 7);
        collect_dirty_blocks(&mut harness.world).unwrap();
        spawn_by_config(&mut harness.world, group, MemberKind::Monster, ConfigId(2)).unwrap();
        unload(&mut harness, group);

        let group = harness.load(scene, 7);
        assert!(harness.member(group, MemberKind::Monster, 2).is_some());
    }

    /// Group 7 under the test pack's policy 1, so a load past 300 s picks the target suite.
    fn refreshing_harness(script: &str) -> (Harness, Entity) {
        let setup = Setup {
            groups: &[(7, Vec3::new(150.0, 0.0, 150.0), script)],
            entry_keys: &[(7, "refresh_id = 1")],
            ..Setup::default()
        };
        let mut harness = Harness::new(setup);
        let scene = harness.big_world();

        (harness, scene)
    }

    #[test]
    fn a_load_onto_another_suite_forgets_the_monsters_made_outside_it() {
        let (mut harness, scene) = refreshing_harness(EXTRA);
        let group = harness.load(scene, 7);
        spawn_by_config(&mut harness.world, group, MemberKind::Monster, ConfigId(2)).unwrap();
        harness.world.get_mut::<SuiteState>(group).unwrap().target = 2;
        unload(&mut harness, group);
        harness.advance(Duration::from_secs(301));

        let group = harness.load(scene, 7);
        assert_eq!(harness.world.get::<SuiteState>(group).unwrap().main, 2);
        assert!(harness.member(group, MemberKind::Monster, 2).is_none());
    }

    const EXTRA_SUITE: &str = r#"
monsters = {
    { config_id = 1, monster_id = 1, pos = { x = 150, y = 0, z = 150 } },
    { config_id = 2, monster_id = 1, pos = { x = 150, y = 0, z = 150 } },
    { config_id = 3, monster_id = 1, pos = { x = 150, y = 0, z = 150 } },
}
init_config = { suite = 1 }
suites = { { monsters = { 1 }, rand_weight = 100 }, { monsters = { 2, 3 }, rand_weight = 100 } }
"#;

    #[test]
    fn an_extra_suite_monster_killed_before_an_unload_stays_dead_at_load() {
        let setup = Setup {
            groups: &[(7, Vec3::new(150.0, 0.0, 150.0), EXTRA_SUITE)],
            ..Setup::default()
        };

        let mut harness = Harness::new(setup);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        crate::suite::add_extra_suite(&mut harness.world, group, 2).unwrap();
        let two = harness.member(group, MemberKind::Monster, 2).unwrap();
        harness.kill(two);
        unload(&mut harness, group);

        let group = harness.load(scene, 7);
        let state = harness.world.get::<SuiteState>(group).unwrap();
        assert!(state.extra.contains(&2));
        assert!(harness.member(group, MemberKind::Monster, 1).is_some());
        assert!(harness.member(group, MemberKind::Monster, 2).is_none());
        assert!(harness.member(group, MemberKind::Monster, 3).is_some());
    }

    #[test]
    fn an_unload_keeps_its_suite_monsters_alive_for_the_next_load() {
        let setup = Setup {
            groups: &[(7, Vec3::new(150.0, 0.0, 150.0), EXTRA_SUITE)],
            ..Setup::default()
        };

        let mut harness = Harness::new(setup);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        unload(&mut harness, group);

        let dead = crate::load::is_monster_dead(&harness.world, BIG_WORLD, GroupId(7), ConfigId(1));
        assert!(!dead);
        let group = harness.load(scene, 7);
        assert!(harness.member(group, MemberKind::Monster, 1).is_some());
    }

    #[test]
    fn a_suite_change_leaves_its_members_to_come_back_on_reload() {
        let setup = Setup {
            groups: &[(7, Vec3::new(150.0, 0.0, 150.0), EXTRA_SUITE)],
            ..Setup::default()
        };

        let mut harness = Harness::new(setup);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        crate::suite::go_to_suite(&mut harness.world, group, 2).unwrap();
        harness.settle();

        assert!(harness.member(group, MemberKind::Monster, 1).is_none());
        let records = harness.world.get::<GroupRecords>(group).unwrap();
        assert!(records.dead.is_empty());
        unload(&mut harness, group);
        let group = harness.load(scene, 7);
        crate::suite::go_to_suite(&mut harness.world, group, 1).unwrap();
        assert!(harness.member(group, MemberKind::Monster, 1).is_some());
    }

    #[test]
    fn a_script_removal_keeps_a_current_suite_member_dead_but_not_an_extra_one() {
        let setup = Setup {
            groups: &[(7, Vec3::new(150.0, 0.0, 150.0), EXTRA_SUITE)],
            ..Setup::default()
        };

        let mut harness = Harness::new(setup);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        crate::suite::add_extra_suite(&mut harness.world, group, 2).unwrap();
        for config in [1, 2] {
            let removed = crate::api::remove_by_config(
                &mut harness.world,
                group,
                MemberKind::Monster,
                ConfigId(config),
                RemoveMode::Silent,
            );
            assert!(removed);
        }

        harness.settle();

        let records = harness.world.get::<GroupRecords>(group).unwrap();
        assert!(records.dead.contains(&(MemberKind::Monster, ConfigId(1))));
        assert!(!records.dead.contains(&(MemberKind::Monster, ConfigId(2))));
        unload(&mut harness, group);
        let group = harness.load(scene, 7);
        assert!(harness.member(group, MemberKind::Monster, 1).is_none());
    }

    #[test]
    fn a_monster_killed_before_an_unload_reads_dead_from_the_saved_group() {
        let setup = Setup {
            groups: &[(7, Vec3::new(150.0, 0.0, 150.0), EXTRA_SUITE)],
            ..Setup::default()
        };

        let mut harness = Harness::new(setup);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        let one = harness.member(group, MemberKind::Monster, 1).unwrap();
        harness.kill(one);
        let dead = |harness: &Harness, config| {
            crate::load::is_monster_dead(&harness.world, BIG_WORLD, GroupId(7), ConfigId(config))
        };

        assert!(dead(&harness, 1));

        unload(&mut harness, group);

        assert!(dead(&harness, 1));
        assert!(!dead(&harness, 2));
    }

    const EXTRA_WAVE: &str = r#"
monsters = {
    { config_id = 1, monster_id = 1, pos = { x = 150, y = 0, z = 150 } },
    { config_id = 2, monster_id = 1, pos = { x = 150, y = 0, z = 150 } },
}
triggers = {
    { config_id = 11, name = "wave", event = EventType.EVENT_ANY_MONSTER_DIE, source = "", action = "" },
}
init_config = { suite = 1 }
suites = {
    { monsters = { 1 }, rand_weight = 100 },
    { monsters = { 2 }, triggers = { "wave" }, rand_weight = 100 },
    { rand_weight = 100 },
}
"#;

    #[test]
    fn a_load_onto_another_suite_drops_the_extra_suites() {
        let (mut harness, scene) = refreshing_harness(EXTRA_WAVE);
        let group = harness.load(scene, 7);
        crate::suite::add_extra_suite(&mut harness.world, group, 2).unwrap();
        harness.world.get_mut::<SuiteState>(group).unwrap().target = 3;
        unload(&mut harness, group);
        harness.advance(Duration::from_secs(301));

        let group = harness.load(scene, 7);
        let state = harness.world.get::<SuiteState>(group).unwrap();
        assert_eq!(state.main, 3);
        assert!(state.extra.is_empty());
        let table = harness.world.get::<TriggerTable>(group).unwrap();
        assert!(table.slot("wave").is_none());
        assert!(harness.member(group, MemberKind::Monster, 2).is_none());
    }

    #[test]
    fn unloading_a_changed_group_marks_its_block_dirty() {
        let (mut harness, scene) = harness();
        let group = harness.load(scene, 7);
        collect_dirty_blocks(&mut harness.world).unwrap();
        set_variable(&mut harness.world, group, "x", 3).unwrap();
        unload(&mut harness, group);
        assert!(harness.world.resource::<BlockStore>().0[&BlockId(1)].dirty);
    }

    #[test]
    fn collect_dirty_blocks_returns_each_dirty_block_once() {
        let (mut harness, scene) = harness();
        let group = harness.load(scene, 7);
        let first = collect_dirty_blocks(&mut harness.world).unwrap();
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].block, BlockId(1));
        assert!(collect_dirty_blocks(&mut harness.world).unwrap().is_empty());
        set_variable(&mut harness.world, group, "x", 5).unwrap();
        let again = collect_dirty_blocks(&mut harness.world).unwrap();
        assert_eq!(again.len(), 1);
    }

    #[test]
    fn instance_groups_round_trip_through_group_seeds() {
        let (mut harness, _) = harness();
        let dungeon = harness.dungeon();
        load_instance_groups(&mut harness.world, dungeon, &GroupSeeds::default());
        let group = harness.load(dungeon, 7);
        set_variable(&mut harness.world, group, "x", 8).unwrap();
        let seeds = snapshot_groups(&mut harness.world, dungeon).unwrap();
        assert!(seeds.0.contains_key(&GroupId(7)));
        unload(&mut harness, group);
        assert!(harness.world.resource::<BlockStore>().0.is_empty());

        let (mut other, _) = self::harness();
        let dungeon = other.dungeon();
        load_instance_groups(&mut other.world, dungeon, &seeds);
        let group = other.load(dungeon, 7);
        assert_eq!(variable(&other.world, group, "x"), Some(8));
    }

    #[test]
    fn a_dungeon_snapshot_leaves_out_a_group_its_unregister_cleared() {
        let (mut harness, _) = harness();
        let dungeon = harness.dungeon();
        load_instance_groups(&mut harness.world, dungeon, &GroupSeeds::default());
        let group = harness.load(dungeon, 7);
        harness.world.entity_mut(group).insert(UnregisterCleared);
        let seeds = snapshot_groups(&mut harness.world, dungeon).unwrap();
        assert!(!seeds.0.contains_key(&GroupId(7)));
    }

    #[test]
    fn a_reset_reloads_a_wanted_instance_group_without_its_state() {
        let (mut harness, _) = harness();
        let dungeon = harness.dungeon();
        load_instance_groups(&mut harness.world, dungeon, &GroupSeeds::default());
        harness.enter(OWNER, dungeon, Vec3::new(150.0, 0.0, 150.0));
        harness.tick();
        let group = harness.group(dungeon, 7).unwrap();
        set_variable(&mut harness.world, group, "x", 3).unwrap();

        reset_instance_groups(&mut harness.world, dungeon);
        harness.settle();

        let reloaded = harness.group(dungeon, 7).unwrap();
        assert_ne!(reloaded, group);
        assert_eq!(variable(&harness.world, reloaded, "x"), Some(0));
    }

    #[test]
    fn a_reset_recovers_only_the_groups_dead_in_its_scene() {
        let (mut harness, scene) = harness();
        let dungeon = harness.dungeon();
        load_instance_groups(&mut harness.world, dungeon, &GroupSeeds::default());
        harness.load(dungeon, 7);
        harness.load(scene, 7);
        set_group_dead(&mut harness.world, dungeon, GroupId(7));
        set_group_dead(&mut harness.world, scene, GroupId(7));
        harness.settle();

        reset_instance_groups(&mut harness.world, dungeon);
        harness.settle();

        assert!(!is_group_dead(&harness.world, dungeon, GroupId(7)));
        assert!(is_group_dead(&harness.world, scene, GroupId(7)));
    }

    #[test]
    fn a_dungeon_group_without_seeds_never_dirties_a_block() {
        let (mut harness, _) = harness();
        let dungeon = harness.dungeon();
        let group = harness.load(dungeon, 7);
        set_variable(&mut harness.world, group, "x", 3).unwrap();
        assert!(collect_dirty_blocks(&mut harness.world).unwrap().is_empty());
        unload(&mut harness, group);
        assert!(harness.world.resource::<BlockStore>().0.is_empty());
    }

    #[test]
    fn a_dungeon_group_keeps_its_state_while_the_dungeon_lives() {
        let (mut harness, _) = harness();
        let dungeon = harness.dungeon();
        let group = harness.load(dungeon, 7);
        set_variable(&mut harness.world, group, "x", 3).unwrap();
        unload(&mut harness, group);
        let group = harness.load(dungeon, 7);
        assert_eq!(variable(&harness.world, group, "x"), Some(3));
    }

    #[test]
    fn a_room_group_keeps_its_state_through_the_block_store() {
        let (mut harness, _) = harness();
        let room = harness.room();
        let group = harness.load(room, 7);
        set_variable(&mut harness.world, group, "x", 3).unwrap();
        unload(&mut harness, group);
        let group = harness.load(room, 7);
        assert_eq!(variable(&harness.world, group, "x"), Some(3));
        assert_eq!(collect_dirty_blocks(&mut harness.world).unwrap().len(), 1);
    }

    #[test]
    fn a_room_group_keeps_its_state_after_the_room_despawns() {
        let (mut harness, _) = harness();
        let room = harness.room();
        let group = harness.load(room, 7);
        set_variable(&mut harness.world, group, "x", 3).unwrap();
        despawn_scene(&mut harness.world, room);
        harness.advance(Duration::from_secs(1));
        assert!(harness.world.get_entity(group).is_err());
        let dirty = collect_dirty_blocks(&mut harness.world).unwrap();
        assert_eq!(dirty.len(), 1);
        assert!(dirty[0].groups.contains_key(&GroupId(7)));
        let room = harness.room();
        let group = harness.load(room, 7);
        assert_eq!(variable(&harness.world, group, "x"), Some(3));
    }

    #[test]
    fn a_room_group_unloading_when_the_room_despawns_still_saves() {
        let (mut harness, _) = harness();
        let room = harness.room();
        let group = harness.load(room, 7);
        set_variable(&mut harness.world, group, "x", 3).unwrap();
        unload_group(&mut harness.world, group, UnloadReason::OutOfRange);
        despawn_scene(&mut harness.world, room);
        harness.settle();
        assert!(harness.world.get_entity(group).is_err());
        let room = harness.room();
        let group = harness.load(room, 7);
        assert_eq!(variable(&harness.world, group, "x"), Some(3));
    }

    #[test]
    fn a_home_group_without_seeds_resets_after_an_unload() {
        let (mut harness, home) = home_harness();
        let group = harness.load(home, 7);
        set_variable(&mut harness.world, group, "x", 3).unwrap();
        unload(&mut harness, group);
        assert!(harness.world.get::<InstanceSeeds>(home).is_none());
        assert!(harness.world.resource::<BlockStore>().0.is_empty());
        let group = harness.load(home, 7);
        assert_eq!(variable(&harness.world, group, "x"), Some(0));
    }

    #[test]
    fn a_home_group_with_attached_seeds_keeps_its_state() {
        let (mut harness, home) = home_harness();
        load_instance_groups(&mut harness.world, home, &GroupSeeds::default());
        let group = harness.load(home, 7);
        set_variable(&mut harness.world, group, "x", 3).unwrap();
        unload(&mut harness, group);
        let group = harness.load(home, 7);
        assert_eq!(variable(&harness.world, group, "x"), Some(3));
    }

    #[test]
    fn a_loaded_block_never_replaces_one_the_store_holds() {
        let (mut harness, scene) = harness();
        let group = harness.load(scene, 7);
        set_variable(&mut harness.world, group, "x", 3).unwrap();
        unload(&mut harness, group);
        let older = BTreeMap::from([(GroupId(7), SaveEnvelope::default())]);
        insert_loaded_blocks(&mut harness.world, vec![(BlockId(1), older)]);
        let group = harness.load(scene, 7);
        assert_eq!(variable(&harness.world, group, "x"), Some(3));
    }

    #[test]
    fn a_dead_group_stays_dead_on_the_owner_save() {
        let (mut harness, scene) = harness();
        let group = harness.load(scene, 7);
        set_group_dead(&mut harness.world, scene, GroupId(7));
        harness.settle();
        assert!(harness.world.get_entity(group).is_err());
        let owner = harness.player(OWNER);
        let registry = harness.registry().clone();
        let envelope = registry
            .snapshot_player(&mut harness.world, owner)
            .unwrap()
            .envelope;
        let (world, owner) = harness.restore_owner(&envelope);
        let dead = world.get::<DeadGroups>(owner).unwrap();
        assert!(dead.contains(BIG_WORLD, GroupId(7)));
    }
}
