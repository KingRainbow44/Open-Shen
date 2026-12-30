//! A level 1 world area's and a scene's own ability groups, held while the player stands there.

use bevy_ecs::query::QueryState;
use open_shen_ecs::prelude::*;
use open_shen_resources::{ResourcePack, SceneAbilityGroup, WorldAreaRow, WorldAreaType};
use open_shen_types::{SceneId, Vec3};
use open_shen_world_scene::area::CurrentArea;
use open_shen_world_scene::enter::{Entering, SameScene, ScenePresence};
use open_shen_world_scene::ids::AreaId;
use open_shen_world_scene::movement::location::PlayerLocation;

use crate::grant::group::{
    AbilityGroups, GroupTarget, attach_ability_groups, detach_ability_groups,
};

/// What names the groups where a player stands.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Ground {
    scene: SceneId,
    level1: Option<AreaId>,
    /// The scene's `Server/SceneAbilityGroup.json` rows holding the spot, by index.
    rows: Vec<usize>,
}

impl Ground {
    /// An area of another scene, like a mirrored big world's, lends nothing.
    fn at(data: &ResourcePack, scene: SceneId, pos: Vec3, area: Option<&CurrentArea>) -> Self {
        let level1 = area
            .filter(|area| area.scene == scene)
            .map(|area| area.level1);
        let rows = data.scene().scene_ability_groups.of_scene(scene);
        let rows = rows.iter().enumerate().filter(|(_, row)| row.holds(pos));

        Self {
            scene,
            level1,
            rows: rows.map(|(index, _)| index).collect(),
        }
    }

    /// Each group once, the area's first.
    fn groups<'a>(&self, data: &'a ResourcePack, target: GroupTarget) -> Vec<&'a str> {
        let area = self
            .level1
            .and_then(|level1| level1_row(data, self.scene, level1));
        let rows = data.scene().scene_ability_groups.of_scene(self.scene);
        let of_scene = self
            .rows
            .iter()
            .filter_map(|&index| rows.get(index))
            .flat_map(|row| scene_groups(row, target));

        let mut names: Vec<&str> = Vec::new();
        for name in area_groups(area, target).iter().chain(of_scene) {
            if !names.contains(&name.as_str()) {
                names.push(name);
            }
        }

        names
    }
}

/// On the player, runtime only: the ground whose groups it holds.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub(crate) struct HeldArea {
    ground: Ground,
    /// Only the names this hold attached. One another system held first stays that system's.
    team: Vec<String>,
    avatars: Vec<String>,
}

impl HeldArea {
    fn attached(held: Option<&Self>, target: GroupTarget) -> &[String] {
        match (held, target) {
            (None, _) => &[],
            (Some(held), GroupTarget::Team) => &held.team,
            (Some(held), GroupTarget::Avatars) => &held.avatars,
        }
    }
}

pub(crate) type AreaQuery = (
    Entity,
    Option<&'static ScenePresence>,
    Option<&'static PlayerLocation>,
    Option<&'static CurrentArea>,
    Option<&'static HeldArea>,
);
pub(crate) type AreaFilter = (
    With<PlayerUid>,
    Or<(
        Changed<ScenePresence>,
        Changed<PlayerLocation>,
        Changed<CurrentArea>,
        (With<HeldArea>, Without<CurrentArea>),
    )>,
);

/// Swaps the groups of the ground a player left for those of the one it entered.
pub(crate) fn sync_area_groups(world: &mut World, players: &mut QueryState<AreaQuery, AreaFilter>) {
    let data = world.resource::<GameData>().0.clone();
    let moved: Vec<(Entity, Option<Ground>)> = players
        .iter(world)
        .filter_map(|(player, presence, location, area, held)| {
            let pos = location.map(|location| location.pos).unwrap_or_default();
            let now = presence.map(|presence| Ground::at(&data, presence.scene_id, pos, area));
            (held.map(|held| &held.ground) != now.as_ref()).then_some((player, now))
        })
        .collect();
    for (player, now) in moved {
        swap_groups(world, player, now);
    }
}

