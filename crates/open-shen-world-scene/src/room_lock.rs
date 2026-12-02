//! Official `PlayerRoomScene`'s lock: while it holds, the room sends its owner to the main scene.

use std::collections::BTreeMap;
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_types::{SceneId, SceneType};
use tracing::debug;

use crate::enter::{ScenePresence, TransferDest, TransferReason, begin_transfer, is_entering};
use crate::world::{WorldState, owned_world, owned_world_mut};

/// Official checks a room on its scene timer.
pub(crate) const ROOM_LOCK_PERIOD: Duration = Duration::from_secs(1);

/// Locks asked for while a guest, by room; they land once the player holds its own world.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct PendingRoomLocks(pub BTreeMap<SceneId, bool>);

/// Official `lockPlayerRoomScene` and its unlock on the own world from anywhere; false for -1.
pub fn set_room_locked(world: &mut World, player: Entity, scene_id: SceneId, locked: bool) -> bool {
    if world.resource::<WorldState>().main_scene == Some(scene_id) {
        debug!("the main scene is never locked");
        return false;
    }
    let data = world.resource::<GameData>().0.clone();
    let row = data.scene().scenes.get(scene_id);
    if !row.is_some_and(|row| row.scene_type == SceneType::Room) {
        debug!("scene {scene_id} is not a room, its lock is not set");
        return false;
    }
    let owner = world.resource::<WorldState>().owner;
    if world.get::<PlayerUid>(player) != Some(&PlayerUid(owner)) {
        let mut entity = world.entity_mut(player);
        let mut pending = entity.entry::<PendingRoomLocks>().or_default().into_mut();
        pending.0.insert(scene_id, locked);
        return true;
    }

    lock_owned_room(world, scene_id, locked)
}

/// The world owner's room; a refusal leaves the save untouched.
fn lock_owned_room(world: &mut World, scene_id: SceneId, locked: bool) -> bool {
    let Some(mut owned) = owned_world_mut(world) else {
        return false;
    };
    let Some(scene) = owned.bypass_change_detection().scenes.get_mut(&scene_id) else {
        debug!("room {scene_id} was never entered, its lock is not set");
        return false;
    };
    if locked && scene.room_locked {
        debug!("room {scene_id} is already locked");
        return false;
    }

    if scene.room_locked != locked {
        scene.room_locked = locked;
        owned.set_changed();
    }

    true
}

pub(crate) fn on_room_lock_timer(world: &mut World, _: Fired) {
    apply_pending_room_locks(world);
    expel_from_locked_room(world);
}

/// A guest's locks land, in room order, once the owner holds its own world again.
fn apply_pending_room_locks(world: &mut World) {
    let owner = world.resource::<WorldState>().owner;
    let Some(player) = world.resource::<PlayerIndex>().get(owner) else {
        return;
    };
    let pending = world.get::<PendingRoomLocks>(player);
    if pending.is_none_or(|pending| pending.0.is_empty()) || owned_world(world).is_none() {
        return;
    }

    let mut pending = world.get_mut::<PendingRoomLocks>(player);
    let pending = pending
        .as_mut()
        .map(|pending| std::mem::take(&mut pending.0));
    for (scene_id, locked) in pending.unwrap_or_default() {
        lock_owned_room(world, scene_id, locked);
    }
}

/// Official `PlayerRoomScene::onTimer`'s host branch: back to the main scene.
fn expel_from_locked_room(world: &mut World) {
    let state = world.resource::<WorldState>();
    let (owner, main_scene) = (state.owner, state.main_scene);
    let Some(player) = world.resource::<PlayerIndex>().get(owner) else {
        return;
    };
    let Some(scene_id) = world
        .get::<ScenePresence>(player)
        .map(|in_scene| in_scene.scene_id)
    else {
        return;
    };
    let (Some(owned), Some(main_scene)) = (owned_world(world), main_scene) else {
        return;
    };
    let locked = owned
        .scenes
        .get(&scene_id)
        .is_some_and(|scene| scene.room_locked);
    if !locked || is_entering(world, player) {
        return;
    }

    let saved = owned
        .scenes
        .get(&main_scene)
        .and_then(|scene| scene.owner_location);
    // Official `getPlayerLocation`: the last valid place, else the scene's born point.
    let dest = match saved {
        Some(saved) => TransferDest::Pos {
            scene_id: main_scene,
            pos: saved.last_valid_pos,
            rot: Some(saved.last_valid_rot),
        },
        None => TransferDest::Born {
            scene_id: main_scene,
        },
    };
    if let Err(code) = begin_transfer(world, player, dest, TransferReason::ForceQuitScene) {
        debug!("{owner} stays in locked room {scene_id}: {code:?}");
    }
}

