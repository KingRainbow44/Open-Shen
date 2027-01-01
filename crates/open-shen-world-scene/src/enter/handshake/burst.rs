use open_shen_ecs::prelude::*;
use open_shen_proto::Packet;
use open_shen_proto::game::{
    LevelTagDataNotify, SceneDataNotify, SceneForceUnlockNotify, ServerTimeNotify,
    SyncScenePlayTeamEntityNotify, WorldDataNotify,
};

use crate::area::{own_scene_info_list, scene_forces, world_scene_info_list};
use crate::enter::ScenePresence;
use crate::enter::transfer::SameScene;
use crate::info::InfoHooks;
use crate::scene::level_config::notified_level_configs;
use crate::scene::players_in_scene;
use crate::scene::tags::{active_scene_tags, current_level_tags};
use crate::team::entities::{play_team_entities, play_team_entity_info};
use crate::team::notify::{player_enter_scene_info, scene_team_update, sync_team_entity};
use crate::team::on_field;
use crate::world::players::{host_player, scene_player_info, world_player_info};
use crate::world::time::{game_time_notify, scene_time_notify};
use crate::world::{WORLD_PROP_IS_MP, WORLD_PROP_LEVEL, WorldMode, WorldState, world_prop};

/// The 7.2 init burst.
///
/// World rows go out only on a new scene or relog, the scene's tags always.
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
    match same_scene {
        SameScene::No => burst.extend(world_rows(world, player, &me, presence)),
        // A restarted dungeon may have changed them while the client was loading.
        SameScene::Yes => burst.push((me, scene_data(world, presence).into())),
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

    for &receiver in &scene_players {
        let teams = sync_team_entity(world, presence.scene, receiver);
        burst.push((Recipient::Player(receiver), teams.into()));
    }

    let plays = play_team_entities(world, presence.scene);
    let plays = SyncScenePlayTeamEntityNotify {
        entity_info_list: plays
            .into_iter()
            .filter_map(|entity| play_team_entity_info(world, entity))
            .collect(),
        scene_id: presence.scene_id.0,
        ..SyncScenePlayTeamEntityNotify::default()
    };

    burst.push((Recipient::Players(scene_players), plays.into()));

    burst
}

