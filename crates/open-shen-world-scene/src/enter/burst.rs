use open_shen_ecs::prelude::*;
use open_shen_proto::Packet;
use open_shen_proto::game::{
    LevelTagDataNotify, SceneDataNotify, SceneForceUnlockNotify, ServerTimeNotify,
    SyncScenePlayTeamEntityNotify, WorldDataNotify,
};

use crate::area::{scene_forces, world_scene_info_list};
use crate::enter::ScenePresence;
use crate::enter::transfer::SameScene;
use crate::players::{host_player, scene_player_info, world_player_info};
use crate::scene::players_in_scene;
use crate::tags::{active_scene_tags, current_level_tags};
use crate::team::notify::{player_enter_scene_info, scene_team_update, sync_team_entity};
use crate::time::{game_time_notify, scene_time_notify};
use crate::world::{WORLD_PROP_IS_MP, WORLD_PROP_LEVEL, WorldMode, WorldState, world_prop};

/// AstaPS's 7.2 `SceneInitFinishReq` burst; a same-scene entry sends only the scene part.
pub(crate) fn scene_init_burst(
    world: &World,
    player: Entity,
    same_scene: SameScene,
) -> Vec<(Recipient, Packet)> {
    let (Some(uid), Some(presence)) = (
        world.get::<PlayerUid>(player).map(|uid| uid.0),
        world.get::<ScenePresence>(player).copied(),
    ) else {
        return Vec::new();
    };
    let me = Recipient::Player(uid);
    let mut burst: Vec<(Recipient, Packet)> = Vec::new();
    if same_scene == SameScene::No {
        burst.extend(world_rows(world, player, &me, presence));
    }
    let scene_players = players_in_scene(world, presence.scene);
    burst.push((
        Recipient::Players(scene_players.clone()),
        scene_player_info(world, presence.scene).into(),
    ));
    burst.push((
        Recipient::World { except: None },
        scene_team_update(world).into(),
    ));
    for receiver in scene_players {
        let teams = sync_team_entity(world, presence.scene, receiver);
        burst.push((Recipient::Player(receiver), teams.into()));
    }
    let plays = SyncScenePlayTeamEntityNotify {
        scene_id: presence.scene_id.0,
        ..SyncScenePlayTeamEntityNotify::default()
    };
    burst.push((me, plays.into()));
    burst
}

/// The world rows, up to `PlayerEnterSceneInfoNotify`, to the entering player.
fn world_rows(
    world: &World,
    player: Entity,
    me: &Recipient,
    presence: ScenePresence,
) -> Vec<(Recipient, Packet)> {
    let state = world.resource::<WorldState>();
    let owner = state.owner;
    let owner_player = world.resource::<PlayerIndex>().get(owner);
    let world_level = owner_player
        .and_then(|player| world.get::<WorldLevel>(player))
        .map_or(0, |level| level.0);
    let is_mp = i64::from(state.mode == WorldMode::Multi);
    let world_data = WorldDataNotify {
        world_prop_map: [
            (
                WORLD_PROP_LEVEL,
                world_prop(i64::from(world_level), WORLD_PROP_LEVEL),
            ),
            (WORLD_PROP_IS_MP, world_prop(is_mp, WORLD_PROP_IS_MP)),
        ]
        .into(),
        ..WorldDataNotify::default()
    };
    let forces = SceneForceUnlockNotify {
        force_id_list: scene_forces(world, presence.scene).into_iter().collect(),
        ..SceneForceUnlockNotify::default()
    };
    let server_time = ServerTimeNotify {
        server_time: world.resource::<WallClock>().now().0,
        ..ServerTimeNotify::default()
    };
    let scene_data = SceneDataNotify {
        scene_tag_id_list: active_scene_tags(world, presence.scene_id)
            .into_iter()
            .map(|tag| tag.0)
            .collect(),
        ..SceneDataNotify::default()
    };
    let mut rows: Vec<Packet> = vec![
        server_time.into(),
        world_player_info(world).into(),
        world_data.into(),
    ];
    // Official sends each visitor its own list in a home too; that needs its big world's tag ops.
    if world.resource::<WorldOwner>().kind == WorldKind::Big {
        rows.push(world_scene_info_list(world).into());
        let level_tags = LevelTagDataNotify {
            level_tag_id_list: current_level_tags(world)
                .into_iter()
                .map(|tag| tag.0)
                .collect(),
            ..LevelTagDataNotify::default()
        };
        rows.push(level_tags.into());
    }
    rows.extend([forces.into(), host_player(world).into(), scene_data.into()]);
    if let Some(scene_time) = scene_time_notify(world, presence.scene) {
        rows.push(scene_time.into());
    }
    rows.push(game_time_notify(world).into());
    rows.push(player_enter_scene_info(world, player).into());
    rows.into_iter().map(|row| (me.clone(), row)).collect()
}

#[cfg(test)]
mod tests {
    use open_shen_proto::Command;
    use open_shen_proto::MessageKind;
    use open_shen_proto::game::{
        HostPlayerNotify, PlayerEnterSceneInfoNotify, PlayerGameTimeNotify,
        PlayerWorldSceneInfoListNotify, ScenePlayerInfoNotify, SceneTeamUpdateNotify,
        SceneTimeNotify, SyncTeamEntityNotify, WorldPlayerInfoNotify,
    };

    use open_shen_types::{SceneId, Uid};

