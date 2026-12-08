use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    AbilityControlBlock, AbilitySyncStateInfo, AvatarEnterSceneInfo, MPLevelEntityInfo,
    PlayerEnterSceneInfoNotify, SceneAvatarInfo, SceneTeamAvatar, SceneTeamUpdateNotify,
    SyncTeamEntityNotify, TeamEnterSceneInfo, TeamEntityInfo,
};

use open_shen_types::Uid;

use crate::aoi::Visibility;
use crate::enter::ScenePresence;
use crate::enter::transfer::Entering;
use crate::ids::InScene;
use crate::info::{InfoHooks, build_entity_info};
use crate::peer::{host_peer, peer_of};
use crate::scene::{SceneRoot, players_in_scene};
use crate::team::entities::{mp_level, team_entity};
use crate::team::{CurrentAvatar, OnField, on_field};
use crate::world::WorldState;
use crate::world::players::world_players;

fn guid_of(world: &World, object: Entity) -> u64 {
    world.get::<ObjectGuid>(object).map_or(0, |guid| guid.0.0)
}

fn entity_id_of(world: &World, entity: Entity) -> u32 {
    world
        .get::<InScene>(entity)
        .map_or(0, |in_scene| in_scene.id.raw())
}

fn weapon_guid(world: &World, avatar: Entity) -> u64 {
    world
        .get::<Equipment>(avatar)
        .and_then(|equipment| equipment.weapon)
        .map_or(0, |weapon| guid_of(world, weapon))
}

/// Placed in sight, so false from a goto's ready until its done.
fn on_scene(world: &World, avatar: Entity) -> bool {
    world
        .get::<Visibility>(avatar)
        .is_some_and(|visibility| *visibility != Visibility::Hidden)
}

/// A guest is here or the host is away, whatever the mode.
fn team_in_mp(players: &[(Uid, Entity)], owner: Uid) -> bool {
    players.len() > 1 || !players.iter().any(|(uid, _)| *uid == owner)
}

/// Every world player in peer order, each on-field avatar in slot order.
pub(crate) fn scene_team_update(world: &World) -> SceneTeamUpdateNotify {
    let players = world_players(world);
    let is_in_mp = team_in_mp(&players, world.resource::<WorldState>().owner);
    let mut scene_team_avatar_list = Vec::new();
    for (uid, player) in players {
        let scene_id = world
            .get::<ScenePresence>(player)
            .map_or(0, |presence| presence.scene_id.0);
        let peer_id = peer_of(world, uid).map_or(0, |peer| peer.0);
        for avatar in on_field(world, player) {
            let current = world.get::<CurrentAvatar>(avatar).is_some();
            let mut entry = SceneTeamAvatar {
                player_uid: uid.0,
                avatar_guid: guid_of(world, avatar),
                scene_id,
                entity_id: entity_id_of(world, avatar),
                weapon_guid: weapon_guid(world, avatar),
                weapon_entity_id: world
                    .get::<OnField>(avatar)
                    .map_or(0, |field| field.weapon_id.raw()),
                is_player_cur_avatar: current,
                is_on_scene: on_scene(world, avatar),
                scene_entity_info: Some(build_entity_info(world, avatar)),
                ..SceneTeamAvatar::default()
            };

            // The 7.2 client takes this peer as the avatar's authority; 0 skips its ability init.
            if is_in_mp {
                let info = world.get::<AvatarSceneInfo>(avatar);
                entry.scene_avatar_info =
                    info.map(|info| SceneAvatarInfo { peer_id, ..info.0.clone() });
            }

            for hook in &world.resource::<InfoHooks>().team_avatar {
                hook(world, avatar, &mut entry);
            }

            // The seam's hook goes by the world mode, which stays multi for a lone host.
            if !is_in_mp {
                entry.avatar_info = None;
            }

            scene_team_avatar_list.push(entry);
        }
    }

    SceneTeamUpdateNotify {
        scene_team_avatar_list,
        is_in_mp,
        ..SceneTeamUpdateNotify::default()
    }
}

/// Ability blocks start empty, for the ability hooks to fill.
fn team_enter_info(world: &World, team: Option<Entity>) -> TeamEnterSceneInfo {
    let mut info = TeamEnterSceneInfo {
        team_ability_info: Some(AbilitySyncStateInfo::default()),
        ability_control_block: Some(AbilityControlBlock::default()),
        ..TeamEnterSceneInfo::default()
    };

    let Some(team) = team else {
        return info;
    };

    info.team_entity_id = entity_id_of(world, team);
    for hook in &world.resource::<InfoHooks>().team_enter {
        hook(world, team, &mut info);
    }

    info
}

pub(crate) fn player_enter_scene_info(world: &World, player: Entity) -> PlayerEnterSceneInfoNotify {
    let Some(presence) = world.get::<ScenePresence>(player).copied() else {
        return PlayerEnterSceneInfoNotify::default();
    };

    let uid = world.get::<PlayerUid>(player).map(|uid| uid.0);
    let team = uid.and_then(|uid| team_entity(world, uid, presence.scene));
    let field = on_field(world, player);

    let current = field
        .iter()
        .copied()
        .find(|avatar| world.get::<CurrentAvatar>(*avatar).is_some());

    let avatar_enter_info = avatar_enter_infos(world, &field);
    let mp_level_entity_info = mp_level_info(world, presence.scene);

    PlayerEnterSceneInfoNotify {
        team_enter_info: Some(team_enter_info(world, team)),
        mp_level_entity_info,
        avatar_enter_info,
        cur_avatar_entity_id: current.map_or(0, |avatar| entity_id_of(world, avatar)),
        enter_scene_token: world
            .get::<Entering>(player)
            .map_or(0, |entering| entering.token.0),
        ..PlayerEnterSceneInfoNotify::default()
    }
}

