//! Avatar as creature: the scene team's player-side avatar fields.

use open_shen_ecs::prelude::{Entity, Registrar, World};
use open_shen_player_core::avatar::avatar_info;
use open_shen_proto::game::SceneTeamAvatar;
use open_shen_world_scene::info::InfoHooks;
use open_shen_world_scene::world::{WorldMode, WorldState};

pub(super) fn register(r: &mut Registrar) {
    r.init_world(|world, _| {
        let mut hooks = world.resource_mut::<InfoHooks>();
        hooks.team_avatar.push(team_avatar_info);
    });
}

/// Official `SceneTeamAvatar::toClient` fills `avatar_info` only in multiplayer.
fn team_avatar_info(world: &World, avatar: Entity, entry: &mut SceneTeamAvatar) {
    if world.resource::<WorldState>().mode == WorldMode::Multi {
        entry.avatar_info = avatar_info(world, avatar);
    }
}

#[cfg(test)]
mod tests {
    use open_shen_ecs::prelude::{Avatar, ClockState, ObjectGuid};
    use open_shen_player_core::avatar::AvatarCore;
    use open_shen_types::{AvatarId, Guid, Uid, UnixMillis};

    use super::*;

    fn world_with_avatar(mode: WorldMode) -> (World, Entity) {
        let mut world = World::new();
        let root = world.spawn_empty().id();
        world.insert_resource(WorldState {
            owner: Uid(10001),
            mode,
            main_scene: None,
            root,
            owner_pause: ClockState::Running,
        });
        let core = AvatarCore {
            level: 1,
            exp: 0,
            promote_level: 0,
            born: UnixMillis(0),
        };
        let avatar = Avatar {
            avatar_id: AvatarId(10000007),
        };
        let entity = world.spawn((avatar, core, ObjectGuid(Guid(7)))).id();
        (world, entity)
    }

    #[test]
    fn the_team_avatar_carries_avatar_info_only_in_multiplayer() {
        let (world, avatar) = world_with_avatar(WorldMode::Single);
        let mut entry = SceneTeamAvatar::default();
        team_avatar_info(&world, avatar, &mut entry);
        assert_eq!(entry.avatar_info, None);

        let (world, avatar) = world_with_avatar(WorldMode::Multi);
        team_avatar_info(&world, avatar, &mut entry);
        let info = entry
            .avatar_info
            .expect("multiplayer sends the avatar info");
        assert_eq!((info.avatar_id, info.guid), (10000007, 7));
    }
}