#[cfg(test)]
mod tests {
    use open_shen_types::{Uid, Vec3};

    use super::*;
    use crate::enter::Entering;
    use crate::kind::SceneKind;
    use crate::plugin::BIG_WORLD_MAIN_SCENE;
    use crate::testing;
    use crate::world::{OwnedWorld, SceneLocation};

    const GUEST: Uid = Uid(20);

    fn room() -> TransferDest {
        TransferDest::Pos {
            scene_id: testing::ROOM,
            pos: Vec3::ZERO,
            rot: None,
        }
    }

    fn is_locked(harness: &testing::Harness, scene_id: SceneId) -> bool {
        let owned = owned_world(&harness.world).unwrap();
        owned
            .scenes
            .get(&scene_id)
            .is_some_and(|scene| scene.room_locked)
    }

    #[test]
    fn an_entered_room_locks_once_and_unlocks() {
        let mut harness = testing::harness();
        let owner = harness.player(harness.owner);
        harness.scene(testing::ROOM, SceneKind::Room);

        let locked = set_room_locked(&mut harness.world, owner, testing::ROOM, true);
        let again = set_room_locked(&mut harness.world, owner, testing::ROOM, true);
        let held = is_locked(&harness, testing::ROOM);
        let unlocked = set_room_locked(&mut harness.world, owner, testing::ROOM, false);

        assert_eq!((locked, again, held, unlocked), (true, false, true, true));
        assert!(!is_locked(&harness, testing::ROOM));
    }

    #[test]
    fn the_main_scene_an_unentered_room_and_a_dungeon_are_not_locked() {
        let mut harness = testing::harness();
        let owner = harness.player(harness.owner);
        harness.big_world();
        harness.scene(testing::DUNGEON, SceneKind::Dungeon);

        let main = set_room_locked(&mut harness.world, owner, BIG_WORLD_MAIN_SCENE, true);
        let unentered = set_room_locked(&mut harness.world, owner, testing::ROOM, true);
        let dungeon = set_room_locked(&mut harness.world, owner, testing::DUNGEON, true);

        assert_eq!((main, unentered, dungeon), (false, false, false));
        let owned = owned_world(&harness.world).unwrap();
        assert!(owned.scenes.values().all(|scene| !scene.room_locked));
    }

    #[test]
    fn a_home_owner_locks_its_own_room() {
        let mut harness = testing::harness();
        let owner = harness.player(harness.owner);
        harness.scene(testing::ROOM, SceneKind::Room);
        harness.world.resource_mut::<WorldOwner>().kind = WorldKind::Home;

        let locked = set_room_locked(&mut harness.world, owner, testing::ROOM, true);

        assert!(locked);
        assert!(is_locked(&harness, testing::ROOM));
    }

    #[test]
    fn a_refused_lock_leaves_the_save_untouched() {
        let mut harness = testing::harness();
        let owner = harness.player(harness.owner);
        harness.scene(testing::ROOM, SceneKind::Room);
        harness.scene(testing::DUNGEON, SceneKind::Dungeon);
        set_room_locked(&mut harness.world, owner, testing::ROOM, true);
        harness.world.increment_change_tick();
        let saved_at = |harness: &testing::Harness| {
            let owned = harness.world.entity(owner).get_ref::<OwnedWorld>().unwrap();
            owned.last_changed()
        };
        let before = saved_at(&harness);

        let again = set_room_locked(&mut harness.world, owner, testing::ROOM, true);
        let main = set_room_locked(&mut harness.world, owner, BIG_WORLD_MAIN_SCENE, true);
        let dungeon = set_room_locked(&mut harness.world, owner, testing::DUNGEON, true);

        assert_eq!((again, main, dungeon), (false, false, false));
        assert_eq!(saved_at(&harness), before);
    }

