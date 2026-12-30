use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    PlayerLocationInfo, PlayerWorldLocationInfo, ScenePlayerLocationNotify,
    WorldPlayerLocationNotify,
};
use open_shen_types::{PeerId, QuestId, SceneId, Uid, Vec3};
use tracing::debug;

use crate::enter::ScenePresence;
use crate::events::{CrossedShooterPlace, LeftQuestSceneRange, ReachedQuestPlace};
use crate::info::InfoHooks;
use crate::peer::Peer;
use crate::scene::players_in_scene;

/// Mirror of the player's current avatar position, kept by movement and transfers.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct PlayerLocation {
    pub pos: Vec3,
    pub rot: Vec3,
    pub last_valid_pos: Vec3,
    pub last_valid_rot: Vec3,
    /// The scene `last_valid_*` belongs to. None until `place_player`.
    pub last_valid_scene: Option<Entity>,
}

/// Wall ms the next ground move may become the last valid position.
///
/// 0 is unset.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LastValidTimer(pub u64);

/// Player-scope saved state.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct SavedPresence {
    pub cur_scene: Option<SceneId>,
    pub prev_scene: Option<SceneId>,
    pub prev_pos: Vec3,
    pub prev_rot: Vec3,
    /// The next resume goes to the previous scene.
    pub resume_at_prev: bool,
}

/// Ranges a quest registered for this player, runtime only.
#[derive(Component, Clone, Debug, Default)]
pub struct QuestSceneRanges(pub Vec<QuestSceneRange>);

/// Which crossing of a quest's range is reported.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RangeEdge {
    Leave,
    Reach,
    LeaveShooterPlace,
    ReachShooterPlace,
}

impl RangeEdge {
    const fn is_way_out(self) -> bool {
        matches!(self, Self::Leave | Self::LeaveShooterPlace)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QuestSceneRange {
    pub quest: QuestId,
    pub edge: RangeEdge,
    pub scene_id: SceneId,
    pub center: Vec3,
    pub radius_m: f32,
}

/// Replaces the quest's earlier range of the same edge.
pub fn register_quest_scene_range(world: &mut World, uid: Uid, range: QuestSceneRange) {
    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        debug!(
            "quest {} range for {uid}, who is not in this world",
            range.quest
        );
        return;
    };

    let mut player = world.entity_mut(player);
    let mut ranges = player.take::<QuestSceneRanges>().unwrap_or_default();
    ranges
        .0
        .retain(|held| (held.quest, held.edge) != (range.quest, range.edge));
    ranges.0.push(range);
    player.insert(ranges);
}

pub fn unregister_quest_scene_range(world: &mut World, uid: Uid, quest: QuestId) {
    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        return;
    };
    if let Some(mut ranges) = world.get_mut::<QuestSceneRanges>(player) {
        ranges.0.retain(|held| held.quest != quest);
    }
}

/// Drops each range whose edge the current avatar is past, emitting once.
///
/// Another scene is outside.
pub(crate) fn check_quest_ranges(world: &mut World, player: Entity, scene_id: SceneId, pos: Vec3) {
    let crossed = |range: &QuestSceneRange| {
        let outside = range.scene_id != scene_id || range.center.distance(pos) > range.radius_m;
        outside == range.edge.is_way_out()
    };

    let Some(ranges) = world.get::<QuestSceneRanges>(player) else {
        return;
    };

    let (reported, kept): (Vec<QuestSceneRange>, Vec<QuestSceneRange>) =
        ranges.0.iter().copied().partition(|range| crossed(range));
    if reported.is_empty() {
        return;
    }

    world.entity_mut(player).insert(QuestSceneRanges(kept));
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };

    for QuestSceneRange { quest, edge, .. } in reported {
        match edge {
            RangeEdge::Leave => emit(world, LeftQuestSceneRange { uid, quest }),
            RangeEdge::Reach => emit(world, ReachedQuestPlace { uid, quest }),
            RangeEdge::LeaveShooterPlace | RangeEdge::ReachShooterPlace => {
                emit(world, CrossedShooterPlace { uid, quest });
            }
        }
    }
}

pub(crate) const LOCATION_PERIOD: Duration = Duration::from_secs(5);

