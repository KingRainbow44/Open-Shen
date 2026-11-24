//! Official `recordElementReactionModifierSource`: whose reaction a level modifier carries.

use open_shen_ecs::prelude::*;
use open_shen_types::{AbilityHash, EntityId};
use open_shen_world_combat::{
    ReactionSite, ReactionType, ShockSource, WatchedReaction, original_player,
};
use open_shen_world_scene::ids::{InScene, entity_by_id};
use open_shen_world_scene::scene::SceneRoot;

const ELECTRIC: AbilityHash = AbilityHash::of("ElementAbility_Electric");
const FREEZE: AbilityHash = AbilityHash::of("ElementAbility_Freeze");
const SHOCK_MODIFIERS: [&str; 2] = ["Shock_Modifier", "Shock_Alter_Modifier"];
const FREEZE_MODIFIERS: [&str; 2] = ["FreezeModifier", "Freeze_Alter_Modifier"];

/// After `modifier` of `ability` landed on `target`; only a scene caster's modifier counts.
pub(crate) fn record(
    world: &mut World,
    target: Entity,
    caster: Option<Entity>,
    ability: AbilityHash,
    modifier: &str,
    apply_entity_id: u32,
) {
    let shock = ability == ELECTRIC && SHOCK_MODIFIERS.contains(&modifier);
    let freeze = ability == FREEZE && FREEZE_MODIFIERS.contains(&modifier);
    if !(shock || freeze) || caster.is_none_or(|caster| world.get::<SceneRoot>(caster).is_none()) {
        return;
    }
    let Some(in_scene) = world.get::<InScene>(target).copied() else {
        return;
    };

    let applier = match apply_entity_id {
        0 => in_scene.id,
        raw => EntityId::from_raw(raw),
    };
    if shock {
        world.entity_mut(target).insert(ShockSource(applier));
        return;
    }

    let source = entity_by_id(world, in_scene.scene, applier);
    let Some(uid) = source.and_then(|source| original_player(world, source)) else {
        return;
    };
    let watched = WatchedReaction {
        uid,
        target,
        reaction: ReactionType::FREEZE,
        drop_hp: 0.0,
        is_die: false,
        site: ReactionSite::Modifier,
    };
    emit(world, watched);
}

#[cfg(test)]
mod tests {
    use open_shen_types::{EntityId, Vec3};
    use open_shen_world_combat::{ReactionSite, ReactionType, ShockSource, WatchedReaction};

    use super::*;
    use crate::testing::{Harness, OWNER};

    struct Level {
        harness: Harness,
        scene: Entity,
        avatar: Entity,
        monster: Entity,
    }

    impl Level {
        fn new() -> Self {
            let mut harness = Harness::new();
            let scene = harness.big_world();
            let avatar = harness.enter(OWNER, scene, Vec3::ZERO);
            let monster = harness.monster(scene, OWNER);
            Self {
                harness,
                scene,
                avatar,
                monster,
            }
        }

        fn record(&mut self, caster: Entity, ability: &str, modifier: &str) {
            let applier = self.harness.entity_id(self.avatar);
            let ability = AbilityHash::of(ability);
            let world = &mut self.harness.world;
            record(
                world,
                self.monster,
                Some(caster),
                ability,
                modifier,
                applier,
            );
            self.harness.settle();
        }

        fn shock_source(&self) -> Option<ShockSource> {
            self.harness.world.get::<ShockSource>(self.monster).copied()
        }
    }

    #[test]
    fn a_scene_s_shock_modifier_keeps_its_applier_on_the_target() {
        let mut level = Level::new();

        level.record(
            level.scene,
            "ElementAbility_Electric",
            "Shock_Alter_Modifier",
        );

        let applier = EntityId::from_raw(level.harness.entity_id(level.avatar));
        assert_eq!(level.shock_source(), Some(ShockSource(applier)));
    }

    #[test]
    fn a_scene_s_freeze_modifier_counts_a_freeze_for_its_applier_s_player() {
        let mut level = Level::new();

        level.record(level.scene, "ElementAbility_Freeze", "FreezeModifier");

        let expected = WatchedReaction {
            uid: OWNER,
            target: level.monster,
            reaction: ReactionType::FREEZE,
            drop_hp: 0.0,
            is_die: false,
            site: ReactionSite::Modifier,
        };
        assert_eq!(level.harness.events::<WatchedReaction>(), [expected]);
    }

    #[test]
    fn another_caster_modifier_or_the_conduct_branch_records_nothing() {
        let mut level = Level::new();
        let avatar = level.avatar;

        level.record(avatar, "ElementAbility_Electric", "Shock_Modifier");
        level.record(avatar, "ElementAbility_Freeze", "FreezeModifier");
        level.record(level.scene, "ElementAbility_Electric", "ConductShock");
        level.record(level.scene, "ElementAbility_Freeze", "Shock_Modifier");

        assert_eq!(level.shock_source(), None);
        assert!(level.harness.events::<WatchedReaction>().is_empty());
    }
}