/// One enter info per field avatar, each through the `avatar_enter` hooks.
fn avatar_enter_infos(world: &World, field: &[Entity]) -> Vec<AvatarEnterSceneInfo> {
    field
        .iter()
        .map(|avatar| {
            let mut info = AvatarEnterSceneInfo {
                avatar_guid: guid_of(world, *avatar),
                avatar_entity_id: entity_id_of(world, *avatar),
                weapon_guid: weapon_guid(world, *avatar),
                weapon_entity_id: world
                    .get::<OnField>(*avatar)
                    .map_or(0, |field| field.weapon_id.raw()),
                avatar_ability_info: Some(AbilitySyncStateInfo::default()),
                weapon_ability_info: Some(AbilitySyncStateInfo::default()),
                ..AvatarEnterSceneInfo::default()
            };
            for hook in &world.resource::<InfoHooks>().avatar_enter {
                hook(world, *avatar, &mut info);
            }
            info
        })
        .collect()
}

/// The scene's multiplayer level entity, through the `mp_level_enter` hooks.
fn mp_level_info(world: &World, scene: Entity) -> Option<MPLevelEntityInfo> {
    mp_level(world, scene).map(|level| {
        let mut info = MPLevelEntityInfo {
            entity_id: entity_id_of(world, level),
            authority_peer_id: host_peer(world).map_or(0, |peer| peer.0),
            ability_info: Some(AbilitySyncStateInfo::default()),
            ..MPLevelEntityInfo::default()
        };
        for hook in &world.resource::<InfoHooks>().mp_level_enter {
            hook(world, level, &mut info);
        }
        info
    })
}

/// The other players' teams, by uid, never the receiver's own.
pub(crate) fn sync_team_entity(
    world: &World,
    scene: Entity,
    receiver: Uid,
) -> SyncTeamEntityNotify {
    let scene_id = world.get::<SceneRoot>(scene).map_or(0, |root| root.id.0);
    let mut others = players_in_scene(world, scene);
    others.retain(|uid| *uid != receiver);
    others.sort();
    let team_entity_info_list = others
        .into_iter()
        .filter_map(|uid| {
            let team = team_entity(world, uid, scene)?;
            let enter = team_enter_info(world, Some(team));
            Some(TeamEntityInfo {
                team_entity_id: enter.team_entity_id,
                authority_peer_id: peer_of(world, uid).map_or(0, |peer| peer.0),
                team_ability_info: enter.team_ability_info,
                ..TeamEntityInfo::default()
            })
        })
        .collect();

    SyncTeamEntityNotify {
        team_entity_info_list,
        scene_id,
        ..SyncTeamEntityNotify::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing;

    #[test]
    fn the_team_is_in_mp_with_a_guest_whatever_the_world_mode() {
        use crate::world::{WorldMode, set_mode};
        use open_shen_types::Uid;

        let mut harness = testing::harness();
        harness.entered_owner();
        set_mode(&mut harness.world, WorldMode::Multi);
        assert!(!scene_team_update(&harness.world).is_in_mp);

        harness.add_player(Uid(20));
        set_mode(&mut harness.world, WorldMode::Single);
        assert!(scene_team_update(&harness.world).is_in_mp);
    }

    #[test]
    fn mp_scene_avatar_info_carries_each_owner_peer() {
        use open_shen_types::Vec3;

        let mut harness = testing::harness();
        let scene = harness.big_world();
        harness.add_player(Uid(20));
        harness.field_avatar(harness.owner, scene, Vec3::ZERO);
        harness.field_avatar(Uid(20), scene, Vec3::ZERO);

        let notify = scene_team_update(&harness.world);

        assert!(notify.is_in_mp);
        let peers: Vec<(u32, u32)> = notify
            .scene_team_avatar_list
            .iter()
            .map(|entry| {
                (
                    entry.player_uid,
                    entry.scene_avatar_info.as_ref().unwrap().peer_id,
                )
            })
            .collect();
        assert_eq!(peers, [(harness.owner.0, 1), (20, 2)]);
    }

    #[test]
    fn enter_info_carries_empty_ability_blocks_until_a_hook_fills_them() {
        let mut harness = testing::harness();
        let owner = harness.initialized_owner();

        let info = player_enter_scene_info(&harness.world, owner);

        let team = info.team_enter_info.unwrap();
        assert!(team.team_ability_info.is_some());
        assert!(team.ability_control_block.is_some());
        assert!(info.mp_level_entity_info.unwrap().ability_info.is_some());
        for avatar in info.avatar_enter_info {
            assert!(avatar.avatar_ability_info.is_some());
            assert!(avatar.weapon_ability_info.is_some());
        }
    }
}
