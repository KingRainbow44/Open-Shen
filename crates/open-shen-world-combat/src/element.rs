//! Elements held by creatures and the reactions the clients report.

use open_shen_ecs::prelude::*;
use open_shen_types::{ElementType, EntityCategory, EntityId, Uid};
use open_shen_world_scene::entity::EntityKind;
use open_shen_world_scene::ids::{InScene, entity_by_id};
use tracing::debug;

use crate::kill::{original_player, top_owner};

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

/// The client's `ElementReactionType` code; 0 is none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReactionType(pub u32);

/// The 3.4 codes official's attack tag map names; the 7.2 achievement rows use the same.
impl ReactionType {
    pub const EXPLODE: Self = Self(1);
    pub const STREAM: Self = Self(2);
    pub const BURNING: Self = Self(3);
    pub const BURNED: Self = Self(4);
    pub const WET: Self = Self(5);
    pub const OVERGROW: Self = Self(6);
    pub const MELT: Self = Self(7);
    pub const FREEZE: Self = Self(8);
    pub const ANTI_FIRE: Self = Self(9);
    pub const ROCK: Self = Self(10);
    pub const SLOW_DOWN: Self = Self(11);
    pub const SHOCK: Self = Self(12);
    pub const WIND: Self = Self(13);
    pub const ELECTRIC: Self = Self(14);
    pub const FIRE: Self = Self(15);
    pub const SUPERCONDUCTOR: Self = Self(16);
    pub const SWIRL_FIRE: Self = Self(17);
    pub const SWIRL_WATER: Self = Self(18);
    pub const SWIRL_ELECTRIC: Self = Self(19);
    pub const SWIRL_ICE: Self = Self(20);
    pub const CRYSTALLIZE_FIRE: Self = Self(27);
    pub const CRYSTALLIZE_WATER: Self = Self(28);
    pub const CRYSTALLIZE_ELECTRIC: Self = Self(29);
    pub const CRYSTALLIZE_ICE: Self = Self(30);
    pub const FROZEN_BROKEN: Self = Self(31);
    pub const OVERDOSE: Self = Self(33);
    pub const OVERDOSE_ELECTRIC: Self = Self(34);
    pub const OVERDOSE_GRASS: Self = Self(35);
    pub const OVERGROW_MUSHROOM_FIRE: Self = Self(36);
    pub const OVERGROW_MUSHROOM_ELECTRIC: Self = Self(37);
    // 7.2 only, as 7.1 numbers them: the client's bonus switch keeps 7.1's gaps at 43 and 46.
    pub const MOON_SHOCK: Self = Self(40);
    pub const MOON_OVERGROW: Self = Self(41);
    pub const MOON_CRYSTALLIZE_WATER: Self = Self(42);
    pub const STAR_SUPERCONDUCTOR_ELECTRIC: Self = Self(44);
    pub const STAR_SUPERCONDUCTOR_ICE: Self = Self(45);
    pub const STAR_SWIRL_ICE: Self = Self(47);
    pub const STAR_SWIRL_WIND: Self = Self(48);
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReactionReport {
    pub target: Entity,
    pub trigger: EntityId,
    pub reaction: ReactionType,
}

/// A client-reported reaction on a monster, counted by the scene's mist trial stats.
#[derive(Clone, Debug, PartialEq)]
pub struct ElementReactionTriggered {
    pub target: Entity,
    pub source: Entity,
    pub reaction: ReactionType,
    pub source_uid: Option<Uid>,
    /// The trigger's top owner, or the trigger itself, was an avatar when the client reported it.
    pub by_avatar: bool,
}

impl Event for ElementReactionTriggered {}

/// Official `metaHandleUpdateElementReaction` past its decode: a monster's reaction only.
pub fn record_reaction(world: &mut World, report: ReactionReport) {
    // Only 7.2 maps `element_reaction_type`; the older clients' reactions arrive as 0.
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

    let top = top_owner(world, source).unwrap_or(source);
    let triggered = ElementReactionTriggered {
        target,
        source,
        reaction: report.reaction,
        source_uid: original_player(world, source),
        by_avatar: world.get::<EntityKind>(top) == Some(&EntityKind(EntityCategory::Avatar)),
    };
    emit(world, triggered);
}

#[cfg(test)]
mod tests {
    use open_shen_types::FightProp;

    use super::*;
    use crate::KillHooks;
    use crate::props::testing::with_base;
    use crate::testing::{OWNER, Scene};

    #[derive(Component)]
    struct TestOwner(Entity);

    fn hooked() -> Scene {
        let mut scene = Scene::new();
        scene.world.insert_resource(KillHooks {
            gadget_owner: Some(|world, gadget| world.get::<TestOwner>(gadget).map(|owner| owner.0)),
            ..KillHooks::default()
        });
        scene
    }

    fn owned_gadget(scene: &mut Scene, owner: Entity) -> Entity {
        let gadget = scene.gadget();
        scene.world.entity_mut(gadget).insert(TestOwner(owner));
        gadget
    }

    fn report(scene: &Scene, target: Entity, trigger: Entity) -> ReactionReport {
        ReactionReport {
            target,
            trigger: EntityId::from_raw(scene.entity_id(trigger)),
            reaction: ReactionType::MELT,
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
            reaction: ReactionType::MELT,
            source_uid: Some(OWNER),
            by_avatar: true,
        };
        assert_eq!(scene.events::<ElementReactionTriggered>(), [triggered]);
    }

    #[test]
    fn a_gadget_trigger_is_an_avatar_s_when_its_top_owner_is_one() {
        let mut scene = hooked();
        let avatar = scene.avatar(with_base(&[(FightProp::BaseHp, 100.0)]));
        let monster = scene.monster(with_base(&[(FightProp::BaseHp, 100.0)]));
        let field = owned_gadget(&mut scene, avatar);
        let bullet = owned_gadget(&mut scene, field);
        let arrow = owned_gadget(&mut scene, monster);

        for trigger in [bullet, arrow, monster] {
            let report = report(&scene, monster, trigger);
            record_reaction(&mut scene.world, report);
        }

        let by_avatar = scene.events::<ElementReactionTriggered>();
        let by_avatar: Vec<_> = by_avatar.iter().map(|event| event.by_avatar).collect();
        assert_eq!(by_avatar, [true, false, false]);
    }

    #[test]
    fn an_avatar_past_ten_gadget_owners_is_not_the_trigger_s_top_owner() {
        let mut scene = hooked();
        let avatar = scene.avatar(with_base(&[(FightProp::BaseHp, 100.0)]));
        let monster = scene.monster(with_base(&[(FightProp::BaseHp, 100.0)]));
        let mut chain = vec![avatar];
        for _ in 0..11 {
            let owner = *chain.last().unwrap();
            chain.push(owned_gadget(&mut scene, owner));
        }

        for trigger in [chain[10], chain[11]] {
            let report = report(&scene, monster, trigger);
            record_reaction(&mut scene.world, report);
        }

        let by_avatar = scene.events::<ElementReactionTriggered>();
        let by_avatar: Vec<_> = by_avatar.iter().map(|event| event.by_avatar).collect();
        assert_eq!(by_avatar, [true, false]);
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
