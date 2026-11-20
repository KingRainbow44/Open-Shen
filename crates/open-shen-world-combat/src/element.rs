//! Elements held by creatures and the reactions the clients report.

use open_shen_ecs::prelude::*;
use open_shen_types::{ElementType, EntityCategory, EntityId, Uid};
use open_shen_world_scene::entity::EntityKind;
use open_shen_world_scene::ids::{InScene, entity_by_id};
use tracing::debug;

use crate::kill::original_player;

/// The elements on a creature, one per applied modifier that names one; world-ability writes it.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct ElementAura(Vec<AuraEntry>);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AuraEntry {
    pub element: ElementType,
    pub durability: f32,
    /// The raw instanced modifier id, unique on its creature.
    pub modifier: u32,
}

impl ElementAura {
    pub fn has(&self, element: ElementType) -> bool {
        self.0.iter().any(|entry| entry.element == element)
    }

    pub fn attach(&mut self, element: ElementType, durability: f32, modifier: u32) {
        self.detach(modifier);
        self.0.push(AuraEntry {
            element,
            durability,
            modifier,
        });
    }

    pub fn set_durability(&mut self, modifier: u32, remaining: f32) {
        for entry in self.0.iter_mut().filter(|entry| entry.modifier == modifier) {
            entry.durability = remaining;
        }
    }

    pub fn detach(&mut self, modifier: u32) {
        self.0.retain(|entry| entry.modifier != modifier);
    }
}

/// The client's `ElementReactionType` code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReactionType(pub u32);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReactionReport {
    pub target: Entity,
    pub trigger: EntityId,
    pub reaction: ReactionType,
}

/// A reaction on a monster, for its group's challenge and the watchers.
#[derive(Clone, Debug, PartialEq)]
pub struct ElementReactionTriggered {
    pub target: Entity,
    pub source: Entity,
    pub reaction: ReactionType,
    pub source_uid: Option<Uid>,
}

impl Event for ElementReactionTriggered {}

/// Official `metaHandleUpdateElementReaction` past its decode: a monster's reaction only.
pub fn record_reaction(world: &mut World, report: ReactionReport) {
    // No client version names `element_reaction_type`, so an unmapped one arrives as 0.
    if report.reaction.0 == 0 {
        return;
    }

    let target = report.target;
    if world.get::<EntityKind>(target).map(|kind| kind.0) != Some(EntityCategory::Monster) {
        return;
    }
    let Some(scene) = world.get::<InScene>(target).map(|in_scene| in_scene.scene) else {
        return;
    };
    let Some(source) = entity_by_id(world, scene, report.trigger) else {
        debug!(
            "reaction on {target} names {:?}, not in its scene",
            report.trigger
        );
        return;
    };

    let triggered = ElementReactionTriggered {
        target,
        source,
        reaction: report.reaction,
        source_uid: original_player(world, source),
    };
    emit(world, triggered);
}

#[cfg(test)]
mod tests {
    use open_shen_types::FightProp;

    use super::*;
    use crate::props::testing::with_base;
    use crate::testing::{OWNER, Scene};

    const MELT: ReactionType = ReactionType(3);

    fn report(scene: &Scene, target: Entity, trigger: Entity) -> ReactionReport {
        ReactionReport {
            target,
            trigger: EntityId::from_raw(scene.entity_id(trigger)),
            reaction: MELT,
        }
    }

    #[test]
    fn attach_then_detach_by_modifier_leaves_no_element() {
        let mut aura = ElementAura::default();

        aura.attach(ElementType::Fire, 25.0, 7);
        aura.attach(ElementType::Water, 10.0, 8);
        aura.set_durability(7, 12.5);

        assert!(aura.has(ElementType::Fire) && aura.has(ElementType::Water));
        assert_eq!(aura.0[0].durability, 12.5);
        aura.detach(7);
        aura.detach(8);
        assert_eq!(aura, ElementAura::default());
    }

    #[test]
    fn a_reaction_on_a_monster_names_its_trigger() {
        let mut scene = Scene::new();
        let avatar = scene.avatar(with_base(&[(FightProp::BaseHp, 100.0)]));
        let monster = scene.monster(with_base(&[(FightProp::BaseHp, 100.0)]));
        let report = report(&scene, monster, avatar);

        record_reaction(&mut scene.world, report);

        let triggered = ElementReactionTriggered {
            target: monster,
            source: avatar,
            reaction: MELT,
            source_uid: Some(OWNER),
        };
        assert_eq!(scene.events::<ElementReactionTriggered>(), [triggered]);
    }

    #[test]
    fn a_reaction_with_an_unknown_trigger_or_an_out_of_scene_target_is_ignored() {
        let mut scene = Scene::new();
        let avatar = scene.avatar(with_base(&[(FightProp::BaseHp, 100.0)]));
        let monster = scene.monster(with_base(&[(FightProp::BaseHp, 100.0)]));
        let outside = scene.monster(with_base(&[(FightProp::BaseHp, 100.0)]));
        let unknown = ReactionReport {
            trigger: EntityId::from_raw(0x1000_0999),
            ..report(&scene, monster, avatar)
        };
        let out_of_scene = report(&scene, outside, avatar);
        scene.world.entity_mut(outside).remove::<InScene>();

        record_reaction(&mut scene.world, unknown);
        record_reaction(&mut scene.world, out_of_scene);

        assert!(scene.events::<ElementReactionTriggered>().is_empty());
    }

    #[test]
    fn a_reaction_on_an_avatar_or_of_type_zero_is_ignored() {
        let mut scene = Scene::new();
        let avatar = scene.avatar(with_base(&[(FightProp::BaseHp, 100.0)]));
        let monster = scene.monster(with_base(&[(FightProp::BaseHp, 100.0)]));
        let on_avatar = report(&scene, avatar, monster);
        let unnamed = ReactionReport {
            reaction: ReactionType(0),
            ..report(&scene, monster, avatar)
        };

        record_reaction(&mut scene.world, on_avatar);
        record_reaction(&mut scene.world, unnamed);

        assert!(scene.events::<ElementReactionTriggered>().is_empty());
    }
}
