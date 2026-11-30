//! A level 1 world area's team and avatar ability groups, held while the player stands in it.

use bevy_ecs::query::QueryState;
use open_shen_ecs::prelude::*;
use open_shen_resources::{ResourcePack, WorldAreaRow, WorldAreaType};
use open_shen_types::SceneId;
use open_shen_world_scene::area::CurrentArea;
use open_shen_world_scene::ids::AreaId;

use crate::group::{GroupTarget, attach_ability_groups, detach_ability_groups};

/// On the player, runtime only: the level 1 area whose groups it holds.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct HeldArea {
    scene: SceneId,
    level1: AreaId,
}

pub(crate) type AreaQuery = (
    Entity,
    Option<&'static CurrentArea>,
    Option<&'static HeldArea>,
);
pub(crate) type AreaFilter = (
    With<PlayerUid>,
    Or<(Changed<CurrentArea>, (With<HeldArea>, Without<CurrentArea>))>,
);

/// React schedule: swaps the groups of the level 1 area a player left for the one it entered.
pub(crate) fn sync_area_groups(world: &mut World, players: &mut QueryState<AreaQuery, AreaFilter>) {
    let moved: Vec<(Entity, Option<HeldArea>, Option<HeldArea>)> = players
        .iter(world)
        .map(|(player, current, held)| {
            let now = current.map(|area| HeldArea {
                scene: area.scene,
                level1: area.level1,
            });
            (player, held.copied(), now)
        })
        .filter(|(_, before, now)| before != now)
        .collect();
    for (player, before, now) in moved {
        swap_groups(world, player, before, now);
    }
}

/// Only the groups one side names move, so a group both areas name keeps its instances.
fn swap_groups(world: &mut World, player: Entity, before: Option<HeldArea>, now: Option<HeldArea>) {
    let data = world.resource::<GameData>().0.clone();
    let left = level1_row(&data, before);
    let entered = level1_row(&data, now);

    for target in [GroupTarget::Team, GroupTarget::Avatars] {
        let old = groups(left, target);
        let new = groups(entered, target);

        let gone = old.iter().filter(|name| !new.contains(name));
        detach_ability_groups(world, player, target, gone.map(String::as_str));

        let came = new.iter().filter(|name| !old.contains(name));
        attach_ability_groups(world, player, target, came.map(String::as_str));
    }

    let mut player = world.entity_mut(player);
    match now {
        Some(area) => player.insert(area),
        None => player.remove::<HeldArea>(),
    };
}

fn level1_row(data: &ResourcePack, area: Option<HeldArea>) -> Option<&WorldAreaRow> {
    let area = area?;
    data.scene().world_areas.iter().find(|row| {
        row.area_type == WorldAreaType::Level1
            && row.scene_id == area.scene
            && row.area_id1 == area.level1.0
    })
}

fn groups(row: Option<&WorldAreaRow>, target: GroupTarget) -> &[String] {
    let Some(row) = row else {
        return &[];
    };
    match target {
        GroupTarget::Team => &row.team_ability_group_list,
        GroupTarget::Avatars => &row.avatar_ability_group_list,
    }
}

#[cfg(test)]
mod tests {
    use open_shen_types::{AbilityHash, Vec3};
    use open_shen_world_scene::info::ServerEntity;

    use super::*;
    use crate::group::AbilityGroups;
    use crate::ids::InstancedAbilityId;
    use crate::instance::Abilities;
    use crate::team::init_server_entity_abilities;
    use crate::testing::{
        AVATAR_GROUP_ABILITY, GROUP_AREA, Harness, OWNER, TEAM_GROUP_ABILITY, TEAM_GROUP_B_ABILITY,
        WIDER_GROUP_AREA,
    };

    struct Standing {
        harness: Harness,
        player: Entity,
        avatar: Entity,
        team: Entity,
    }

    fn standing() -> Standing {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, Vec3::ZERO);
        let team = harness.team_entity(OWNER, scene);
        init_server_entity_abilities(&mut harness.world, team, ServerEntity::Team);
        let player = harness.player(OWNER);

        Standing {
            harness,
            player,
            avatar,
            team,
        }
    }

    fn stand_in(standing: &mut Standing, level1: u32) {
        let area = CurrentArea {
            scene: SceneId(3),
            level1: AreaId(level1),
            level2: AreaId(0),
        };
        standing
            .harness
            .world
            .entity_mut(standing.player)
            .insert(area);
        standing.harness.settle();
    }

    fn instance(
        harness: &Harness,
        entity: Entity,
        ability: AbilityHash,
    ) -> Option<InstancedAbilityId> {
        harness
            .world
            .get::<Abilities>(entity)?
            .iter()
            .find(|instance| instance.config.hash == ability)
            .map(|instance| instance.id)
    }

    #[test]
    fn entering_an_area_attaches_its_team_and_avatar_groups() {
        let mut standing = standing();

        stand_in(&mut standing, GROUP_AREA);

        let harness = &standing.harness;
        assert!(instance(harness, standing.team, TEAM_GROUP_ABILITY).is_some());
        assert!(instance(harness, standing.team, TEAM_GROUP_B_ABILITY).is_none());
        assert!(instance(harness, standing.avatar, AVATAR_GROUP_ABILITY).is_some());
    }

    #[test]
    fn moving_between_areas_keeps_the_groups_both_name_and_swaps_the_rest() {
        let mut standing = standing();
        stand_in(&mut standing, GROUP_AREA);
        let team_group = instance(&standing.harness, standing.team, TEAM_GROUP_ABILITY);
        let avatar_group = instance(&standing.harness, standing.avatar, AVATAR_GROUP_ABILITY);

        stand_in(&mut standing, WIDER_GROUP_AREA);
        let harness = &standing.harness;
        assert_eq!(
            instance(harness, standing.team, TEAM_GROUP_ABILITY),
            team_group
        );
        assert!(instance(harness, standing.team, TEAM_GROUP_B_ABILITY).is_some());
        assert_eq!(
            instance(harness, standing.avatar, AVATAR_GROUP_ABILITY),
            avatar_group
        );

        stand_in(&mut standing, GROUP_AREA);
        let harness = &standing.harness;
        assert_eq!(
            instance(harness, standing.team, TEAM_GROUP_ABILITY),
            team_group
        );
        assert!(instance(harness, standing.team, TEAM_GROUP_B_ABILITY).is_none());
    }

    #[test]
    fn leaving_every_area_detaches_the_held_groups() {
        let mut standing = standing();
        stand_in(&mut standing, WIDER_GROUP_AREA);

        let player = standing.player;
        standing
            .harness
            .world
            .entity_mut(player)
            .remove::<CurrentArea>();
        standing.harness.settle();

        let harness = &standing.harness;
        assert!(instance(harness, standing.team, TEAM_GROUP_ABILITY).is_none());
        assert!(instance(harness, standing.team, TEAM_GROUP_B_ABILITY).is_none());
        assert!(instance(harness, standing.avatar, AVATAR_GROUP_ABILITY).is_none());
        let groups = harness.world.get::<AbilityGroups>(player).unwrap();
        assert!(groups.held(GroupTarget::Team).is_empty());
        assert!(groups.held(GroupTarget::Avatars).is_empty());
    }

    #[test]
    fn an_area_without_a_row_holds_no_groups() {
        let mut standing = standing();
        stand_in(&mut standing, GROUP_AREA);

        stand_in(&mut standing, 99);

        let harness = &standing.harness;
        assert!(instance(harness, standing.team, TEAM_GROUP_ABILITY).is_none());
        assert!(instance(harness, standing.avatar, AVATAR_GROUP_ABILITY).is_none());
    }
}
