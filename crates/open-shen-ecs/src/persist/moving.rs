use open_shen_types::Uid;

use super::{PersistError, PersistRegistry, SaveEnvelope, snapshot};
use crate::prelude::*;

/// Snapshots the player, then despawns it with everything it owns.
///
/// Logout and transfer alike.
pub fn extract_player(
    world: &mut World,
    registry: &PersistRegistry,
    uid: Uid,
) -> Result<SaveEnvelope, PersistError> {
    let player = player_entity(world, uid)?;
    let outcome = snapshot(world, registry, player)?;
    world.despawn(player);

    Ok(outcome.envelope)
}

pub(crate) fn player_entity(world: &World, uid: Uid) -> Result<Entity, PersistError> {
    world
        .get_resource::<PlayerIndex>()
        .and_then(|index| index.get(uid))
        .ok_or(PersistError::NoSuchPlayer(uid))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use open_shen_types::UnixMillis;

    use super::*;
    use crate::persist::test_entries::*;
    use crate::persist::{WorldRole, restore_player};

    #[test]
    fn extract_removes_the_whole_tree_and_its_index_entries() {
        let mut world = world();
        let registry = registry(&[LEVEL, BAG, LINKS]);
        let before = entity_count(&mut world);
        let player = restore_player(
            &mut world,
            &registry,
            UID,
            &full_envelope(),
            WorldRole::Owner,
        )
        .unwrap();
        let avatar = world.resource::<GuidIndex>().get(guid(1)).unwrap();
        world.spawn(ChildOf(avatar));

        let envelope = extract_player(&mut world, &registry, UID).unwrap();
        assert_eq!(envelope, full_envelope());
        assert!(world.get_entity(player).is_err());
        assert_eq!(entity_count(&mut world), before);
        assert!(world.resource::<PlayerIndex>().is_empty());
        assert!(world.resource::<GuidIndex>().get(guid(1)).is_none());
        assert!(world.resource::<GuidIndex>().get(guid(2)).is_none());
        assert!(matches!(
            extract_player(&mut world, &registry, UID),
            Err(PersistError::NoSuchPlayer(UID))
        ));
    }

    #[test]
    fn a_player_moved_between_two_worlds_keeps_its_links() {
        let registry = registry(&[LEVEL, BAG, LINKS]);
        let mut source = world();
        let player = restore_player(
            &mut source,
            &registry,
            UID,
            &full_envelope(),
            WorldRole::Owner,
        )
        .unwrap();
        source.get_mut::<Level>(player).unwrap().0 = 9;
        let envelope = extract_player(&mut source, &registry, UID).unwrap();

        let mut target = world();
        target.spawn_batch((0..5).map(|_| Item(0)));
        let moved =
            restore_player(&mut target, &registry, UID, &envelope, WorldRole::Guest).unwrap();
        assert_eq!(target.get::<Level>(moved), Some(&Counter(9)));
        let links = &target.get::<Links>(moved).unwrap().0;
        let index = target.resource::<GuidIndex>();
        assert_eq!(
            links,
            &[index.get(guid(2)).unwrap(), index.get(guid(1)).unwrap()]
        );
        assert_eq!(target.get::<Item>(links[0]), Some(&Item(20)));
    }

    #[test]
    fn a_guest_keeps_its_world_owner_blobs_byte_for_byte_across_a_move() {
        let registry = registry(&[LEVEL, REALM]);
        let home = envelope(&[
            ("test/level", 1, level_bytes(3)),
            ("test/realm", 1, vec![8, 0, 0, 0]),
        ]);
        let mut host = world();
        let guest = restore_player(&mut host, &registry, UID, &home, WorldRole::Guest).unwrap();
        host.get_mut::<Level>(guest).unwrap().0 = 4;
        let back = extract_player(&mut host, &registry, UID).unwrap();
        assert_eq!(back.components["test/realm"], home.components["test/realm"]);
        assert_eq!(&*back.components["test/level"].data, level_bytes(4));

        let mut own = world();
        let owner = restore_player(&mut own, &registry, UID, &back, WorldRole::Owner).unwrap();
        assert_eq!(own.get::<Realm>(owner), Some(&Counter(8)));
    }

    #[test]
    fn timers_owned_by_an_extracted_player_never_fire() {
        let mut world = world();
        world.insert_resource(WallClock::new(UnixMillis(1_000)));
        world.init_resource::<Timers>();
        let registry = registry(&[LEVEL, BAG]);
        let player = restore_player(
            &mut world,
            &registry,
            UID,
            &full_envelope(),
            WorldRole::Owner,
        )
        .unwrap();
        let avatar = world.resource::<GuidIndex>().get(guid(1)).unwrap();
        for owner in [player, avatar] {
            schedule(
                &mut world,
                TimerSpec {
                    clock: Clock::Wall,
                    delay: Duration::from_millis(10),
                    repeat: Repeat::Once,
                    owner,
                    callback: |_, _| panic!("a timer of an extracted player fired"),
                    payload: 0,
                },
            )
            .unwrap();
        }

        extract_player(&mut world, &registry, UID).unwrap();
        world.resource_mut::<WallClock>().set(UnixMillis(2_000));
        assert_eq!(fire_due(&mut world, &mut |_| {}), 0);
    }
}
