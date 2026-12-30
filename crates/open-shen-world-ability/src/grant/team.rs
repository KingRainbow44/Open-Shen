use open_shen_ecs::prelude::*;
use open_shen_resources::ResourcePack;
use open_shen_world_scene::ids::InScene;
use open_shen_world_scene::info::ServerEntity;
use open_shen_world_scene::team::entities::TeamEntity;

use crate::grant::group::{GroupTarget, group_wanted};
use crate::grant::zone::zone_wanted;
use crate::grant::{Wanted, default_wanted, drop_repeats, entries_wanted, reconcile, scene_levels};
use crate::instance::Origin;
use crate::level_bank::bank_wanted;

/// `InfoHooks::spawned`: the `ConfigGlobalCombat` lists, then a scene's level `abilities`.
pub fn init_server_entity_abilities(world: &mut World, entity: Entity, kind: ServerEntity) {
    let wanted = server_entity_wanted(world, entity, kind);
    reconcile(world, entity, &wanted);
}

/// A team entity's list ends with its owner's team ability groups, its zones, then its level banks.
pub(crate) fn server_entity_wanted(
    world: &World,
    entity: Entity,
    kind: ServerEntity,
) -> Vec<Wanted> {
    let data = world.resource::<GameData>().0.clone();
    let defaults = &data.ability().defaults;
    // No dungeon list: 7.2 ships none, and 3.4's was empty.
    let names: Vec<&String> = match kind {
        ServerEntity::Scene => defaults
            .level_element_abilities
            .iter()
            .chain(&defaults.level_default_abilities)
            .chain(&defaults.level_item_abilities)
            .chain(&defaults.level_sbuff_abilities)
            .collect(),
        ServerEntity::Team => defaults.default_team_abilities.iter().collect(),
        ServerEntity::MpLevel => defaults.default_mp_level_abilities.iter().collect(),
    };

    let mut wanted = default_wanted(names);
    if kind == ServerEntity::Scene {
        wanted.extend(scene_level_wanted(world, entity, &data));
    }

    if kind == ServerEntity::Team {
        wanted.extend(team_level_wanted(world, entity, &data));
    }

    if kind == ServerEntity::Team
        && let Some(owner) = world.get::<TeamEntity>(entity).map(|team| team.owner)
        && let Some(player) = world.resource::<PlayerIndex>().get(owner)
    {
        wanted.extend(group_wanted(world, player, GroupTarget::Team));
        // A scene's level config and the groups held there may name the same ability.
        drop_repeats(&mut wanted);

        let zones = zone_wanted(world, player, &wanted);
        wanted.extend(zones);
        let banks = bank_wanted(world, player, &wanted);
        wanted.extend(banks);
    }

    wanted
}

/// Every scene, dungeons too: 7.2 ships no dungeon list to go before these.
fn scene_level_wanted(world: &World, scene: Entity, data: &ResourcePack) -> Vec<Wanted> {
    let mut wanted = Vec::new();
    for level in scene_levels(world, data, scene) {
        wanted.extend(entries_wanted(&level.abilities, Origin::Default));
    }

    wanted
}

/// Its scene's level `teamAbilities`, dungeons included.
fn team_level_wanted(world: &World, team: Entity, data: &ResourcePack) -> Vec<Wanted> {
    let Some(in_scene) = world.get::<InScene>(team) else {
        return Vec::new();
    };

    let mut wanted = Vec::new();
    for level in scene_levels(world, data, in_scene.scene) {
        wanted.extend(entries_wanted(&level.team_abilities, Origin::Default));
    }

    wanted
}

/// `InfoHooks::level_configs_changed`: the scene's list rebuilt with the new configs.
pub(crate) fn level_configs_changed(world: &mut World, scene: Entity) {
    init_server_entity_abilities(world, scene, ServerEntity::Scene);
}

#[cfg(test)]
mod tests {
    use open_shen_types::AbilityHash;

    use super::*;
    use crate::grant::group::attach_ability_groups;
    use crate::instance::Abilities;
    use open_shen_world_scene::scene::level_config::add_level_config;

    use crate::testing::{
        EXTRA_LEVEL, EXTRA_SCENE_ABILITY, EXTRA_TEAM_ABILITY, Harness, LEVEL_ABILITIES,
        LEVEL_SCENE_ABILITY, LEVEL_TEAM_ABILITY, LEVEL_TEAM_GROUP, MP_LEVEL_ABILITY, OWNER,
        TEAM_ABILITY,
    };

