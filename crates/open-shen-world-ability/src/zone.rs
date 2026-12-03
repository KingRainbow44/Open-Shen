//! Team abilities held while the player stands inside one of their pack zones.

use bevy_ecs::query::QueryState;
use open_shen_ecs::prelude::*;
use open_shen_resources::ResourcePack;
use open_shen_types::{SceneId, Vec3};
use open_shen_world_scene::area::CurrentArea;
use open_shen_world_scene::enter::{Entering, SameScene, ScenePresence};
use open_shen_world_scene::location::PlayerLocation;

use crate::area::team_groups;
use crate::grant::Wanted;
use crate::group::{GroupTarget, refresh};
use crate::instance::Origin;

/// On the player, runtime only: the zone names its team entities hold, in file order.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub(crate) struct HeldZones(Vec<String>);

/// On the player until the area sync has run, so its team entities rebuild once.
#[derive(Component)]
pub(crate) struct ZonesMoved;

pub(crate) type ZoneQuery = (
    Entity,
    Option<&'static ScenePresence>,
    Option<&'static PlayerLocation>,
    Option<&'static CurrentArea>,
    Option<&'static HeldZones>,
);
pub(crate) type ZoneFilter = (
    With<PlayerUid>,
    Or<(
        Changed<PlayerLocation>,
        Changed<ScenePresence>,
        Changed<CurrentArea>,
    )>,
);

/// React schedule, before the area sync: holds the zone names a moved player now stands in.
pub(crate) fn sync_zone_abilities(
    world: &mut World,
    players: &mut QueryState<ZoneQuery, ZoneFilter>,
) {
    let moved: Vec<_> = players
        .iter(world)
        .map(|(player, presence, location, area, held)| {
            let at = presence.zip(location);
            let at = at.map(|(presence, location)| (presence.scene_id, location.pos));
            (player, at, area.copied(), held.cloned())
        })
        .collect();
    if moved.is_empty() {
        return;
    }

    let data = world.resource::<GameData>().0.clone();
    let mut changed = Vec::new();
    for (player, at, area, held) in moved {
        let now = zone_names(&data, at, area.as_ref());
        let before = held.as_ref().map_or(&[][..], |held| &held.0[..]);
        if before != now {
            changed.push((player, now));
        }
    }

    for (player, now) in changed {
        hold(world, player, now);
        world.entity_mut(player).insert(ZonesMoved);
    }
}

/// React schedule, after the area sync: one rebuild sees both, so a hand-off keeps its instance.
pub(crate) fn refresh_zone_abilities(
    world: &mut World,
    players: &mut QueryState<Entity, With<ZonesMoved>>,
) {
    let moved: Vec<Entity> = players.iter(world).collect();
    for player in moved {
        world.entity_mut(player).remove::<ZonesMoved>();
        refresh(world, player, GroupTarget::Team);
    }
}

/// None inside a level 1 area of the zones' scene that `area_admits_zones` refuses.
fn zone_names(
    data: &ResourcePack,
    at: Option<(SceneId, Vec3)>,
    area: Option<&CurrentArea>,
) -> Vec<String> {
    let Some((scene, pos)) = at else {
        return Vec::new();
    };
    let area = area.filter(|area| area.scene == scene);
    if area.is_some_and(|area| !area_admits_zones(data, area)) {
        return Vec::new();
    }

    let names = data.scene().team_ability_zones.abilities_at(scene, pos);

    names.into_iter().map(str::to_owned).collect()
}

/// Whether the area's team groups give an ability some zone of its scene places.
fn area_admits_zones(data: &ResourcePack, area: &CurrentArea) -> bool {
    let zones = &data.scene().team_ability_zones;
    let groups = &data.avatar().ability_groups;

    team_groups(data, area)
        .iter()
        .filter_map(|name| groups.get(name))
        .flat_map(|group| &group.target_abilities)
        .any(|ability| zones.places(area.scene, &ability.ability_name))
}

/// Joining hook: a scene change drops the zones before the new scene's team entity builds.
pub(crate) fn drop_on_scene_change(world: &mut World, player: Entity, _: SceneId) {
    let changes_scene = world
        .get::<Entering>(player)
        .is_some_and(|entering| entering.origin.same_scene() == SameScene::No);
    if changes_scene && world.get::<HeldZones>(player).is_some() {
        hold(world, player, Vec::new());
        refresh(world, player, GroupTarget::Team);
    }
}

fn hold(world: &mut World, player: Entity, names: Vec<String>) {
    if names.is_empty() {
        world.entity_mut(player).remove::<HeldZones>();
    } else {
        world.entity_mut(player).insert(HeldZones(names));
    }
}

