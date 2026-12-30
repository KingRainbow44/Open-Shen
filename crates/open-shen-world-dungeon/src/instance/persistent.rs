//! A dungeon whose groups and points outlive its instance.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_protobuf::Message;
use open_shen_types::{DungeonId, GroupId, PointId, SceneId};
use open_shen_world_group::scripts::SceneScripts;
use open_shen_world_group::{
    GroupSeeds, is_group_dead, load_instance_groups, set_group_dead, snapshot_groups,
};
use open_shen_world_scene::world::{OwnedScene, OwnedWorld};
use tracing::warn;

use crate::enter::{QuitReason, quit};
use crate::instance::{DungeonScene, dungeon_of};
use crate::proto::{GroupSeedBin, PartBin, PersistentDungeonBin, PersistentDungeonsCompBin};

const PERSISTENT_SUBTYPE: &str = "SCENE_SUB_TYPE_PERSISTENT_DUNGEON";

/// On the world owner's player entity.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct PersistentDungeons(pub BTreeMap<DungeonId, PersistentState>);

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PersistentState {
    pub groups: GroupSeeds,
    pub way_points: Vec<PointId>,
    pub slip_points: Vec<PointId>,
    /// `create` clears the owner's dead set for the scene, so restore puts these back.
    pub dead_groups: BTreeSet<GroupId>,
}

/// Dormant while the owner visits as a guest: the host's dungeons are the host's.
pub const PERSISTENT_ENTRY: PersistEntry = PersistEntry {
    tag: "world-dungeon/persistent",
    scope: PersistScope::WorldOwner,
    schema: SchemaVersion(1),
    steps: &[],
    changed: changed_on_root::<PersistentDungeons>,
    save,
    load,
};

/// A scene's subtype decides whether it is a persistent dungeon scene.
pub fn is_persistent(world: &World, scene_id: SceneId) -> bool {
    let data = &world.resource::<GameData>().0;
    data.scene()
        .scenes
        .get(scene_id)
        .is_some_and(|row| row.subtype == PERSISTENT_SUBTYPE)
}

/// After `create` started the groups over: the owner's stored groups, dead set and points.
pub(crate) fn restore(world: &mut World, scene: Entity) {
    let Some(def) = world
        .get::<DungeonScene>(scene)
        .map(|instance| &instance.def)
    else {
        return;
    };

    let (dungeon_id, scene_id) = (def.id, def.scene_id);
    if !is_persistent(world, scene_id) {
        return;
    }

    let Some(state) = owner(world)
        .and_then(|owner| world.get::<PersistentDungeons>(owner))
        .and_then(|held| held.0.get(&dungeon_id))
        .cloned()
    else {
        return;
    };

    load_instance_groups(world, scene, &state.groups);
    for group in &state.dead_groups {
        set_group_dead(world, scene, *group);
    }

    if let Some(mut instance) = world.get_mut::<DungeonScene>(scene) {
        instance.way_points = state.way_points;
        instance.slip_points = state.slip_points;
    }
}

/// Runs while the groups still exist, so they are saved with the scene.
pub(crate) fn on_scene_despawning(world: &mut World, scene: Entity) {
    let Some(instance) = world.get::<DungeonScene>(scene) else {
        return;
    };

    let dungeon_id = instance.def.id;
    if !is_persistent(world, instance.def.scene_id) {
        return;
    }

    let Some(owner) = owner(world) else {
        warn!("persistent dungeon {dungeon_id} closed without its owner, not saved");
        return;
    };

    store(world, scene, owner);
}

/// Saves the live scene before a save of the world owner, where a guest's save changes nothing.
pub fn snapshot_live(world: &mut World, player: Entity) {
    let mut instances = world.query::<(Entity, &DungeonScene)>();
    let scenes: Vec<Entity> = instances
        .iter(world)
        .filter(|(_, instance)| is_persistent(world, instance.def.scene_id))
        .map(|(scene, _)| scene)
        .collect();
    if scenes.is_empty() || owner(world) != Some(player) {
        return;
    }

    for scene in scenes {
        store(world, scene, player);
    }
}

