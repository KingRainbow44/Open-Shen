use open_shen_ecs::prelude::*;
use open_shen_world_scene::info::ServerEntity;

use crate::grant::{default_wanted, reconcile};

/// `InfoHooks::spawned`: the scene, team and mp level entities' `ConfigGlobalCombat` lists.
pub fn init_server_entity_abilities(world: &mut World, entity: Entity, kind: ServerEntity) {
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
    reconcile(world, entity, &default_wanted(names));
}

#[cfg(test)]
mod tests {
    use open_shen_types::AbilityHash;

    use super::*;
    use crate::instance::{Abilities, Origin};
    use crate::testing::{Harness, LEVEL_ABILITIES, MP_LEVEL_ABILITY, TEAM_ABILITY};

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

    #[test]
    fn scene_team_and_mp_level_entities_get_their_default_lists() {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        let team = harness.world.spawn_empty().id();
        let mp_level = harness.world.spawn_empty().id();

        init_server_entity_abilities(&mut harness.world, team, ServerEntity::Team);
        init_server_entity_abilities(&mut harness.world, mp_level, ServerEntity::MpLevel);

        let level: Vec<_> = LEVEL_ABILITIES
            .iter()
            .zip(1..)
            .map(|(name, id)| (id, *name))
            .collect();
        assert_eq!(
            held(&mut harness, scene),
            level,
            "registered as a spawned hook"
        );
        assert_eq!(held(&mut harness, team), [(1, TEAM_ABILITY)]);
        assert_eq!(held(&mut harness, mp_level), [(1, MP_LEVEL_ABILITY)]);
    }
}
