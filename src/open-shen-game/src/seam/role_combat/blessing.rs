//! A Theater run's blessings on the team that fights the act, for as long as it is in the act.

use open_shen_ecs::prelude::*;
use open_shen_feature_role_combat::{ActBlessings, act_blessings};
use open_shen_types::AvatarId;
use open_shen_world_ability::{
    GroupTarget, attach_ability_groups, attach_avatar_ability_groups, detach_ability_groups,
    detach_avatar_ability_groups, seed_server_global_values,
};
use open_shen_world_scene::ids::InScene;
use open_shen_world_scene::info::{InfoHooks, ServerEntity};
use open_shen_world_scene::team::entities::TeamEntity;

use super::{ROLE_COMBAT_DUNGEON, is_of_type};

/// Player entity: what its act attached, to be taken off again.
#[derive(Component, Debug)]
struct Blessed(ActBlessings);

pub(super) fn register(r: &mut Registrar) {
    r.init_world(|world, _| {
        world.resource_mut::<InfoHooks>().spawned.push(seed_team);
    });
}

/// Seeded, not notified: the team entity's appear carries its server global values.
fn seed_team(world: &mut World, team: Entity, kind: ServerEntity) {
    if kind != ServerEntity::Team {
        return;
    }
    let Some(owner) = world.get::<TeamEntity>(team).map(|team| team.owner) else {
        return;
    };

    let in_act = world
        .get::<InScene>(team)
        .is_some_and(|held| is_of_type(world, held.scene, ROLE_COMBAT_DUNGEON));
    if !in_act {
        return;
    }

    if let Some(player) = world.resource::<PlayerIndex>().get(owner) {
        let blessings = act_blessings(world, player);
        seed_server_global_values(world, team, &blessings.team_values);
    }
}

/// A rejoin replaces what the act attached before.
pub(super) fn bless(world: &mut World, player: Entity) {
    lift(world, player);

    let blessings = act_blessings(world, player);
    let team = blessings.team_groups.iter().map(String::as_str);
    attach_ability_groups(world, player, GroupTarget::Team, team);
    attach_avatar_ability_groups(world, player, avatar_groups(&blessings));

    world.entity_mut(player).insert(Blessed(blessings));
}

pub(super) fn lift(world: &mut World, player: Entity) {
    let Some(Blessed(blessings)) = world.entity_mut(player).take::<Blessed>() else {
        return;
    };

    let team = blessings.team_groups.iter().map(String::as_str);
    detach_ability_groups(world, player, GroupTarget::Team, team);
    detach_avatar_ability_groups(world, player, avatar_groups(&blessings));
}

fn avatar_groups(blessings: &ActBlessings) -> impl Iterator<Item = (AvatarId, &str)> {
    let groups = blessings.avatar_groups.iter();

    groups.map(|(avatar, group)| (*avatar, group.as_str()))
}