/// The owner's stored scene goes.
pub fn reset_scene(world: &mut World, owner: Entity, scene_id: SceneId) {
    forget_stored(world, owner, scene_id);
    if let Some(mut owned) = world.get_mut::<OwnedWorld>(owner)
        && let Some(scene) = owned.scenes.get_mut(&scene_id)
    {
        // Kept, not removed: `scene_tags_reachable` finds a dungeon scene by its entry here.
        *scene = OwnedScene::default();
    }

    let mut instances = world.query::<(Entity, &DungeonScene)>();
    let live: Vec<Entity> = instances
        .iter(world)
        .filter(|(_, instance)| instance.def.scene_id == scene_id)
        .map(|(scene, _)| scene)
        .collect();
    for scene in &live {
        if let Some(mut instance) = world.get_mut::<DungeonScene>(*scene) {
            instance.mark_reset = true;
        }
    }

    let inside = dungeon_of(world, owner).is_some_and(|scene| live.contains(&scene));

    if inside && let Err(error) = quit(world, owner, QuitReason::Reset) {
        warn!("the owner stays in reset scene {scene_id}: {error}");
    }
}

/// Touches the owner only when a dungeon of the scene is stored, so a no-op leaves no save.
fn forget_stored(world: &mut World, owner: Entity, scene_id: SceneId) {
    let data = world.resource::<GameData>().0.clone();
    let of_scene = |dungeon: &DungeonId| {
        data.dungeon()
            .dungeons
            .get(*dungeon)
            .is_some_and(|row| row.scene_id == scene_id)
    };

    let stored = world
        .get::<PersistentDungeons>(owner)
        .is_some_and(|held| held.0.keys().any(of_scene));

    if stored && let Some(mut held) = world.get_mut::<PersistentDungeons>(owner) {
        held.0.retain(|dungeon, _| !of_scene(dungeon));
    }
}

/// Written only on a change, so a save does not leave the owner dirty for the next one.
fn store(world: &mut World, scene: Entity, owner: Entity) {
    let Some(instance) = world.get::<DungeonScene>(scene) else {
        return;
    };

    if instance.mark_reset {
        return;
    }

    let (dungeon_id, scene_id) = (instance.def.id, instance.def.scene_id);
    let points = (instance.way_points.clone(), instance.slip_points.clone());
    let groups = match snapshot_groups(world, scene) {
        Ok(groups) => groups,
        Err(error) => {
            warn!("persistent dungeon {dungeon_id} groups not saved: {error}");
            return;
        }
    };

    let (way_points, slip_points) = points;
    let state = PersistentState {
        groups,
        way_points,
        slip_points,
        dead_groups: dead_groups(world, scene, scene_id),
    };

    let held = world.get::<PersistentDungeons>(owner);
    if held.and_then(|held| held.0.get(&dungeon_id)) == Some(&state) {
        return;
    }

    let mut owner = world.entity_mut(owner);
    let mut held = owner.entry::<PersistentDungeons>().or_default().into_mut();
    held.0.insert(dungeon_id, state);
}

fn dead_groups(world: &World, scene: Entity, scene_id: SceneId) -> BTreeSet<GroupId> {
    let Some(groups) = world
        .get_resource::<SceneScripts>()
        .and_then(|scripts| scripts.0.get(&scene_id))
    else {
        return BTreeSet::new();
    };
    groups
        .entries
        .keys()
        .copied()
        .filter(|group| is_group_dead(world, scene, *group))
        .collect()
}

fn owner(world: &World) -> Option<Entity> {
    let uid = world.resource::<WorldOwner>().uid;
    world.resource::<PlayerIndex>().get(uid)
}

fn save(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let Some(held) = cx.root().get::<PersistentDungeons>() else {
        return Ok(());
    };

    let dungeons = held
        .0
        .iter()
        .map(|(id, state)| PersistentDungeonBin {
            dungeon_id: id.0,
            groups: state
                .groups
                .0
                .iter()
                .map(|(group, envelope)| (group.0, seed_bin(envelope)))
                .collect(),
            way_points: state.way_points.iter().map(|point| point.0).collect(),
            slip_points: state.slip_points.iter().map(|point| point.0).collect(),
            dead_groups: state.dead_groups.iter().map(|group| group.0).collect(),
            ..PersistentDungeonBin::default()
        })
        .collect();
    PersistentDungeonsCompBin { dungeons, ..PersistentDungeonsCompBin::default() }.encode(out);

    Ok(())
}

fn seed_bin(envelope: &SaveEnvelope) -> GroupSeedBin {
    let parts = envelope
        .components
        .iter()
        .map(|(tag, blob)| {
            let part = PartBin {
                schema: u32::from(blob.schema.0),
                data: blob.data.to_vec(),
                ..PartBin::default()
            };
            (tag.clone(), part)
        })
        .collect();
    GroupSeedBin { parts, ..GroupSeedBin::default() }
}

