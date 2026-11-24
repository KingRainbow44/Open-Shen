//! Official `tryTriggerElementReactionByHurt`: reactions in server hits, for the watchers.

use open_shen_ecs::prelude::*;
use open_shen_types::{EntityCategory, EntityId, Uid};
use open_shen_world_scene::entity::EntityKind;
use open_shen_world_scene::ids::{InScene, entity_by_id};

use crate::element::ReactionType;
use crate::hit::AcceptedHit;
use crate::hp::HpOutcome;
use crate::kill::original_player;

/// Official `last_shock_modifier_ori_src_entity_id_`; world-ability writes it.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShockSource(pub EntityId);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReactionSite {
    /// A hit on a monster; the seam still drops one on an animal.
    Hit,
    /// A freeze modifier, on any creature.
    Modifier,
}

/// Official `PlayerWatcherComp::triggerElementReaction`, for the player `uid`.
#[derive(Clone, Debug, PartialEq)]
pub struct WatchedReaction {
    pub uid: Uid,
    pub target: Entity,
    pub reaction: ReactionType,
    pub drop_hp: f32,
    pub is_die: bool,
    pub site: ReactionSite,
}

impl Event for WatchedReaction {}

/// Official `tag_reaction_map`, not the data dictionary 7.2 grows.
pub fn reaction_by_attack_tag(tag: &str) -> Option<ReactionType> {
    let reaction = match tag {
        "ExplodeDamage" => ReactionType::EXPLODE,
        "StreamDamage" => ReactionType::STREAM,
        "BurningDamage" => ReactionType::BURNING,
        "BurnedDamage" => ReactionType::BURNED,
        "WetDamage" => ReactionType::WET,
        "GrassGrowingDamage" => ReactionType::OVERGROW,
        "MeltDamage" => ReactionType::MELT,
        "FreezeDamage" => ReactionType::FREEZE,
        "AntiFireDamage" => ReactionType::ANTI_FIRE,
        "RockDamage" => ReactionType::ROCK,
        "SlowDownDamage" => ReactionType::SLOW_DOWN,
        "ShockDamage" => ReactionType::SHOCK,
        "WindDamage" => ReactionType::WIND,
        "ElectricDamage" => ReactionType::ELECTRIC,
        "FireDamage" => ReactionType::FIRE,
        "SuperconductorDamage" => ReactionType::SUPERCONDUCTOR,
        "Swirl_FireDamage" | "Self_Swirl_FireDamage" => ReactionType::SWIRL_FIRE,
        "Swirl_IceDamage" | "Self_Swirl_IceDamage" => ReactionType::SWIRL_ICE,
        "Swirl_WaterDamage" | "Self_Swirl_WaterDamage" => ReactionType::SWIRL_WATER,
        "Swirl_ElectricDamage" | "Self_Swirl_ElectricDamage" => ReactionType::SWIRL_ELECTRIC,
        "OverGrow_Fire_Damage" => ReactionType::OVERGROW_MUSHROOM_FIRE,
        "OverGrow_Electric_Damage" => ReactionType::OVERGROW_MUSHROOM_ELECTRIC,
        _ => return None,
    };
    Some(reaction)
}

/// A hit's reaction and the player it counts for, found before its HP change.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct HitReaction {
    uid: Uid,
    target: Entity,
    reaction: ReactionType,
}

/// Official `tryTriggerElementReactionByHurt`'s lookups, cheapest first.
pub(crate) fn resolve(world: &World, hit: &AcceptedHit) -> Option<HitReaction> {
    let attacker = hit.attacker?;
    let amplified = matches!(
        hit.source.amplify_reaction,
        ReactionType::MELT | ReactionType::STREAM
    );
    let reaction = if amplified {
        hit.source.amplify_reaction
    } else {
        reaction_by_attack_tag(hit.source.attack_tag()?)?
    };
    let target = hit.defender;
    if world.get::<EntityKind>(target).map(|kind| kind.0) != Some(EntityCategory::Monster) {
        return None;
    }

    let source = match reaction {
        _ if amplified => attacker,
        ReactionType::OVERGROW_MUSHROOM_FIRE | ReactionType::OVERGROW_MUSHROOM_ELECTRIC => attacker,
        _ => {
            let scene = world.get::<InScene>(target)?.scene;
            let id = match reaction {
                ReactionType::SHOCK => world.get::<ShockSource>(target)?.0,
                _ => hit.source.applier?,
            };
            entity_by_id(world, scene, id)?
        }
    };
    let uid = original_player(world, source)?;

    Some(HitReaction {
        uid,
        target,
        reaction,
    })
}

