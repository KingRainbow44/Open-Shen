use open_shen_ecs::prelude::*;
use open_shen_types::{PeerId, Uid};

use crate::error::SceneError;
use crate::world::WorldState;

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Peer(pub PeerId);

const MAX_PEERS: usize = 4;

/// Slot 0 is peer 1, always the owner's.
#[derive(Resource, Default, Debug)]
pub struct Peers([Option<Uid>; MAX_PEERS]);

/// Per world, not per scene as official: a client cannot tell while each player holds one peer.
pub fn assign_peer(world: &mut World, player: Entity) -> Result<PeerId, SceneError> {
    if let Some(peer) = world.get::<Peer>(player) {
        return Ok(peer.0);
    }
    let uid = world
        .get::<PlayerUid>(player)
        .ok_or(SceneError::NotInScene(player))?
        .0;
    let owner = world.resource::<WorldState>().owner;
    let mut peers = world.resource_mut::<Peers>();
    let slot = if uid == owner {
        0
    } else {
        (1..peers.0.len())
            .find(|slot| peers.0[*slot].is_none())
            .ok_or(SceneError::WorldFull)?
    };
    peers.0[slot] = Some(uid);
    let peer = slot_peer(slot);
    world.entity_mut(player).insert(Peer(peer));
    Ok(peer)
}

pub fn release_peer(world: &mut World, player: Entity) {
    let Some(Peer(peer)) = world.entity_mut(player).take::<Peer>() else {
        return;
    };
    if let Some(slot) = peer_slot(peer) {
        world.resource_mut::<Peers>().0[slot] = None;
    }
}

pub fn host_peer(world: &World) -> Option<PeerId> {
    world.resource::<Peers>().0[0].map(|_| slot_peer(0))
}

pub fn peer_of(world: &World, uid: Uid) -> Option<PeerId> {
    let peers = &world.resource::<Peers>().0;
    peers
        .iter()
        .position(|held| *held == Some(uid))
        .map(slot_peer)
}

/// The player holding `peer`.
pub fn uid_of_peer(world: &World, peer: PeerId) -> Option<Uid> {
    world.resource::<Peers>().0[peer_slot(peer)?]
}

fn slot_peer(slot: usize) -> PeerId {
    PeerId(u32::try_from(slot).expect("slots are below MAX_PEERS") + 1)
}

fn peer_slot(peer: PeerId) -> Option<usize> {
    let slot = usize::try_from(peer.0.checked_sub(1)?).ok()?;
    (slot < MAX_PEERS).then_some(slot)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::WorldFullKick;
    use crate::testing;

    #[test]
    fn the_owner_gets_peer_one_and_guests_the_lowest_free() {
        let mut harness = testing::harness();
        let guest = harness.add_player(Uid(20));
        let world = &harness.world;
        assert_eq!(peer_of(world, harness.owner), Some(PeerId(1)));
        assert_eq!(peer_of(world, Uid(20)), Some(PeerId(2)));
        assert_eq!(world.get::<Peer>(guest), Some(&Peer(PeerId(2))));
        assert_eq!(host_peer(world), Some(PeerId(1)));
        assert_eq!(uid_of_peer(world, PeerId(2)), Some(Uid(20)));
        assert_eq!(assign_peer(&mut harness.world, guest).unwrap(), PeerId(2));
    }

    #[test]
    fn a_fifth_player_is_refused() {
        let mut harness = testing::harness();
        for uid in [20, 30, 40] {
            harness.add_player(Uid(uid));
        }
        let fifth = spawn_player(&mut harness.world, Uid(50)).unwrap();
        assert!(matches!(
            assign_peer(&mut harness.world, fifth),
            Err(SceneError::WorldFull)
        ));
        assert!(harness.world.get::<Peer>(fifth).is_none());
    }

    #[test]
    fn a_fifth_player_spawned_into_the_world_is_kicked() {
        let mut harness = testing::harness();
        for uid in [20, 30, 40, 50] {
            harness.add_player(Uid(uid));
        }
        harness.settle();
        assert_eq!(
            harness.events::<WorldFullKick>(),
            [WorldFullKick { uid: Uid(50) }]
        );
    }

    #[test]
    fn a_released_peer_is_reused() {
        let mut harness = testing::harness();
        let second = harness.add_player(Uid(20));
        harness.add_player(Uid(30));
        release_peer(&mut harness.world, second);
        assert_eq!(peer_of(&harness.world, Uid(20)), None);
        assert!(harness.world.get::<Peer>(second).is_none());

        harness.add_player(Uid(40));
        assert_eq!(peer_of(&harness.world, Uid(40)), Some(PeerId(2)));
    }
}