/// The world rows, up to `PlayerEnterSceneInfoNotify`, to the entering player.
fn world_rows(
    world: &World,
    player: Entity,
    me: &Recipient,
    presence: ScenePresence,
) -> Vec<(Recipient, Packet)> {
    let forces = SceneForceUnlockNotify {
        force_id_list: scene_forces(world, presence.scene).into_iter().collect(),
        ..SceneForceUnlockNotify::default()
    };

    let server_time = ServerTimeNotify {
        server_time: world.resource::<WallClock>().now().0,
        ..ServerTimeNotify::default()
    };

    let mut rows: Vec<Packet> = vec![
        server_time.into(),
        world_player_info(world).into(),
        world_data(world).into(),
    ];

    if world.resource::<WorldOwner>().kind == WorldKind::Home {
        rows.push(own_scene_info_list(world, player).into());
    } else {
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

    rows.extend([
        forces.into(),
        host_player(world).into(),
        scene_data(world, presence).into(),
    ]);
    if let Some(scene_time) = scene_time_notify(world, presence.scene) {
        rows.push(scene_time.into());
    }

    rows.push(game_time_notify(world).into());
    rows.extend(entry_avatar_rows(world, player));
    rows.push(player_enter_scene_info(world, player).into());

    rows.into_iter().map(|row| (me.clone(), row)).collect()
}

fn scene_data(world: &World, presence: ScenePresence) -> SceneDataNotify {
    SceneDataNotify {
        map_layer_info: crate::area::world_map_layers(world, presence.scene_id),
        scene_tag_id_list: active_scene_tags(world, presence.scene_id)
            .into_iter()
            .map(|tag| tag.0)
            .collect(),
        level_config_name_list: notified_level_configs(world, presence.scene),
        ..SceneDataNotify::default()
    }
}

/// A home world is always multiplayer and sends no level.
fn world_data(world: &World) -> WorldDataNotify {
    let world_prop_map = if world.resource::<WorldOwner>().kind == WorldKind::Home {
        [(WORLD_PROP_IS_MP, world_prop(1, WORLD_PROP_IS_MP))].into()
    } else {
        let state = world.resource::<WorldState>();
        let owner_player = world.resource::<PlayerIndex>().get(state.owner);
        let world_level = owner_player
            .and_then(|player| world.get::<WorldLevel>(player))
            .map_or(0, |level| level.0);
        let is_mp = i64::from(state.mode == WorldMode::Multi);

        [
            (
                WORLD_PROP_LEVEL,
                world_prop(i64::from(world_level), WORLD_PROP_LEVEL),
            ),
            (WORLD_PROP_IS_MP, world_prop(is_mp, WORLD_PROP_IS_MP)),
        ]
        .into()
    };

    WorldDataNotify { world_prop_map, ..WorldDataNotify::default() }
}

/// Ends with each scene team avatar's own rows.
fn entry_avatar_rows(world: &World, player: Entity) -> Vec<Packet> {
    let hooks = &world.resource::<InfoHooks>().entry_avatar_rows;
    on_field(world, player)
        .into_iter()
        .flat_map(|avatar| hooks.iter().filter_map(move |hook| hook(world, avatar)))
        .collect()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use open_shen_proto::Command;
    use open_shen_proto::MessageKind;
    use open_shen_proto::game::{
        AvatarSkillInfoNotify, HostPlayerNotify, PlayerEnterSceneInfoNotify, PlayerGameTimeNotify,
        PlayerWorldSceneInfoListNotify, ScenePlayerInfoNotify, SceneTeamUpdateNotify,
        SceneTimeNotify, SyncTeamEntityNotify, WorldPlayerInfoNotify,
    };

    use open_shen_types::{SceneId, Uid};

    use super::*;
    use crate::area::{SceneUnlockFacts, unlock_instance_force};
    use crate::ids::InScene;
    use crate::kind::SceneKind;
    use crate::scene::level_config::add_level_config;
    use crate::scene::tags::{OwnWorldTags, SceneTagOp, TagOp};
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
    fn scene_data_lists_the_added_level_configs() {
        let mut harness = testing::harness();
        let owner = harness.initialized_owner();
        let scene = harness.world.get::<ScenePresence>(owner).unwrap().scene;
        add_level_config(&mut harness.world, scene, testing::EXTRA_LEVEL);

        let burst = scene_init_burst(&harness.world, owner, SameScene::No);

        let names: Vec<Vec<String>> = burst
            .iter()
            .filter_map(|(_, packet)| match packet {
                Packet::SceneDataNotify(notify) => Some(notify.level_config_name_list.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(names, [[testing::EXTRA_LEVEL]]);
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

    fn guid_row(world: &World, avatar: Entity) -> Option<Packet> {
        let guid = world.get::<ObjectGuid>(avatar)?.0;
        let notify = AvatarSkillInfoNotify { guid: guid.0, ..AvatarSkillInfoNotify::default() };

        Some(notify.into())
    }

    #[test]
    fn a_full_entry_sends_each_field_avatars_rows_between_the_game_time_and_the_team() {
        let mut harness = testing::harness();
        let mut hooks = harness.world.resource_mut::<InfoHooks>();
        hooks.entry_avatar_rows.push(guid_row);
        let owner = harness.initialized_owner();
        let guids: Vec<u64> = on_field(&harness.world, owner)
            .into_iter()
            .map(|avatar| harness.world.get::<ObjectGuid>(avatar).unwrap().0.0)
            .collect();
        assert_eq!(guids.len(), 2);

        let burst = scene_init_burst(&harness.world, owner, SameScene::No);

        let order = kinds(&burst);
        let time = order
            .iter()
            .position(|kind| *kind == PlayerGameTimeNotify::KIND);
        let rows: Vec<(MessageKind, u64)> = burst
            .iter()
            .skip(time.unwrap() + 1)
            .take(3)
            .map(|(_, packet)| match packet {
                Packet::AvatarSkillInfoNotify(notify) => (packet.kind(), notify.guid),
                _ => (packet.kind(), 0),
            })
            .collect();
        let skill = AvatarSkillInfoNotify::KIND;
        let team = (PlayerEnterSceneInfoNotify::KIND, 0);
        assert_eq!(rows, [(skill, guids[0]), (skill, guids[1]), team]);

        let same_scene = scene_init_burst(&harness.world, owner, SameScene::Yes);
        assert!(!kinds(&same_scene).contains(&skill));
    }

    #[test]
    fn a_home_world_entry_is_multiplayer_and_carries_no_world_level() {
        let mut harness = testing::harness();
        let owner = harness.initialized_owner();
        harness.world.resource_mut::<WorldOwner>().kind = WorldKind::Home;

        let burst = scene_init_burst(&harness.world, owner, SameScene::No);

        let props: Vec<Vec<(u32, i64)>> = burst
            .iter()
            .filter_map(|(_, packet)| match packet {
                Packet::WorldDataNotify(notify) => Some(
                    notify
                        .world_prop_map
                        .iter()
                        .map(|(key, prop)| (*key, prop.val))
                        .collect(),
                ),
                _ => None,
            })
            .collect();
        assert_eq!(props, [[(WORLD_PROP_IS_MP, 1)]]);
    }

    /// One scene list row as (scene, locked, tags).
    type SceneRow = (u32, bool, Vec<u32>);

    /// Each `PlayerWorldSceneInfoListNotify` of the burst as its rows.
    fn scene_lists(burst: &[(Recipient, Packet)]) -> Vec<(Recipient, Vec<SceneRow>)> {
        let rows = |list: &PlayerWorldSceneInfoListNotify| {
            let infos = list.info_list.iter();
            infos
                .map(|info| {
                    (
                        info.scene_id,
                        info.is_locked,
                        info.scene_tag_id_list.clone(),
                    )
                })
                .collect()
        };
        burst
            .iter()
            .filter_map(|(to, packet)| match packet {
                Packet::PlayerWorldSceneInfoListNotify(list) => Some((to.clone(), rows(list))),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_home_world_entry_sends_the_visitor_its_own_big_world_scene_list() {
        let mut harness = testing::harness();
        harness.entered_owner();
        let guest = harness.add_player(Uid(20));
        harness.arrive_until_init(Uid(20));
        harness.world.resource_mut::<WorldOwner>().kind = WorldKind::Home;
        harness.world.resource_mut::<WorldState>().main_scene = None;
        let op = |tag, op| SceneTagOp { tag, op };
        let mut hosts = crate::world::owned_world_mut(&mut harness.world).unwrap();
        let hosts_op = op(testing::DEFAULT_TAG, TagOp::Remove);
        hosts
            .scenes
            .entry(SceneId(3))
            .or_default()
            .tag_ops
            .push(hosts_op);
        let own = OwnWorldTags(BTreeMap::from([
            (SceneId(3), vec![op(testing::OPTIONAL_TAG, TagOp::Add)]),
            (
                testing::LOCKED_WORLD,
                vec![op(testing::LOCKED_WORLD_TAG, TagOp::Remove)],
            ),
        ]));
        let mut facts = SceneUnlockFacts::default();
        facts.unlocked_scenes.insert(testing::LOCKED_WORLD);
        harness.world.entity_mut(guest).insert((own, facts));

        let burst = scene_init_burst(&harness.world, guest, SameScene::No);

        let scene_3_tags = vec![
            testing::DEFAULT_TAG.0,
            testing::COND_TAG.0,
            testing::OPTIONAL_TAG.0,
        ];
        let infos = vec![
            (3, false, scene_3_tags),
            (testing::LOCKED_WORLD.0, false, vec![]),
        ];
        assert_eq!(scene_lists(&burst), [(Recipient::Player(Uid(20)), infos)]);
    }

    #[test]
    fn a_home_owner_gets_the_tags_of_its_owned_world() {
        let mut harness = testing::harness();
        let owner = harness.initialized_owner();
        harness.world.resource_mut::<WorldOwner>().kind = WorldKind::Home;
        let added = SceneTagOp { tag: testing::OPTIONAL_TAG, op: TagOp::Add };
        let mut owned = crate::world::owned_world_mut(&mut harness.world).unwrap();
        owned
            .scenes
            .entry(SceneId(3))
            .or_default()
            .tag_ops
            .push(added);
        harness.world.entity_mut(owner).remove::<OwnWorldTags>();

        let burst = scene_init_burst(&harness.world, owner, SameScene::No);

        let scene_3_tags = vec![
            testing::DEFAULT_TAG.0,
            testing::COND_TAG.0,
            testing::OPTIONAL_TAG.0,
        ];
        let infos = vec![
            (3, false, scene_3_tags),
            (
                testing::LOCKED_WORLD.0,
                true,
                vec![testing::LOCKED_WORLD_TAG.0],
            ),
        ];
        assert_eq!(
            scene_lists(&burst),
            [(Recipient::Player(harness.owner), infos)]
        );
    }

    #[test]
    fn a_same_scene_burst_has_only_the_scene_rows_and_its_tags() {
        let mut harness = testing::harness();
        let owner = harness.initialized_owner();
        let burst = scene_init_burst(&harness.world, owner, SameScene::Yes);
        assert_eq!(burst[0].0, Recipient::Player(harness.owner));
        let Packet::SceneDataNotify(data) = &burst[0].1 else {
            panic!("the scene's tags come first");
        };
        assert_eq!(
            data.scene_tag_id_list,
            [testing::DEFAULT_TAG.0, testing::COND_TAG.0]
        );
        assert_eq!(
            kinds(&burst),
            [
                SceneDataNotify::KIND,
                ScenePlayerInfoNotify::KIND,
                SceneTeamUpdateNotify::KIND,
                SyncTeamEntityNotify::KIND,
                SyncScenePlayTeamEntityNotify::KIND,
            ]
        );
    }
}