    fn held(harness: &mut Harness, entity: Entity) -> Vec<(u32, AbilityHash)> {
        let abilities = harness.world.get::<Abilities>(entity).unwrap();
        assert!(
            abilities
                .iter()
                .all(|instance| instance.origin == Origin::Default)
        );

        abilities
            .iter()
            .map(|instance| (instance.id.0, instance.config.hash))
            .collect()
    }

    fn level_lists() -> Vec<(u32, AbilityHash)> {
        LEVEL_ABILITIES
            .iter()
            .zip(1..)
            .map(|(name, id)| (id, *name))
            .collect()
    }

    #[test]
    fn scene_team_and_mp_level_entities_get_their_default_lists() {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        let team = harness.world.spawn_empty().id();
        let mp_level = harness.world.spawn_empty().id();

        init_server_entity_abilities(&mut harness.world, team, ServerEntity::Team);
        init_server_entity_abilities(&mut harness.world, mp_level, ServerEntity::MpLevel);

        let mut level = level_lists();
        level.push((5, LEVEL_SCENE_ABILITY));
        assert_eq!(
            held(&mut harness, scene),
            level,
            "registered as a spawned hook"
        );
        assert_eq!(held(&mut harness, team), [(1, TEAM_ABILITY)]);
        assert_eq!(held(&mut harness, mp_level), [(1, MP_LEVEL_ABILITY)]);
    }

    #[test]
    fn a_dungeon_scene_takes_its_rows_level_config_abilities_too() {
        let mut harness = Harness::new();

        let dungeon = harness.level_dungeon();

        let mut wanted = level_lists();
        wanted.push((5, LEVEL_SCENE_ABILITY));
        assert_eq!(held(&mut harness, dungeon), wanted);
    }

    #[test]
    fn an_added_level_config_gives_the_scene_its_abilities_after_the_rows() {
        let mut harness = Harness::new();
        let dungeon = harness.level_dungeon();

        add_level_config(&mut harness.world, dungeon, EXTRA_LEVEL);
        harness.settle();

        let mut wanted = level_lists();
        wanted.extend([(5, LEVEL_SCENE_ABILITY), (6, EXTRA_SCENE_ABILITY)]);
        assert_eq!(held(&mut harness, dungeon), wanted);
    }

    #[test]
    fn a_team_entity_takes_every_level_configs_team_abilities() {
        let mut harness = Harness::new();
        let dungeon = harness.level_dungeon();
        add_level_config(&mut harness.world, dungeon, EXTRA_LEVEL);
        let team = harness.team_entity(OWNER, dungeon);

        init_server_entity_abilities(&mut harness.world, team, ServerEntity::Team);

        let wanted = [
            (1, TEAM_ABILITY),
            (2, LEVEL_TEAM_ABILITY),
            (3, EXTRA_TEAM_ABILITY),
        ];
        assert_eq!(held(&mut harness, team), wanted);
    }

    #[test]
    fn a_team_entity_takes_its_scenes_level_team_abilities_after_the_defaults_in_a_dungeon() {
        let mut harness = Harness::new();
        let dungeon = harness.level_dungeon();
        let team = harness.team_entity(OWNER, dungeon);

        init_server_entity_abilities(&mut harness.world, team, ServerEntity::Team);

        let wanted = [(1, TEAM_ABILITY), (2, LEVEL_TEAM_ABILITY)];
        assert_eq!(held(&mut harness, team), wanted);
    }

    #[test]
    fn an_ability_a_level_config_and_a_held_group_both_name_is_given_once() {
        let mut harness = Harness::new();
        let dungeon = harness.level_dungeon();
        let team = harness.team_entity(OWNER, dungeon);
        let player = harness.player(OWNER);
        let groups = [LEVEL_TEAM_GROUP];
        attach_ability_groups(&mut harness.world, player, GroupTarget::Team, groups);

        init_server_entity_abilities(&mut harness.world, team, ServerEntity::Team);

        let wanted = [(1, TEAM_ABILITY), (2, LEVEL_TEAM_ABILITY)];
        assert_eq!(held(&mut harness, team), wanted);
    }
}