/// Broadcasts every player's location to the world on the wall timer.
///
/// A lone player does not need to hear where it is.
pub(crate) fn broadcast_locations(world: &mut World, _: Fired) {
    if world.resource::<PlayerIndex>().len() < 2 {
        return;
    }

    let notify = world_locations(world);
    send(world, Recipient::World { except: None }, notify);

    let mut scenes: Vec<(SceneId, Entity)> = placed_players(world)
        .iter()
        .map(|(_, _, _, presence)| (presence.scene_id, presence.scene))
        .collect();
    scenes.sort_by_key(|(scene_id, _)| *scene_id);
    scenes.dedup();

    for (_, scene) in scenes {
        let notify = scene_locations(world, scene);
        let players = players_in_scene(world, scene);
        send(world, Recipient::Players(players), notify);
    }
}

type Placed = (Option<PeerId>, Uid, PlayerLocation, ScenePresence);

fn placed_players(world: &mut World) -> Vec<Placed> {
    let mut placed = world.query::<(&PlayerUid, &PlayerLocation, &ScenePresence, Option<&Peer>)>();
    let mut placed: Vec<Placed> = placed
        .iter(world)
        .map(|(uid, location, presence, peer)| {
            (peer.map(|peer| peer.0), uid.0, *location, *presence)
        })
        .collect();
    placed.sort_by_key(|(peer, uid, _, _)| (peer.is_none(), *peer, *uid));

    placed
}

fn location_info(uid: Uid, location: &PlayerLocation) -> PlayerLocationInfo {
    PlayerLocationInfo {
        pos: Some(to_vector(location.pos)),
        rot: Some(to_vector(location.rot)),
        uid: uid.0,
        ..PlayerLocationInfo::default()
    }
}

/// Every placed player of the world, in peer order.
pub(crate) fn world_locations(world: &mut World) -> WorldPlayerLocationNotify {
    WorldPlayerLocationNotify {
        player_world_loc_list: placed_players(world)
            .iter()
            .map(|(_, uid, location, presence)| PlayerWorldLocationInfo {
                player_loc: Some(location_info(*uid, location)),
                scene_id: presence.scene_id.0,
                ..PlayerWorldLocationInfo::default()
            })
            .collect(),
        ..WorldPlayerLocationNotify::default()
    }
}

pub(crate) fn scene_locations(world: &mut World, scene: Entity) -> ScenePlayerLocationNotify {
    let placed = placed_players(world);
    let scene_id = placed
        .iter()
        .find(|(_, _, _, presence)| presence.scene == scene)
        .map_or(0, |(_, _, _, presence)| presence.scene_id.0);
    let mut notify = ScenePlayerLocationNotify {
        scene_id,
        player_loc_list: placed
            .iter()
            .filter(|(_, _, _, presence)| presence.scene == scene)
            .map(|(_, uid, location, _)| location_info(*uid, location))
            .collect(),
        ..ScenePlayerLocationNotify::default()
    };

    let hooks = world.resource::<InfoHooks>().scene_locations.clone();
    for hook in hooks {
        hook(world, scene, &mut notify);
    }

    notify
}

#[cfg(test)]
mod tests {
    use open_shen_types::UnixMillis;

    use super::*;
    use crate::testing;

    fn advance(world: &mut World, ms: u64) {
        let now = world.resource::<WallClock>().now().0;
        world.resource_mut::<WallClock>().set(UnixMillis(now + ms));
        fire_due(world, &mut |_| {});
    }

    #[test]
    fn locations_go_out_every_five_seconds_only_with_two_players() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        harness.field_avatar(harness.owner, scene, Vec3::new(1.0, 0.0, 0.0));
        advance(&mut harness.world, 5000);
        assert!(harness.sent::<WorldPlayerLocationNotify>().is_empty());

        harness.add_player(Uid(20));
        harness.field_avatar(Uid(20), scene, Vec3::new(2.0, 0.0, 0.0));
        advance(&mut harness.world, 4000);
        assert!(harness.sent::<WorldPlayerLocationNotify>().is_empty());
        advance(&mut harness.world, 1000);

        let world_sent = harness.sent::<WorldPlayerLocationNotify>();
        assert_eq!(world_sent.len(), 1);
        assert_eq!(world_sent[0].0, Recipient::World { except: None });
        let listed: Vec<(u32, u32)> = world_sent[0]
            .1
            .player_world_loc_list
            .iter()
            .map(|entry| (entry.scene_id, entry.player_loc.clone().unwrap().uid))
            .collect();
        assert_eq!(listed, [(3, 1), (3, 20)]);
        let scene_sent = harness.sent::<ScenePlayerLocationNotify>();
        assert_eq!(scene_sent.len(), 1);
        assert_eq!(
            scene_sent[0].0,
            Recipient::Players(vec![harness.owner, Uid(20)])
        );
        assert_eq!(scene_sent[0].1.scene_id, 3);
        assert_eq!(scene_sent[0].1.player_loc_list.len(), 2);
    }
}