/// Joining hook: a scene change drops the groups before the new scene's team and avatars build.
pub(crate) fn drop_on_scene_change(world: &mut World, player: Entity, _: SceneId) {
    let changes_scene = world
        .get::<Entering>(player)
        .is_some_and(|entering| entering.origin.same_scene() == SameScene::No);
    if changes_scene && world.get::<HeldArea>(player).is_some() {
        swap_groups(world, player, None);
    }
}

/// Only the groups one side names move, so a group both name keeps its instances.
fn swap_groups(world: &mut World, player: Entity, now: Option<Ground>) {
    let data = world.resource::<GameData>().0.clone();
    let held = world.entity_mut(player).take::<HeldArea>();

    let [team, avatars] = [GroupTarget::Team, GroupTarget::Avatars].map(|target| {
        let attached = HeldArea::attached(held.as_ref(), target);
        let wanted = now
            .as_ref()
            .map_or_else(Vec::new, |ground| ground.groups(&data, target));
        swap_target(world, player, target, attached, &wanted)
    });

    if let Some(ground) = now {
        let held = HeldArea { ground, team, avatars };
        world.entity_mut(player).insert(held);
    }
}

/// The names the hold owns after the move: those it kept, then those it attached.
fn swap_target(
    world: &mut World,
    player: Entity,
    target: GroupTarget,
    attached: &[String],
    wanted: &[&str],
) -> Vec<String> {
    let wants = |name: &String| wanted.contains(&name.as_str());
    let gone = attached.iter().filter(|name| !wants(name));
    detach_ability_groups(world, player, target, gone.map(String::as_str));

    let free: Vec<&str> = wanted
        .iter()
        .copied()
        .filter(|name| !attached.iter().any(|held| held == name))
        .filter(|name| !holds(world, player, target, name))
        .collect();
    attach_ability_groups(world, player, target, free.iter().copied());

    let kept = attached.iter().filter(|name| wants(name)).cloned();
    let added = free
        .into_iter()
        .filter(|name| holds(world, player, target, name))
        .map(str::to_owned);

    kept.chain(added).collect()
}

fn holds(world: &World, player: Entity, target: GroupTarget, name: &str) -> bool {
    world
        .get::<AbilityGroups>(player)
        .is_some_and(|groups| groups.held(target).contains(name))
}

/// The team ability group names the level 1 row of `area` lists.
///
/// None without a row.
pub(crate) fn team_groups<'a>(data: &'a ResourcePack, area: &CurrentArea) -> &'a [String] {
    area_groups(level1_row(data, area.scene, area.level1), GroupTarget::Team)
}

fn level1_row(data: &ResourcePack, scene: SceneId, level1: AreaId) -> Option<&WorldAreaRow> {
    data.scene().world_areas.iter().find(|row| {
        row.area_type == WorldAreaType::Level1 && row.scene_id == scene && row.area_id1 == level1.0
    })
}

fn area_groups(row: Option<&WorldAreaRow>, target: GroupTarget) -> &[String] {
    let Some(row) = row else {
        return &[];
    };
    match target {
        GroupTarget::Team => &row.team_ability_group_list,
        GroupTarget::Avatars => &row.avatar_ability_group_list,
    }
}