/// A hit of no damage reports a drop of 0; a damaging one only the HP change it made.
pub(crate) fn report(
    world: &mut World,
    found: HitReaction,
    damage: f32,
    outcome: Option<HpOutcome>,
) {
    let (drop_hp, is_die) = match outcome {
        _ if damage <= 0.0 => (0.0, false),
        Some(HpOutcome::Changed { real_delta }) => (-real_delta, false),
        Some(HpOutcome::Killed { real_delta }) => (-real_delta, true),
        _ => return,
    };
    let watched = WatchedReaction {
        uid: found.uid,
        target: found.target,
        reaction: found.reaction,
        drop_hp,
        is_die,
        site: ReactionSite::Hit,
    };
    emit(world, watched);
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::Arc;

    use open_shen_resources::{
        ActionKind, ActionParams, ActionTarget, AttackInfo, ConfigAbility, ConfigAction,
        ConfigTypeName, LocalId, Site, Sites,
    };
    use open_shen_types::{AbilityHash, ElementType, FightProp};

    use super::*;
    use crate::hit::{HitSource, PendingHits, apply_pending_hits};
    use crate::hp::HpReason;
    use crate::props::testing::with_base;
    use crate::testing::{OWNER, Scene};

    pub(crate) const SITE: LocalId = LocalId::AbilityAction {
        config: 0,
        action: 0,
    };

    pub(crate) fn ability(tag: &str) -> Arc<ConfigAbility> {
        let action = ConfigAction {
            kind: ActionKind::TriggerAttackEvent,
            type_name: ConfigTypeName("TriggerAttackEvent".into()),
            target: ActionTarget::SelfEntity,
            predicates: Vec::new(),
            params: ActionParams::Attack(Box::new(AttackInfo {
                attack_tag: tag.to_owned(),
                ..AttackInfo::default()
            })),
        };
        Arc::new(ConfigAbility {
            name: "ElementAbility_Test".to_owned(),
            hash: AbilityHash::of("ElementAbility_Test"),
            is_dynamic: true,
            modifiers: Vec::new(),
            specials: Default::default(),
            sites: [(SITE, Site::Action(action))]
                .into_iter()
                .collect::<Sites>(),
        })
    }

    struct Fight {
        scene: Scene,
        avatar: Entity,
        monster: Entity,
    }

    impl Fight {
        fn new() -> Self {
            let mut scene = Scene::new();
            let avatar = scene.avatar(with_base(&[(FightProp::BaseHp, 100.0)]));
            let monster = scene.monster(with_base(&[(FightProp::BaseHp, 100.0)]));
            Self {
                scene,
                avatar,
                monster,
            }
        }

        fn id(&self, entity: Entity) -> EntityId {
            EntityId::from_raw(self.scene.entity_id(entity))
        }

        /// The avatar's `tag` hit on `defender`, its modifier applied by `applier`.
        fn hit(
            &self,
            defender: Entity,
            tag: &str,
            applier: Option<Entity>,
            damage: f32,
        ) -> AcceptedHit {
            AcceptedHit {
                defender,
                attacker: Some(self.avatar),
                attacker_uid: Some(OWNER),
                reason: HpReason::SubAvatar,
                damage,
                element: ElementType::Electric,
                critical: false,
                source: HitSource {
                    ability: Some(ability(tag)),
                    local_id: SITE.encode(),
                    applier: applier.map(|entity| self.id(entity)),
                    amplify_reaction: ReactionType::default(),
                },
            }
        }

        /// The avatar's `tag` hit on `defender`, unapplied, with the client's `amplify`.
        fn amplified(&self, defender: Entity, tag: &str, amplify: ReactionType) -> AcceptedHit {
            let mut hit = self.hit(defender, tag, None, 10.0);
            hit.source.amplify_reaction = amplify;
            hit
        }

        fn found(&self, hit: &AcceptedHit) -> Option<HitReaction> {
            resolve(&self.scene.world, hit)
        }

        fn watched(&mut self, hit: AcceptedHit) -> Vec<WatchedReaction> {
            self.scene.world.resource_mut::<PendingHits>().0.push(hit);
            apply_pending_hits(&mut self.scene.world);
            self.scene.events::<WatchedReaction>()
        }
    }

    #[test]
    fn the_tag_map_is_official_s_and_nothing_more() {
        let cases = [
            ("ExplodeDamage", Some(ReactionType::EXPLODE)),
            ("SuperconductorDamage", Some(ReactionType::SUPERCONDUCTOR)),
            ("ShockDamage", Some(ReactionType::SHOCK)),
            ("FreezeDamage", Some(ReactionType::FREEZE)),
            ("Swirl_FireDamage", Some(ReactionType::SWIRL_FIRE)),
            ("Self_Swirl_IceDamage", Some(ReactionType::SWIRL_ICE)),
            (
                "OverGrow_Fire_Damage",
                Some(ReactionType::OVERGROW_MUSHROOM_FIRE),
            ),
            (
                "OverGrow_Electric_Damage",
                Some(ReactionType::OVERGROW_MUSHROOM_ELECTRIC),
            ),
            ("FrozenBrokenDamage", None),
            ("MoonShockDamage", None),
            ("", None),
        ];

        for (tag, reaction) in cases {
            assert_eq!(reaction_by_attack_tag(tag), reaction, "{tag}");
        }
    }

    #[test]
    fn a_reaction_hit_counts_for_its_modifier_s_applier() {
        let fight = Fight::new();
        let hit = fight.hit(fight.monster, "ExplodeDamage", Some(fight.avatar), 10.0);

        let found = fight.found(&hit);

        let expected = HitReaction {
            uid: OWNER,
            target: fight.monster,
            reaction: ReactionType::EXPLODE,
        };
        assert_eq!(found, Some(expected));
    }

    #[test]
    fn a_shock_takes_the_target_s_shock_source_and_an_overgrow_mushroom_the_attacker() {
        let mut fight = Fight::new();
        let shock = fight.hit(fight.monster, "ShockDamage", None, 10.0);
        let mushroom = fight.hit(fight.monster, "OverGrow_Fire_Damage", None, 10.0);

        let unsourced = fight.found(&shock);
        let source = ShockSource(fight.id(fight.avatar));
        fight.scene.world.entity_mut(fight.monster).insert(source);
        let sourced = fight.found(&shock);

        assert_eq!(unsourced, None);
        assert_eq!(
            sourced.map(|found| found.reaction),
            Some(ReactionType::SHOCK)
        );
        let found = fight.found(&mushroom).map(|found| found.uid);
        assert_eq!(found, Some(OWNER));
    }

    #[test]
    fn a_hit_on_an_avatar_with_an_unknown_tag_or_no_applier_counts_nothing() {
        let fight = Fight::new();
        let on_avatar = fight.hit(fight.avatar, "ExplodeDamage", Some(fight.avatar), 10.0);
        let unknown = fight.hit(fight.monster, "Normal", Some(fight.avatar), 10.0);
        let unapplied = fight.hit(fight.monster, "ExplodeDamage", None, 10.0);
        let no_ability = AcceptedHit {
            source: HitSource::default(),
            ..fight.hit(fight.monster, "ExplodeDamage", Some(fight.avatar), 10.0)
        };

        for hit in [on_avatar, unknown, unapplied, no_ability] {
            assert_eq!(fight.found(&hit), None, "{hit:?}");
        }
    }

    #[test]
    fn a_melt_or_vaporize_counts_for_the_attacker_s_player_over_the_attack_tag() {
        let fight = Fight::new();

        for amplify in [ReactionType::MELT, ReactionType::STREAM] {
            let untagged = fight.amplified(fight.monster, "Normal", amplify);
            let tagged = fight.amplified(fight.monster, "ExplodeDamage", amplify);

            let expected = HitReaction {
                uid: OWNER,
                target: fight.monster,
                reaction: amplify,
            };
            assert_eq!(fight.found(&untagged), Some(expected), "{amplify:?}");
            assert_eq!(fight.found(&tagged), Some(expected), "{amplify:?}");
        }
    }

    #[test]
    fn another_amplify_leaves_the_hit_to_its_attack_tag() {
        const OVERDOSE_ELECTRIC: ReactionType = ReactionType(34);
        let fight = Fight::new();
        let mut tagged = fight.amplified(fight.monster, "ExplodeDamage", OVERDOSE_ELECTRIC);
        tagged.source.applier = Some(fight.id(fight.avatar));
        let untagged = fight.amplified(fight.monster, "Normal", OVERDOSE_ELECTRIC);

        let found = fight.found(&tagged).map(|found| found.reaction);

        assert_eq!(found, Some(ReactionType::EXPLODE));
        assert_eq!(fight.found(&untagged), None);
    }

    #[test]
    fn a_melt_on_an_avatar_or_without_an_attacker_counts_nothing() {
        let fight = Fight::new();
        let on_avatar = fight.amplified(fight.avatar, "Normal", ReactionType::MELT);
        let unattributed = AcceptedHit {
            attacker: None,
            ..fight.amplified(fight.monster, "Normal", ReactionType::MELT)
        };

        assert_eq!(fight.found(&on_avatar), None);
        assert_eq!(fight.found(&unattributed), None);
    }

    #[test]
    fn a_killing_reaction_hit_reports_its_real_loss_and_the_death() {
        let mut fight = Fight::new();
        let hit = fight.hit(
            fight.monster,
            "SuperconductorDamage",
            Some(fight.avatar),
            250.0,
        );

        let watched = fight.watched(hit);

        let expected = WatchedReaction {
            uid: OWNER,
            target: fight.monster,
            reaction: ReactionType::SUPERCONDUCTOR,
            drop_hp: 100.0,
            is_die: true,
            site: ReactionSite::Hit,
        };
        assert_eq!(watched, [expected]);
    }

    #[test]
    fn a_reaction_hit_of_no_damage_reports_no_loss() {
        let mut fight = Fight::new();
        let hit = fight.hit(fight.monster, "FreezeDamage", Some(fight.avatar), 0.0);

        let watched = fight.watched(hit);

        assert_eq!(watched.len(), 1);
        assert_eq!((watched[0].drop_hp, watched[0].is_die), (0.0, false));
    }
}