    use super::*;
    use crate::area::{SceneUnlockFacts, unlock_instance_force};
    use crate::ids::InScene;
    use crate::kind::SceneKind;
    use crate::team::entities::team_entity;
    use crate::testing;

    fn kinds(burst: &[(Recipient, Packet)]) -> Vec<MessageKind> {
        burst.iter().map(|(_, packet)| packet.kind()).collect()
    }

    #[test]
    fn scene_init_burst_returns_the_table_kinds_in_order() {
        let mut harness = testing::harness();
        let owner = harness.initialized_owner();
        let burst = scene_init_burst(&harness.world, owner, SameScene::No);
        assert_eq!(
            kinds(&burst),
            [
                ServerTimeNotify::KIND,
                WorldPlayerInfoNotify::KIND,
                WorldDataNotify::KIND,
                PlayerWorldSceneInfoListNotify::KIND,
                LevelTagDataNotify::KIND,
                SceneForceUnlockNotify::KIND,
                HostPlayerNotify::KIND,
                SceneDataNotify::KIND,
                SceneTimeNotify::KIND,
                PlayerGameTimeNotify::KIND,
                PlayerEnterSceneInfoNotify::KIND,
                ScenePlayerInfoNotify::KIND,
                SceneTeamUpdateNotify::KIND,
                SyncTeamEntityNotify::KIND,
                SyncScenePlayTeamEntityNotify::KIND,
            ]
        );
        assert_eq!(burst[0].0, Recipient::Player(harness.owner));
        assert_eq!(burst[12].0, Recipient::World { except: None });
    }

    #[test]
    fn level_tag_data_carries_the_current_level_tags() {
        let mut harness = testing::harness();
        let owner = harness.initialized_owner();
        let mut owned = crate::world::owned_world_mut(&mut harness.world).unwrap();
        owned.level_tags.insert(testing::NIGHT);

        let burst = scene_init_burst(&harness.world, owner, SameScene::No);

        let tags: Vec<Vec<u32>> = burst
            .iter()
            .filter_map(|(_, packet)| match packet {
                Packet::LevelTagDataNotify(notify) => Some(notify.level_tag_id_list.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(tags, [[testing::NIGHT.0, testing::CLEAR.0]]);
    }

    #[test]
    fn scene_data_carries_the_active_tags_of_the_scene() {
        let mut harness = testing::harness();
        let owner = harness.initialized_owner();

        let burst = scene_init_burst(&harness.world, owner, SameScene::No);

        let tags: Vec<Vec<u32>> = burst
            .iter()
            .filter_map(|(_, packet)| match packet {
                Packet::SceneDataNotify(notify) => Some(notify.scene_tag_id_list.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(tags, [vec![testing::DEFAULT_TAG.0, testing::COND_TAG.0]]);
    }

    #[test]
    fn each_scene_player_gets_the_team_entities_of_the_others() {
        let mut harness = testing::harness();
        harness.entered_owner();
        let guest = harness.add_player(Uid(20));
        harness.arrive_until_init(Uid(20));
        let scene = harness.world.get::<ScenePresence>(guest).unwrap().scene;
        let team_id = |uid| {
            let team = team_entity(&harness.world, uid, scene).unwrap();
            harness.world.get::<InScene>(team).unwrap().id.raw()
        };

        let burst = scene_init_burst(&harness.world, guest, SameScene::No);

        let syncs: Vec<(Recipient, Vec<u32>)> = burst
            .iter()
            .filter_map(|(to, packet)| match packet {
                Packet::SyncTeamEntityNotify(notify) => {
                    let ids = notify
                        .team_entity_info_list
                        .iter()
                        .map(|info| info.team_entity_id)
                        .collect();
                    Some((to.clone(), ids))
                }
                _ => None,
            })
            .collect();
        assert_eq!(
            syncs,
            [
                (Recipient::Player(harness.owner), vec![team_id(Uid(20))]),
                (Recipient::Player(Uid(20)), vec![team_id(harness.owner)]),
            ]
        );
    }

    #[test]
    fn a_dungeon_entry_burst_carries_the_instance_forces() {
        let mut harness = testing::harness();
        let owner = harness.initialized_owner();
        let mut facts = SceneUnlockFacts::default();
        facts.forces.insert(SceneId(3), [4].into());
        harness.world.entity_mut(owner).insert(facts);
        let dungeon = harness.scene(testing::DUNGEON, SceneKind::Dungeon);
        unlock_instance_force(&mut harness.world, dungeon, 8);
        harness.join(owner, dungeon);

        let burst = scene_init_burst(&harness.world, owner, SameScene::No);

        let forces: Vec<(Vec<u32>, bool)> = burst
            .iter()
            .filter_map(|(_, packet)| match packet {
                Packet::SceneForceUnlockNotify(notify) => {
                    Some((notify.force_id_list.clone(), notify.is_add))
                }
                _ => None,
            })
            .collect();
        assert_eq!(forces, [(vec![8], false)]);
    }

    #[test]
    fn a_same_scene_burst_has_only_the_scene_rows() {
        let mut harness = testing::harness();
        let owner = harness.initialized_owner();
        let burst = scene_init_burst(&harness.world, owner, SameScene::Yes);
        assert_eq!(
            kinds(&burst),
            [
                ScenePlayerInfoNotify::KIND,
                SceneTeamUpdateNotify::KIND,
                SyncTeamEntityNotify::KIND,
                SyncScenePlayTeamEntityNotify::KIND,
            ]
        );
    }
}