fn scene_groups(row: &SceneAbilityGroup, target: GroupTarget) -> &[String] {
    match target {
        GroupTarget::Team => &row.team,
        GroupTarget::Avatars => &row.avatars,
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{EnterType, VisionType};
    use open_shen_types::AbilityHash;
    use open_shen_world_scene::enter::{
        Destination, EnterState, EnterToken, Origin, TransferReason,
    };
    use open_shen_world_scene::entity::VisionContext;
    use open_shen_world_scene::info::{InfoHooks, ServerEntity};
    use open_shen_world_scene::scene::{SceneRoot, retire_scene};

    use super::*;
    use crate::grant::team::init_server_entity_abilities;
    use crate::instance::Abilities;
    use crate::instance::ids::InstancedAbilityId;
    use crate::testing::{
        AVATAR_GROUP, AVATAR_GROUP_ABILITY, GROUP_AREA, Harness, IN_ZONE, OWNER, TEAM_GROUP,
        TEAM_GROUP_ABILITY, TEAM_GROUP_B_ABILITY, WIDER_GROUP_AREA,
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

        Standing { harness, player, avatar, team }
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

    #[test]
    fn moving_between_areas_swaps_the_avatar_groups_too() {
        let mut standing = standing();
        stand_in(&mut standing, GROUP_AREA);
        assert!(instance(&standing.harness, standing.avatar, TEAM_GROUP_ABILITY).is_none());

        stand_in(&mut standing, WIDER_GROUP_AREA);
        assert!(instance(&standing.harness, standing.avatar, TEAM_GROUP_ABILITY).is_some());

        stand_in(&mut standing, GROUP_AREA);
        let harness = &standing.harness;
        assert!(instance(harness, standing.avatar, TEAM_GROUP_ABILITY).is_none());
        assert!(instance(harness, standing.avatar, AVATAR_GROUP_ABILITY).is_some());
    }

    fn leave_every_area(standing: &mut Standing) {
        let player = standing.player;
        standing
            .harness
            .world
            .entity_mut(player)
            .remove::<CurrentArea>();
        standing.harness.settle();
    }

    #[test]
    fn a_group_another_system_held_first_stays_after_leaving_the_area() {
        let mut standing = standing();
        let (player, world) = (standing.player, &mut standing.harness.world);
        attach_ability_groups(world, player, GroupTarget::Team, [TEAM_GROUP]);
        attach_ability_groups(world, player, GroupTarget::Avatars, [AVATAR_GROUP]);

        stand_in(&mut standing, GROUP_AREA);
        leave_every_area(&mut standing);

        let harness = &standing.harness;
        assert!(instance(harness, standing.team, TEAM_GROUP_ABILITY).is_some());
        assert!(instance(harness, standing.avatar, AVATAR_GROUP_ABILITY).is_some());
    }

    #[test]
    fn a_group_the_area_attached_first_leaves_with_the_area() {
        let mut standing = standing();
        stand_in(&mut standing, GROUP_AREA);
        let (player, world) = (standing.player, &mut standing.harness.world);
        assert!(!attach_ability_groups(
            world,
            player,
            GroupTarget::Team,
            [TEAM_GROUP]
        ));

        leave_every_area(&mut standing);

        let harness = &standing.harness;
        assert!(instance(harness, standing.team, TEAM_GROUP_ABILITY).is_none());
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
            vision: VisionContext { kind: VisionType::MEET, param: 0 },
        };

        world.entity_mut(standing.player).insert(entering);

        for hook in world.resource::<InfoHooks>().joining.clone() {
            hook(world, standing.player, root.id);
        }
    }

    #[test]
    fn a_scene_change_drops_the_area_groups_before_the_new_team_entity_builds() {
        let mut standing = standing();
        stand_in(&mut standing, WIDER_GROUP_AREA);
        let dungeon = standing.harness.level_dungeon();

        start_joining(&mut standing, dungeon);
        let team = standing.harness.team_entity(OWNER, dungeon);
        init_server_entity_abilities(&mut standing.harness.world, team, ServerEntity::Team);

        let harness = &standing.harness;
        assert!(instance(harness, team, TEAM_GROUP_ABILITY).is_none());
        assert!(instance(harness, team, TEAM_GROUP_B_ABILITY).is_none());
        let groups = harness.world.get::<AbilityGroups>(standing.player).unwrap();
        assert!(groups.held(GroupTarget::Team).is_empty());
        assert!(groups.held(GroupTarget::Avatars).is_empty());
    }

    /// `OWNER` moved into a fresh `GROUP_DUNGEON` instance at `pos`, as `join_scene` does it.
    fn join_group_dungeon(standing: &mut Standing, pos: Vec3) {
        let dungeon = standing.harness.group_dungeon();
        start_joining(standing, dungeon);

        let harness = &mut standing.harness;
        standing.team = harness.team_entity(OWNER, dungeon);
        init_server_entity_abilities(&mut harness.world, standing.team, ServerEntity::Team);
        standing.avatar = harness.enter(OWNER, dungeon, pos);
        walk_to(standing, pos);
    }

    fn walk_to(standing: &mut Standing, pos: Vec3) {
        let location = PlayerLocation { pos, ..PlayerLocation::default() };
        let player = standing.player;
        standing.harness.world.entity_mut(player).insert(location);
        standing.harness.settle();
    }

    #[test]
    fn a_dungeon_with_a_scene_row_gives_its_team_and_avatar_groups_without_an_area() {
        let mut standing = standing();

        join_group_dungeon(&mut standing, Vec3::ZERO);

        let harness = &standing.harness;
        assert!(instance(harness, standing.team, TEAM_GROUP_ABILITY).is_some());
        assert!(instance(harness, standing.avatar, AVATAR_GROUP_ABILITY).is_some());
        assert!(instance(harness, standing.team, TEAM_GROUP_B_ABILITY).is_none());
    }

    #[test]
    fn an_outlined_scene_row_holds_only_while_the_player_stands_in_it() {
        let mut standing = standing();
        join_group_dungeon(&mut standing, IN_ZONE);
        let whole_scene = instance(&standing.harness, standing.team, TEAM_GROUP_ABILITY);
        assert!(whole_scene.is_some());
        assert!(instance(&standing.harness, standing.team, TEAM_GROUP_B_ABILITY).is_some());

        walk_to(&mut standing, Vec3::ZERO);

        let harness = &standing.harness;
        assert!(instance(harness, standing.team, TEAM_GROUP_B_ABILITY).is_none());
        assert_eq!(
            instance(harness, standing.team, TEAM_GROUP_ABILITY),
            whole_scene
        );
    }

    #[test]
    fn a_scene_row_leaves_with_its_scene() {
        let mut standing = standing();
        join_group_dungeon(&mut standing, IN_ZONE);

        let scene = standing.harness.level_dungeon();
        start_joining(&mut standing, scene);
        let harness = &mut standing.harness;
        let team = harness.team_entity(OWNER, scene);
        init_server_entity_abilities(&mut harness.world, team, ServerEntity::Team);
        harness.enter(OWNER, scene, IN_ZONE);
        harness.settle();

        assert!(instance(harness, team, TEAM_GROUP_ABILITY).is_none());
        assert!(instance(harness, team, TEAM_GROUP_B_ABILITY).is_none());
        let groups = harness.world.get::<AbilityGroups>(standing.player).unwrap();
        assert!(groups.held(GroupTarget::Team).is_empty());
        assert!(groups.held(GroupTarget::Avatars).is_empty());
    }

    #[test]
    fn a_dungeon_entered_again_gives_its_scene_row_groups_again() {
        let mut standing = standing();
        join_group_dungeon(&mut standing, IN_ZONE);
        let left = leave_retired_scene(&mut standing);

        join_group_dungeon(&mut standing, IN_ZONE);

        let harness = &standing.harness;
        let presence = harness.world.get::<ScenePresence>(standing.player).unwrap();
        assert_ne!(presence.scene, left);
        assert!(instance(harness, standing.team, TEAM_GROUP_ABILITY).is_some());
        assert!(instance(harness, standing.team, TEAM_GROUP_B_ABILITY).is_some());
        assert!(instance(harness, standing.avatar, AVATAR_GROUP_ABILITY).is_some());
    }

    /// The player out of its scene, which the next join replaces with a fresh instance.
    fn leave_retired_scene(standing: &mut Standing) -> Entity {
        let (player, world) = (standing.player, &mut standing.harness.world);
        let presence = world.entity_mut(player).take::<ScenePresence>().unwrap();
        retire_scene(world, presence.scene);
        standing.harness.settle();

        presence.scene
    }

    #[test]
    fn an_area_of_another_scene_gives_a_dungeon_nothing() {
        let mut standing = standing();
        let scene = standing.harness.level_dungeon();
        start_joining(&mut standing, scene);
        let harness = &mut standing.harness;
        standing.team = harness.team_entity(OWNER, scene);
        init_server_entity_abilities(&mut harness.world, standing.team, ServerEntity::Team);
        harness.enter(OWNER, scene, Vec3::ZERO);

        stand_in(&mut standing, GROUP_AREA);

        let harness = &standing.harness;
        assert!(instance(harness, standing.team, TEAM_GROUP_ABILITY).is_none());
    }
}