    #[test]
    fn a_guests_lock_waits_for_its_own_world_and_leaves_the_hosts_room() {
        let mut harness = testing::harness();
        let guest = harness.add_player(GUEST);
        harness.scene(testing::ROOM, SceneKind::Room);

        let locked = set_room_locked(&mut harness.world, guest, testing::ROOM, true);

        assert!(locked);
        assert!(!is_locked(&harness, testing::ROOM));
        let pending = harness.world.get::<PendingRoomLocks>(guest).unwrap();
        assert_eq!(pending.0, BTreeMap::from([(testing::ROOM, true)]));
    }

    #[test]
    fn a_pending_lock_lands_once_the_owner_holds_its_own_world() {
        let mut harness = testing::harness();
        let owner = harness.player(harness.owner);
        harness.scene(testing::ROOM, SceneKind::Room);
        let pending = PendingRoomLocks(BTreeMap::from([(testing::ROOM, true)]));
        harness.world.entity_mut(owner).insert(pending);

        apply_pending_room_locks(&mut harness.world);

        assert!(is_locked(&harness, testing::ROOM));
        let pending = harness.world.get::<PendingRoomLocks>(owner).unwrap();
        assert!(pending.0.is_empty());
    }

    #[test]
    fn a_locked_room_sends_its_owner_to_the_main_scenes_last_valid_place() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        let saved = SceneLocation {
            pos: Vec3::new(10.0, 20.0, 30.0),
            rot: Vec3::new(0.0, 90.0, 0.0),
            last_valid_pos: Vec3::new(11.0, 2.0, 3.0),
            last_valid_rot: Vec3::new(0.0, 45.0, 0.0),
        };
        harness.transfer(owner, room(), TransferReason::PersonalScene);
        let mut owned = harness.world.get_mut::<OwnedWorld>(owner).unwrap();
        owned
            .scenes
            .get_mut(&BIG_WORLD_MAIN_SCENE)
            .unwrap()
            .owner_location = Some(saved);
        expel_from_locked_room(&mut harness.world);
        let stayed = harness.world.get::<Entering>(owner).is_none();
        set_room_locked(&mut harness.world, owner, testing::ROOM, true);

        expel_from_locked_room(&mut harness.world);

        assert!(stayed);
        let entering = harness.world.get::<Entering>(owner).unwrap();
        assert_eq!(entering.reason, TransferReason::ForceQuitScene);
        assert_eq!(entering.dest.scene_id, BIG_WORLD_MAIN_SCENE);
        assert_eq!(
            (entering.dest.pos, entering.dest.rot),
            (saved.last_valid_pos, saved.last_valid_rot)
        );
    }

    #[test]
    fn a_locked_room_with_no_saved_main_scene_place_sends_its_owner_to_the_born_point() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        harness.transfer(owner, room(), TransferReason::PersonalScene);
        let mut owned = harness.world.get_mut::<OwnedWorld>(owner).unwrap();
        let main = owned.scenes.get_mut(&BIG_WORLD_MAIN_SCENE).unwrap();
        main.owner_location = None;
        set_room_locked(&mut harness.world, owner, testing::ROOM, true);

        expel_from_locked_room(&mut harness.world);

        let entering = harness.world.get::<Entering>(owner).unwrap();
        let layout = testing::layout();
        assert_eq!(entering.dest.scene_id, BIG_WORLD_MAIN_SCENE);
        assert_eq!(
            (entering.dest.pos, entering.dest.rot),
            (layout.born_pos, layout.born_rot)
        );
    }
}