/// The held zone names a team entity's list does not already hold.
pub(crate) fn zone_wanted(world: &World, player: Entity, already: &[Wanted]) -> Vec<Wanted> {
    let Some(held) = world.get::<HeldZones>(player) else {
        return Vec::new();
    };

    held.0
        .iter()
        .map(|name| Wanted::named(name, "", Origin::Zone))
        .filter(|want| !already.iter().any(|other| other.name == want.name))
        .collect()
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{EnterType, VisionType};
    use open_shen_types::{AbilityHash, Vec3};
    use open_shen_world_scene::enter::{
        Destination, EnterState, EnterToken, Origin, TransferReason,
    };
    use open_shen_world_scene::entity::VisionContext;
    use open_shen_world_scene::ids::AreaId;
    use open_shen_world_scene::info::{InfoHooks, ServerEntity};
    use open_shen_world_scene::scene::SceneRoot;

    use super::*;
    use crate::instance::Abilities;
    use crate::team::init_server_entity_abilities;
    use crate::testing::{
        GROUP_AREA, Harness, IN_GROUP_ZONE, IN_ZONE, OWNER, PLAIN_AREA, TEAM_GROUP_ABILITY,
        TEAM_GROUP_B_ABILITY,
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

    fn stand_at(standing: &mut Standing, pos: Vec3) {
        let location = PlayerLocation {
            pos,
            ..PlayerLocation::default()
        };
        let player = standing.player;
        standing.harness.world.entity_mut(player).insert(location);
        standing.harness.settle();
    }

    fn count(harness: &Harness, entity: Entity, ability: AbilityHash) -> usize {
        harness
            .world
            .get::<Abilities>(entity)
            .map_or(0, |abilities| {
                abilities
                    .iter()
                    .filter(|instance| instance.config.hash == ability)
                    .count()
            })
    }

    #[test]
    fn standing_in_a_zone_gives_the_team_entity_its_ability() {
        let mut standing = standing();

        stand_at(&mut standing, IN_ZONE);

        let harness = &standing.harness;
        assert_eq!(count(harness, standing.team, TEAM_GROUP_B_ABILITY), 1);
        assert_eq!(count(harness, standing.team, TEAM_GROUP_ABILITY), 0);
        assert_eq!(count(harness, standing.avatar, TEAM_GROUP_B_ABILITY), 0);
    }

    #[test]
    fn moving_inside_a_zone_keeps_the_instance_and_walking_out_removes_it() {
        let mut standing = standing();
        stand_at(&mut standing, IN_ZONE);
        let first = standing
            .harness
            .world
            .get::<Abilities>(standing.team)
            .unwrap();
        let first: Vec<_> = first.iter().map(|instance| instance.id).collect();

        stand_at(&mut standing, IN_ZONE + Vec3::new(1.0, 1.0, 1.0));
        let again = standing
            .harness
            .world
            .get::<Abilities>(standing.team)
            .unwrap();
        let again: Vec<_> = again.iter().map(|instance| instance.id).collect();
        assert_eq!(again, first);

        stand_at(&mut standing, IN_ZONE + Vec3::new(20.0, 0.0, 0.0));
        let harness = &standing.harness;
        assert_eq!(count(harness, standing.team, TEAM_GROUP_B_ABILITY), 0);
        assert!(harness.world.get::<HeldZones>(standing.player).is_none());
    }

    #[test]
    fn a_zone_holds_nothing_above_its_top() {
        let mut standing = standing();

        stand_at(&mut standing, IN_ZONE + Vec3::new(0.0, 50.0, 0.0));

        assert_eq!(
            count(&standing.harness, standing.team, TEAM_GROUP_B_ABILITY),
            0
        );
    }

    #[test]
    fn a_zone_of_another_scene_holds_nothing() {
        let mut standing = standing();
        let dungeon = standing.harness.level_dungeon();
        let root = *standing.harness.world.get::<SceneRoot>(dungeon).unwrap();
        let presence = ScenePresence {
            scene: dungeon,
            scene_id: root.id,
            kind: root.kind,
        };
        let player = standing.player;
        standing.harness.world.entity_mut(player).insert(presence);

        stand_at(&mut standing, IN_ZONE);

        assert!(
            standing
                .harness
                .world
                .get::<HeldZones>(standing.player)
                .is_none()
        );
    }

    fn stand_in_group_area(standing: &mut Standing) {
        stand_in(standing, GROUP_AREA);
    }

    fn stand_in(standing: &mut Standing, level1: u32) {
        let area = CurrentArea {
            scene: SceneId(3),
            level1: AreaId(level1),
            level2: AreaId(0),
        };
        let player = standing.player;
        standing.harness.world.entity_mut(player).insert(area);
        standing.harness.settle();
    }

    #[test]
    fn a_zone_holds_nothing_in_an_area_whose_groups_give_no_zone_ability() {
        let mut standing = standing();
        stand_in(&mut standing, PLAIN_AREA);

        stand_at(&mut standing, IN_ZONE);

        let harness = &standing.harness;
        assert_eq!(count(harness, standing.team, TEAM_GROUP_B_ABILITY), 0);
        assert!(harness.world.get::<HeldZones>(standing.player).is_none());
    }

    #[test]
    fn a_zone_holds_in_an_area_whose_groups_give_another_zone_ability() {
        let mut standing = standing();
        stand_in_group_area(&mut standing);

        stand_at(&mut standing, IN_ZONE);

        assert_eq!(
            count(&standing.harness, standing.team, TEAM_GROUP_B_ABILITY),
            1
        );
    }

    #[test]
    fn crossing_into_an_admitting_area_without_moving_gives_the_zone() {
        let mut standing = standing();
        stand_in(&mut standing, PLAIN_AREA);
        stand_at(&mut standing, IN_ZONE);

        stand_in_group_area(&mut standing);
        assert_eq!(
            count(&standing.harness, standing.team, TEAM_GROUP_B_ABILITY),
            1
        );

        stand_in(&mut standing, PLAIN_AREA);
        assert_eq!(
            count(&standing.harness, standing.team, TEAM_GROUP_B_ABILITY),
            0
        );
    }

    #[test]
    fn a_zone_never_doubles_an_ability_an_area_group_gives() {
        let mut standing = standing();
        stand_in_group_area(&mut standing);

        stand_at(&mut standing, IN_GROUP_ZONE);
        assert_eq!(
            count(&standing.harness, standing.team, TEAM_GROUP_ABILITY),
            1
        );

        stand_at(&mut standing, IN_ZONE);
        assert_eq!(
            count(&standing.harness, standing.team, TEAM_GROUP_ABILITY),
            1,
            "the area group still gives it"
        );
    }

    #[test]
    fn leaving_the_area_keeps_an_ability_the_zone_still_gives() {
        let mut standing = standing();
        stand_in_group_area(&mut standing);
        stand_at(&mut standing, IN_GROUP_ZONE);

        let player = standing.player;
        standing
            .harness
            .world
            .entity_mut(player)
            .remove::<CurrentArea>();
        standing.harness.settle();

        assert_eq!(
            count(&standing.harness, standing.team, TEAM_GROUP_ABILITY),
            1
        );
    }

    #[test]
    fn leaving_the_area_into_a_zone_in_one_pass_keeps_the_instance() {
        let mut standing = standing();
        stand_in_group_area(&mut standing);
        let ids = |standing: &Standing| -> Vec<_> {
            let abilities = standing.harness.world.get::<Abilities>(standing.team);
            abilities
                .unwrap()
                .iter()
                .map(|instance| instance.id)
                .collect()
        };
        let before = ids(&standing);

        let location = PlayerLocation {
            pos: IN_GROUP_ZONE,
            ..PlayerLocation::default()
        };
        let mut player = standing.harness.world.entity_mut(standing.player);
        player.remove::<CurrentArea>();
        player.insert(location);
        standing.harness.settle();

        assert_eq!(ids(&standing), before);
    }

    #[test]
    fn leaving_a_zone_into_the_area_in_one_pass_keeps_the_instance() {
        let mut standing = standing();
        stand_at(&mut standing, IN_GROUP_ZONE);
        let ids = |standing: &Standing| -> Vec<_> {
            let abilities = standing.harness.world.get::<Abilities>(standing.team);
            abilities
                .unwrap()
                .iter()
                .map(|instance| instance.id)
                .collect()
        };
        let before = ids(&standing);
        let area = CurrentArea {
            scene: SceneId(3),
            level1: AreaId(GROUP_AREA),
            level2: AreaId(0),
        };
        let location = PlayerLocation::default();
        let mut player = standing.harness.world.entity_mut(standing.player);
        player.insert((area, location));
        standing.harness.settle();

        assert_eq!(ids(&standing), before);
    }

    /// `join_scene`'s joining hooks for a move into `scene`, without its spawns.
    fn start_joining(standing: &mut Standing, scene: Entity) {
        let world = &mut standing.harness.world;
        let root = *world.get::<SceneRoot>(scene).unwrap();
        let entering = Entering {
            token: EnterToken(1000),
            state: EnterState::Initialized,
            dest: Destination {
                scene_id: root.id,
                kind: root.kind,
                pos: Vec3::ZERO,
                rot: Vec3::ZERO,
                dungeon: None,
            },
            reason: TransferReason::DungeonEnter,
            enter_type: EnterType::ENTER_DUNGEON,
            origin: Origin::InWorld {
                scene_id: SceneId(3),
                pos: Vec3::ZERO,
                same_scene: SameScene::No,
            },
            vision: VisionContext {
                kind: VisionType::MEET,
                param: 0,
            },
        };
        world.entity_mut(standing.player).insert(entering);

        for hook in world.resource::<InfoHooks>().joining.clone() {
            hook(world, standing.player, root.id);
        }
    }

    #[test]
    fn a_scene_change_drops_the_zones_before_the_new_team_entity_builds() {
        let mut standing = standing();
        stand_at(&mut standing, IN_ZONE);
        let dungeon = standing.harness.level_dungeon();

        start_joining(&mut standing, dungeon);
        let team = standing.harness.team_entity(OWNER, dungeon);
        init_server_entity_abilities(&mut standing.harness.world, team, ServerEntity::Team);

        let harness = &standing.harness;
        assert_eq!(count(harness, team, TEAM_GROUP_B_ABILITY), 0);
        assert!(harness.world.get::<HeldZones>(standing.player).is_none());
    }
}