fn load(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let bin = PersistentDungeonsCompBin::decode(bytes)?;
    let mut held = PersistentDungeons::default();
    for dungeon in bin.dungeons {
        let mut groups = GroupSeeds::default();
        for (group, seed) in dungeon.groups {
            groups.0.insert(GroupId(group), envelope_of(seed)?);
        }

        let state = PersistentState {
            groups,
            way_points: dungeon.way_points.into_iter().map(PointId).collect(),
            slip_points: dungeon.slip_points.into_iter().map(PointId).collect(),
            dead_groups: dungeon.dead_groups.into_iter().map(GroupId).collect(),
        };

        held.0.insert(DungeonId(dungeon.dungeon_id), state);
    }

    let root = cx.root();
    cx.world().entity_mut(root).insert(held);

    Ok(())
}

fn envelope_of(seed: GroupSeedBin) -> Result<SaveEnvelope, PartError> {
    let mut envelope = SaveEnvelope::default();
    for (tag, part) in seed.parts {
        let schema = u16::try_from(part.schema).map_err(|_| PartError::Invalid("part schema"))?;
        let blob = StoredBlob {
            schema: SchemaVersion(schema),
            data: part.data.into(),
        };
        envelope.components.insert(tag, blob);
    }

    Ok(envelope)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use open_shen_ecs::persist::WorldRole;
    use open_shen_proto::game::{DungeonWayPointActivateReq, DungeonWayPointActivateRsp};
    use open_shen_world_group::{is_group_dead, set_group_dead, set_variable, variable};

    use open_shen_world_scene::ids::SceneTagId;
    use open_shen_world_scene::scene::tags::{SceneTagOp, TagOp};
    use open_shen_world_scene::weather::WeatherAreas;
    use open_shen_world_scene::world::spring::SpringPool;
    use open_shen_world_scene::world::{OwnedScene, OwnedWorld, SceneLocation};

    use super::*;
    use crate::instance::reset;
    use crate::revive::points::set_story_revive;
    use crate::testing::{
        BIG_WORLD, DUNGEON_SCENE, FIGHT, GUEST, Harness, OWNER, SETTLE_GROUP_ID, STORY, WAY_POINT,
    };

    fn state() -> PersistentState {
        let blob = StoredBlob {
            schema: SchemaVersion(2),
            data: b"\x08\x01".as_slice().into(),
        };
        let envelope = SaveEnvelope {
            components: [("world-group/state".to_owned(), blob)].into(),
        };

        PersistentState {
            groups: GroupSeeds([(GroupId(7), envelope)].into()),
            way_points: vec![PointId(3), PointId(1)],
            slip_points: vec![PointId(2)],
            dead_groups: [GroupId(9)].into(),
        }
    }

    /// The owner's entry restored onto the guest's uid, as `role`.
    fn reload(role: WorldRole) -> Option<PersistentDungeons> {
        let mut harness = Harness::new();
        let held = PersistentDungeons([(FIGHT, state())].into());
        let owner = harness.player(OWNER);
        harness.world.entity_mut(owner).insert(held);

        let mut envelope = harness.snapshot(OWNER);
        envelope
            .components
            .retain(|tag, _| tag == PERSISTENT_ENTRY.tag);
        harness.restore_saved(GUEST, &envelope, role);

        let guest = harness.player(GUEST);

        harness.world.get::<PersistentDungeons>(guest).cloned()
    }

    /// Enters, sets a group variable and a way point, then quits and enters again.
    fn reenter(harness: &mut Harness) -> Entity {
        harness.enter(OWNER, FIGHT);
        let group = harness.load_settle_group();
        set_variable(&mut harness.world, group, "x", 5).unwrap();
        let req = DungeonWayPointActivateReq {
            way_point_id: WAY_POINT.0,
            ..DungeonWayPointActivateReq::default()
        };

        let _: DungeonWayPointActivateRsp = harness.request(OWNER, req);
        let player = harness.player(OWNER);
        quit(&mut harness.world, player, QuitReason::Client).unwrap();
        harness.settle();
        harness.arrive(OWNER);
        assert_eq!(harness.dungeon_scene(), None);

        harness.enter(OWNER, FIGHT);

        harness.load_settle_group()
    }

    #[test]
    fn schema_matches_the_lock_file() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("proto/schema.lock");
        open_shen_protobuf_compiler::lock::check(&path, crate::proto::SCHEMA_LOCK);
    }

    #[test]
    fn persistent_dungeons_comp_bin_encodes_to_the_golden_bytes() {
        let bytes = b"\x0a\x1a\x08\x06\x12\x10\x08\x07\x12\x0c\x0a\x0a\x0a\x01t\x12\x05\x08\x01\x12\x01\x01\
                      \x1a\x01\x01\x22\x01\x02";
        let bin = PersistentDungeonsCompBin::decode(bytes).unwrap();

        let part = PartBin { schema: 1, data: vec![1], ..PartBin::default() };
        let seed = GroupSeedBin {
            parts: [("t".to_owned(), part)].into(),
            ..GroupSeedBin::default()
        };

        let dungeon = PersistentDungeonBin {
            dungeon_id: 6,
            groups: [(7, seed)].into(),
            way_points: vec![1],
            slip_points: vec![2],
            ..PersistentDungeonBin::default()
        };

        assert_eq!(bin.dungeons, [dungeon]);
        assert_eq!(bin.encode_to_vec(), bytes);
    }

    #[test]
    fn persistent_state_round_trips_through_its_entry() {
        let loaded = reload(WorldRole::Owner);

        assert_eq!(loaded, Some(PersistentDungeons([(FIGHT, state())].into())));
    }

    #[test]
    fn a_guest_keeps_persistent_dungeons_dormant() {
        let loaded = reload(WorldRole::Guest);

        assert_eq!(loaded, None);
    }

    #[test]
    fn a_persistent_subtype_scene_makes_a_persistent_dungeon() {
        let mut harness = Harness::persistent();

        let group = reenter(&mut harness);

        assert_eq!(variable(&harness.world, group, "x"), Some(5));
        assert_eq!(harness.instance().way_points, [WAY_POINT]);
        let owner = harness.player(OWNER);
        let held = harness.world.get::<PersistentDungeons>(owner).unwrap();
        assert!(held.0.contains_key(&FIGHT));
    }

    #[test]
    fn a_persistent_dungeon_keeps_its_way_points_but_forgets_the_storys_revive_spot() {
        let mut harness = Harness::persistent();
        inside(&mut harness);
        set_story_revive(&mut harness.world, DUNGEON_SCENE, STORY);
        let player = harness.player(OWNER);
        quit(&mut harness.world, player, QuitReason::Client).unwrap();
        harness.settle();
        harness.arrive(OWNER);

        harness.enter(OWNER, FIGHT);

        assert_eq!(harness.instance().way_points, [WAY_POINT]);
        assert_eq!(harness.instance().story_revive, None);
    }

    #[test]
    fn a_dead_group_stays_dead_across_a_persistent_reentry() {
        let mut harness = Harness::persistent();
        let scene = harness.enter(OWNER, FIGHT);
        harness.load_settle_group();
        assert!(set_group_dead(&mut harness.world, scene, SETTLE_GROUP_ID));
        let player = harness.player(OWNER);
        quit(&mut harness.world, player, QuitReason::Client).unwrap();
        harness.settle();
        harness.arrive(OWNER);

        let scene = harness.enter(OWNER, FIGHT);

        assert!(is_group_dead(&harness.world, scene, SETTLE_GROUP_ID));
    }

    /// The owner inside the persistent dungeon with group 7's `x` at 5 and a way point.
    fn inside(harness: &mut Harness) {
        harness.enter(OWNER, FIGHT);
        let group = harness.load_settle_group();
        set_variable(&mut harness.world, group, "x", 5).unwrap();
        let req = DungeonWayPointActivateReq {
            way_point_id: WAY_POINT.0,
            ..DungeonWayPointActivateReq::default()
        };

        let _: DungeonWayPointActivateRsp = harness.request(OWNER, req);
    }

    #[test]
    fn a_live_persistent_dungeon_reaches_the_owners_save_before_it_closes() {
        let mut harness = Harness::persistent();
        inside(&mut harness);
        let owner = harness.player(OWNER);

        snapshot_live(&mut harness.world, owner);
        let mut envelope = harness.snapshot(OWNER);
        envelope
            .components
            .retain(|tag, _| tag == PERSISTENT_ENTRY.tag);
        harness.restore_saved(GUEST, &envelope, WorldRole::Owner);

        let guest = harness.player(GUEST);
        let held = harness.world.get::<PersistentDungeons>(guest).unwrap();
        let state = &held.0[&FIGHT];
        assert!(state.groups.0.contains_key(&SETTLE_GROUP_ID));
        assert_eq!(state.way_points, [WAY_POINT]);
    }

    #[test]
    fn a_guests_save_leaves_the_owners_entry_alone() {
        let mut harness = Harness::persistent();
        inside(&mut harness);
        let guest = harness.add_guest();

        snapshot_live(&mut harness.world, guest);

        let owner = harness.player(OWNER);
        let held = harness.world.get::<PersistentDungeons>(owner);
        assert!(held.is_none_or(|held| held.0.is_empty()));
        assert!(harness.world.get::<PersistentDungeons>(guest).is_none());
    }

    #[test]
    fn an_unchanged_live_dungeon_leaves_the_owner_clean_after_a_save() {
        let mut harness = Harness::persistent();
        inside(&mut harness);
        let owner = harness.player(OWNER);
        snapshot_live(&mut harness.world, owner);
        harness.snapshot(OWNER);

        snapshot_live(&mut harness.world, owner);

        assert_eq!(harness.needs_save(OWNER), SaveNeed::Clean);
    }

    #[test]
    fn a_reset_scene_starts_its_persistent_dungeon_over() {
        let mut harness = Harness::persistent();
        inside(&mut harness);
        let owner = harness.player(OWNER);
        quit(&mut harness.world, owner, QuitReason::Client).unwrap();
        harness.settle();
        harness.arrive(OWNER);

        reset_scene(&mut harness.world, owner, DUNGEON_SCENE);
        harness.enter(OWNER, FIGHT);
        let group = harness.load_settle_group();

        assert_eq!(variable(&harness.world, group, "x"), Some(0));
        assert!(harness.instance().way_points.is_empty());
    }

    #[test]
    fn a_reset_scene_sends_the_owner_out_of_its_live_instance_unstored() {
        let mut harness = Harness::persistent();
        inside(&mut harness);
        let owner = harness.player(OWNER);

        reset_scene(&mut harness.world, owner, DUNGEON_SCENE);
        let leaving = harness
            .entering(OWNER)
            .map(|entering| entering.dest.scene_id);
        snapshot_live(&mut harness.world, owner);
        harness.settle();
        harness.arrive(OWNER);

        assert_eq!(leaving, Some(BIG_WORLD));
        let held = harness.world.get::<PersistentDungeons>(owner);
        assert!(held.is_none_or(|held| held.0.is_empty()));
    }

    #[test]
    fn an_instance_restarted_in_place_after_a_reset_is_stored_again() {
        let mut harness = Harness::persistent();
        inside(&mut harness);
        let owner = harness.player(OWNER);
        let scene = harness.dungeon_scene().unwrap();
        harness
            .world
            .get_mut::<DungeonScene>(scene)
            .unwrap()
            .mark_reset = true;

        reset(&mut harness.world, scene);
        snapshot_live(&mut harness.world, owner);

        let held = harness.world.get::<PersistentDungeons>(owner).unwrap();
        assert!(held.0.contains_key(&FIGHT));
    }

    #[test]
    fn a_reset_scene_clears_the_owners_world_state_of_the_scene_but_keeps_its_entry() {
        let mut harness = Harness::persistent();
        let owner = harness.player(OWNER);
        let tag = SceneTagOp { tag: SceneTagId(2236), op: TagOp::Add };
        let dirty = OwnedScene {
            owner_location: Some(SceneLocation::default()),
            tag_ops: vec![tag],
            weather_areas: Some(WeatherAreas::default()),
            room_locked: false,
            spring: SpringPool { cur: 1.0, last_recover_ms: 1 },
        };

        let other = OwnedScene { tag_ops: vec![tag], ..OwnedScene::default() };
        let owned = OwnedWorld {
            scenes: [(DUNGEON_SCENE, dirty), (BIG_WORLD, other.clone())].into(),
            ..OwnedWorld::default()
        };

        harness.world.entity_mut(owner).insert(owned);

        reset_scene(&mut harness.world, owner, DUNGEON_SCENE);

        let owned = harness.world.get::<OwnedWorld>(owner).unwrap();
        assert_eq!(
            owned.scenes.get(&DUNGEON_SCENE),
            Some(&OwnedScene::default())
        );
        assert_eq!(owned.scenes.get(&BIG_WORLD), Some(&other));
    }

    #[test]
    fn a_dungeon_without_the_subtype_starts_over() {
        let mut harness = Harness::new();

        let group = reenter(&mut harness);

        assert_eq!(variable(&harness.world, group, "x"), Some(0));
        assert!(harness.instance().way_points.is_empty());
        let owner = harness.player(OWNER);
        let held = harness.world.get::<PersistentDungeons>(owner);
        assert!(held.is_none_or(|held| held.0.is_empty()));
    }
}
