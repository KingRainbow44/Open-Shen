use open_shen_ecs::prelude::*;
use open_shen_resources::ResourcePack;
use open_shen_world_scene::ids::InScene;
use open_shen_world_scene::info::ServerEntity;
use open_shen_world_scene::kind::SceneKind;
use open_shen_world_scene::scene::SceneRoot;
use open_shen_world_scene::team::entities::TeamEntity;

use crate::grant::{Wanted, default_wanted, entries_wanted, reconcile};
use crate::group::{GroupTarget, group_wanted};
use crate::instance::Origin;

/// `InfoHooks::spawned`: the `ConfigGlobalCombat` lists, then a scene's level `abilities`.
pub fn init_server_entity_abilities(world: &mut World, entity: Entity, kind: ServerEntity) {
    let wanted = server_entity_wanted(world, entity, kind);
    reconcile(world, entity, &wanted);
}

/// A team entity's list ends with its owner's team ability groups.
pub(crate) fn server_entity_wanted(
    world: &World,
    entity: Entity,
    kind: ServerEntity,
) -> Vec<Wanted> {
    let data = world.resource::<GameData>().0.clone();
    let defaults = &data.ability().defaults;
    // No dungeon list: neither obfuscated 7.2 candidate is identified, so 3.4's goes unsent.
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
    }

    wanted
}

/// Empty in a dungeon: official's dungeon list goes before these, and 7.2's is still unnamed.
fn scene_level_wanted(world: &World, scene: Entity, data: &ResourcePack) -> Vec<Wanted> {
    let Some(root) = world.get::<SceneRoot>(scene) else {
        return Vec::new();
    };
    if root.kind == SceneKind::Dungeon {
        return Vec::new();
    }

    data.scene()
        .scenes
        .get(root.id)
        .and_then(|row| data.ability().level_entities.get(&row.level_entity_config))
        .map_or_else(Vec::new, |level| {
            entries_wanted(&level.abilities, Origin::Default)
        })
}

/// Official `getAllDynamicConfigAbilities`: its scene's level `teamAbilities`, dungeons included.
fn team_level_wanted(world: &World, team: Entity, data: &ResourcePack) -> Vec<Wanted> {
    let level = world
        .get::<InScene>(team)
        .and_then(|in_scene| world.get::<SceneRoot>(in_scene.scene))
        .and_then(|root| data.scene().scenes.get(root.id))
        .and_then(|row| data.ability().level_entities.get(&row.level_entity_config));
    level.map_or_else(Vec::new, |level| {
        entries_wanted(&level.team_abilities, Origin::Default)
    })
}

#[cfg(test)]
mod tests {
    use open_shen_types::AbilityHash;

    use super::*;
    use crate::instance::Abilities;
    use crate::testing::{
        Harness, LEVEL_ABILITIES, LEVEL_SCENE_ABILITY, LEVEL_TEAM_ABILITY, MP_LEVEL_ABILITY, OWNER,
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
    fn a_dungeon_scene_leaves_its_level_config_abilities_out() {
        let mut harness = Harness::new();

        let dungeon = harness.level_dungeon();

        assert_eq!(held(&mut harness, dungeon), level_lists());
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
}
