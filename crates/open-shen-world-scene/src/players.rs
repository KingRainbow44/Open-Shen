//! World and scene player lists for co-op peers.

use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    HostPlayerNotify, PlayerRTTInfo, ScenePlayerInfo, ScenePlayerInfoNotify, WorldPlayerInfoNotify,
    WorldPlayerRTTNotify,
};
use open_shen_types::{PeerId, Uid};

use crate::peer::{Peer, host_peer};
use crate::scene::{SceneRoot, players_in_scene};
use crate::world::WorldState;

/// Players holding a peer, in peer order.
pub(crate) fn world_players(world: &World) -> Vec<(Uid, Entity)> {
    let Some(mut players) = world.try_query::<(Entity, &PlayerUid, &Peer)>() else {
        return Vec::new();
    };

    let mut players: Vec<(PeerId, Uid, Entity)> = players
        .iter(world)
        .map(|(player, uid, peer)| (peer.0, uid.0, player))
        .collect();
    players.sort_by_key(|(peer, _, _)| *peer);

    players
        .into_iter()
        .map(|(_, uid, player)| (uid, player))
        .collect()
}

pub(crate) fn world_player_info(world: &World) -> WorldPlayerInfoNotify {
    let players = world_players(world);
    WorldPlayerInfoNotify {
        player_uid_list: players.iter().map(|(uid, _)| uid.0).collect(),
        player_info_list: players
            .iter()
            .map(|(_, player)| card(world, *player))
            .collect(),
        ..WorldPlayerInfoNotify::default()
    }
}

pub(crate) const RTT_PERIOD: Duration = Duration::from_secs(1);

/// The rtt until the gate's first stamp: -1 in a `u32`.
const UNSTAMPED_RTT: u32 = u32::MAX;

/// Broadcasts the players' rtt to the world on the wall timer.
///
/// A lone player hears its own rtt too.
pub(crate) fn broadcast_rtt(world: &mut World, _: Fired) {
    let notify = world_player_rtt(world);
    if !notify.player_rtt_list.is_empty() {
        send(world, Recipient::World { except: None }, notify);
    }
}

fn world_player_rtt(world: &World) -> WorldPlayerRTTNotify {
    let rtt = |player: Entity| {
        world
            .get::<PlayerRtt>(player)
            .map_or(UNSTAMPED_RTT, |rtt| rtt.0)
    };
    WorldPlayerRTTNotify {
        player_rtt_list: world_players(world)
            .into_iter()
            .map(|(uid, player)| PlayerRTTInfo {
                uid: uid.0,
                rtt: rtt(player),
                ..PlayerRTTInfo::default()
            })
            .collect(),
        ..WorldPlayerRTTNotify::default()
    }
}

/// `is_connected` is always set: a player whose session is held is still a member.
pub(crate) fn scene_player_info(world: &World, scene: Entity) -> ScenePlayerInfoNotify {
    let scene_id = world.get::<SceneRoot>(scene).map_or(0, |root| root.id.0);
    let index = world.resource::<PlayerIndex>();
    let player_info_list = players_in_scene(world, scene)
        .into_iter()
        .filter_map(|uid| {
            let player = index.get(uid)?;
            let online = card(world, player);
            Some(ScenePlayerInfo {
                name: online.nickname.clone(),
                online_player_info: Some(online),
                scene_id,
                peer_id: world.get::<Peer>(player).map_or(0, |peer| peer.0.0),
                is_connected: true,
                uid: uid.0,
                ..ScenePlayerInfo::default()
            })
        })
        .collect();

    ScenePlayerInfoNotify {
        player_info_list,
        ..ScenePlayerInfoNotify::default()
    }
}

pub(crate) fn host_player(world: &World) -> HostPlayerNotify {
    HostPlayerNotify {
        host_uid: world.resource::<WorldState>().owner.0,
        host_peer_id: host_peer(world).map_or(0, |peer| peer.0),
        ..HostPlayerNotify::default()
    }
}

fn card(world: &World, player: Entity) -> open_shen_proto::game::OnlinePlayerInfo {
    world
        .get::<PlayerCard>(player)
        .map(|card| card.0.clone())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use open_shen_types::UnixMillis;

    use super::*;
    use crate::kind::SceneKind;
    use crate::testing;

    #[test]
    fn world_player_info_lists_players_in_peer_order() {
        let mut harness = testing::harness();
        harness.add_player(Uid(30));
        harness.add_player(Uid(20));
        let info = world_player_info(&harness.world);
        assert_eq!(info.player_uid_list, [1, 30, 20]);
        assert_eq!(info.player_info_list.len(), 3);
    }

    fn advance(world: &mut World, ms: u64) {
        let now = world.resource::<WallClock>().now().0;
        world.resource_mut::<WallClock>().set(UnixMillis(now + ms));
        fire_due(world, &mut |_| {});
    }

    fn listed_rtts(notify: &WorldPlayerRTTNotify) -> Vec<(u32, u32)> {
        notify
            .player_rtt_list
            .iter()
            .map(|info| (info.uid, info.rtt))
            .collect()
    }

    #[test]
    fn rtt_goes_out_every_second_to_the_world_even_alone() {
        let mut harness = testing::harness();
        let owner = harness.player(harness.owner);
        harness.world.entity_mut(owner).insert(PlayerRtt(87));
        advance(&mut harness.world, 999);
        assert!(harness.sent::<WorldPlayerRTTNotify>().is_empty());

        advance(&mut harness.world, 1);
        let sent = harness.sent::<WorldPlayerRTTNotify>();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].0, Recipient::World { except: None });
        assert_eq!(listed_rtts(&sent[0].1), [(1, 87)]);

        advance(&mut harness.world, 1000);
        assert_eq!(harness.sent::<WorldPlayerRTTNotify>().len(), 1);
    }

    #[test]
    fn rtt_lists_every_peer_and_an_unstamped_one_as_minus_one() {
        let mut harness = testing::harness();
        let owner = harness.player(harness.owner);
        harness.world.entity_mut(owner).insert(PlayerRtt(87));
        let guest = harness.add_player(Uid(30));
        harness.world.entity_mut(guest).insert(PlayerRtt(140));
        harness.add_player(Uid(20));

        let listed = listed_rtts(&world_player_rtt(&harness.world));
        assert_eq!(listed, [(1, 87), (30, 140), (20, u32::MAX)]);
    }

    #[test]
    fn scene_player_info_lists_only_that_scene() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        let dungeon = harness.scene(testing::DUNGEON, SceneKind::Dungeon);
        let guest = harness.add_player(Uid(20));
        let other = harness.add_player(Uid(30));
        let owner = harness.player(harness.owner);
        harness.join(owner, scene);
        harness.join(guest, scene);
        harness.join(other, dungeon);

        let info = scene_player_info(&harness.world, scene);
        let listed: Vec<(u32, u32, u32)> = info
            .player_info_list
            .iter()
            .map(|player| (player.uid, player.peer_id, player.scene_id))
            .collect();
        assert_eq!(listed, [(1, 1, 3), (20, 2, 3)]);
    }
}
