//! Test-only avatars for the widgets that read where the player stands.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::VisionType;
use open_shen_types::{AvatarId, EntityCategory, EntityId, Guid};
use open_shen_world_scene::aoi::Visibility;
use open_shen_world_scene::authority::AuthorityRule;
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::entity::{SpawnId, SpawnSpec, Transform, VisionContext, spawn_entities};
use open_shen_world_scene::team::{CurrentAvatar, OnField};

use crate::coop::testing::HOST;

/// Gives `HOST` a current avatar in the scene they are in.
pub(super) fn field_avatar(world: &mut World, player: Entity, at: Transform) -> Entity {
    let scene = world.get::<ScenePresence>(player).unwrap().scene;
    let avatar = spawn_object(world, player, Guid::new(HOST, 1)).unwrap();
    world
        .entity_mut(avatar)
        .insert(Avatar { avatar_id: AvatarId(10_000_007) });
    let spec = SpawnSpec {
        scene,
        category: EntityCategory::Avatar,
        transform: at,
        visibility: Visibility::Always,
        authority: AuthorityRule::Owner(HOST),
        id: SpawnId::Allocate,
    };
    let meet = VisionContext { kind: VisionType::MEET, param: 0 };
    spawn_entities(world, vec![(Some(avatar), spec)], meet).unwrap();
    let weapon_id = EntityId::new(EntityCategory::Weapon, 1).unwrap();
    world
        .entity_mut(avatar)
        .insert((OnField { slot: 0, weapon_id }, CurrentAvatar));

    avatar
}
