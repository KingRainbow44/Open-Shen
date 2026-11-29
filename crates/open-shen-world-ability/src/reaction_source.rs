//! Official `recordElementReactionModifierSource`: whose reaction a level modifier carries.

use open_shen_ecs::prelude::*;
use open_shen_resources::AbilityState;
use open_shen_types::{AbilityHash, EntityId};
use open_shen_world_combat::{
    ReactionSite, ReactionType, ShockSource, WatchedReaction, original_player,
};
use open_shen_world_scene::ids::{InScene, entity_by_id};
use open_shen_world_scene::scene::SceneRoot;

use crate::state::first_source;

const ELECTRIC: AbilityHash = AbilityHash::of("ElementAbility_Electric");
const FREEZE: AbilityHash = AbilityHash::of("ElementAbility_Freeze");
const SHOCK_MODIFIERS: [&str; 2] = ["Shock_Modifier", "Shock_Alter_Modifier"];
const CONDUCT_SHOCK_MODIFIERS: [&str; 2] = ["ConductShock", "ConductShock_Alter"];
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
    let conduct = ability == ELECTRIC && CONDUCT_SHOCK_MODIFIERS.contains(&modifier);
    let freeze = ability == FREEZE && FREEZE_MODIFIERS.contains(&modifier);
    if !(shock || conduct || freeze)
        || caster.is_none_or(|caster| world.get::<SceneRoot>(caster).is_none())
    {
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
    if conduct {
        let source = entity_by_id(world, in_scene.scene, applier)
            .and_then(|applier| first_source(world, applier, AbilityState::ElementShock))
            .and_then(|source| world.get::<InScene>(source).map(|in_scene| in_scene.id));
        if let Some(source) = source {
            world.entity_mut(target).insert(ShockSource(source));
        }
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
    fn a_mist_trial_counts_a_reported_freeze_and_not_the_modifier_s_own() {
        let mut level = Level::new();
        let stats = open_shen_world_combat::MistTrialStats::default();
        level.harness.world.entity_mut(level.scene).insert(stats);
        let report = open_shen_world_combat::ReactionReport {
            target: level.monster,
            trigger: EntityId::from_raw(level.harness.entity_id(level.avatar)),
            reaction: ReactionType::FREEZE,
        };

        level.record(level.scene, "ElementAbility_Freeze", "FreezeModifier");
        open_shen_world_combat::record_reaction(&mut level.harness.world, report);
        level.harness.settle();

        let world = &level.harness.world;
        let stats = world.get::<open_shen_world_combat::MistTrialStats>(level.scene);
        let counts = stats.map(|stats| stats.reaction_counts.clone());
        assert_eq!(counts, Some([(ReactionType::FREEZE.0, 1)].into()));
    }

    #[test]
    fn another_caster_modifier_or_a_conduct_without_a_first_shock_records_nothing() {
        let mut level = Level::new();
        let avatar = level.avatar;

        level.record(avatar, "ElementAbility_Electric", "Shock_Modifier");
        level.record(avatar, "ElementAbility_Freeze", "FreezeModifier");
        level.record(level.scene, "ElementAbility_Electric", "ConductShock");
        level.record(level.scene, "ElementAbility_Freeze", "Shock_Modifier");

        assert_eq!(level.shock_source(), None);
        assert!(level.harness.events::<WatchedReaction>().is_empty());
    }

    #[test]
    fn a_conduct_shock_takes_the_shock_source_of_its_applier_s_first_shock() {
        let mut level = Level::new();
        let conductor = level.harness.monster(level.scene, OWNER);
        let shocker = level.harness.entity_id(level.avatar);
        let shock = crate::modifier::AppliedModifier {
            state: Some(open_shen_resources::AbilityState::ElementShock),
            apply_entity_id: shocker,
            ..crate::testing::modifier(conductor, crate::ids::InstancedAbilityId(1), 1)
        };
        crate::modifier::apply_modifier(&mut level.harness.world, conductor, shock).unwrap();

        let conductor_id = level.harness.entity_id(conductor);
        let world = &mut level.harness.world;
        let ability = AbilityHash::of("ElementAbility_Electric");
        record(
            world,
            level.monster,
            Some(level.scene),
            ability,
            "ConductShock_Alter",
            conductor_id,
        );

        let expected = ShockSource(EntityId::from_raw(shocker));
        assert_eq!(level.shock_source(), Some(expected));
    }
}
