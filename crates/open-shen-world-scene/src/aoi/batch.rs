use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    MotionState, SceneEntityAppearNotify, SceneEntityDisappearNotify, SceneEntityMoveNotify,
    ScenePlayerBackgroundAvatarRefreshNotify, VisionType,
};
use open_shen_types::{EntityCategory, EntityId, Uid};

use crate::aoi::system::AoiStats;
use crate::entity::{EntityKind, Motion, PlayerOwned, VisionContext};
use crate::ids::InScene;
use crate::info::build_entity_info;

/// Called with the entities that entered or left a player's view, after the notify is pushed.
pub type ViewChangeFn = fn(&mut World, Uid, &[Entity]);

/// Run in registration order after every appear and disappear push, tick, spawn and despawn alike.
#[derive(Resource, Default)]
pub struct ViewHooks {
    pub entered: Vec<ViewChangeFn>,
    pub exited: Vec<ViewChangeFn>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct AppearFacts {
    pub entity: Entity,
    pub category: EntityCategory,
    pub owner: Option<Uid>,
    pub moving: bool,
    /// The owner's other avatars on the field, for an avatar.
    pub field_mates: Vec<Entity>,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct AppearExtras {
    pub background: Vec<Entity>,
    pub last_motion: Vec<Entity>,
}

/// What follows one appear notify to `to` (official `Scene::sendNotifyEntityAppear`).
pub(crate) fn appear_extras(to: Uid, entities: &[AppearFacts], vision: VisionType) -> AppearExtras {
    let mut extras = AppearExtras::default();
    let foreign = |facts: &AppearFacts| facts.owner != Some(to);
    for facts in entities {
        if vision == VisionType::MEET && facts.category == EntityCategory::Avatar && foreign(facts)
        {
            extras.background.extend(facts.field_mates.iter().copied());
        }
    }
    for facts in entities {
        let moves = matches!(
            facts.category,
            EntityCategory::Avatar | EntityCategory::Monster
        );
        if moves && facts.moving && foreign(facts) {
            extras.last_motion.push(facts.entity);
        }
    }
    extras
}

/// One appear notify with every entity, then the background avatars and the last motions.
pub(crate) fn push_appear(world: &mut World, to: Uid, entities: &[Entity], vision: VisionContext) {
    if entities.is_empty() {
        return;
    }
    world.resource_mut::<AoiStats>().appears += entities.len() as u64;
    if vision.kind != VisionType::REPLACE_NO_NOTIFY {
        let notify = SceneEntityAppearNotify {
            entity_list: entities
                .iter()
                .map(|entity| build_entity_info(world, *entity))
                .collect(),
            appear_type: vision.kind,
            param: vision.param,
            ..SceneEntityAppearNotify::default()
        };
        send(world, Recipient::Player(to), notify);
        let facts: Vec<AppearFacts> = entities
            .iter()
            .filter_map(|entity| appear_facts(world, *entity))
            .collect();
        let extras = appear_extras(to, &facts, vision.kind);
        if !extras.background.is_empty() {
            let notify = ScenePlayerBackgroundAvatarRefreshNotify {
                entity_list: extras
                    .background
                    .iter()
                    .map(|entity| build_entity_info(world, *entity))
                    .collect(),
                appear_type: vision.kind,
                param: vision.param,
                ..ScenePlayerBackgroundAvatarRefreshNotify::default()
            };
            send(world, Recipient::Player(to), notify);
        }
        for entity in extras.last_motion {
            let info = build_entity_info(world, entity);
            let motion = world.get::<Motion>(entity).copied().unwrap_or_default();
            let notify = SceneEntityMoveNotify {
                entity_id: info.entity_id,
                motion_info: info.motion_info,
                scene_time: motion.last_scene_time_ms,
                reliable_seq: motion.last_reliable_seq,
                ..SceneEntityMoveNotify::default()
            };
            send(world, Recipient::Player(to), notify);
        }
    }
    let hooks = world.resource::<ViewHooks>().entered.clone();
    for hook in hooks {
        hook(world, to, entities);
    }
}

pub(crate) fn push_disappear(
    world: &mut World,
    to: Uid,
    gone: &[(Entity, EntityId)],
    vision: VisionContext,
) {
    if gone.is_empty() {
        return;
    }

    world.resource_mut::<AoiStats>().disappears += gone.len() as u64;

    if vision.kind != VisionType::REPLACE_NO_NOTIFY {
        let notify = SceneEntityDisappearNotify {
            entity_list: gone.iter().map(|(_, id)| id.raw()).collect(),
            disappear_type: vision.kind,
            param: vision.param,
            ..SceneEntityDisappearNotify::default()
        };
        send(world, Recipient::Player(to), notify);
    }

    let entities: Vec<Entity> = gone.iter().map(|(entity, _)| *entity).collect();
    let hooks = world.resource::<ViewHooks>().exited.clone();
    for hook in hooks {
        hook(world, to, &entities);
    }
}

/// An avatar's field mates are its owner's other avatars in the same scene.
fn appear_facts(world: &World, entity: Entity) -> Option<AppearFacts> {
    let category = world.get::<EntityKind>(entity)?.0;
    let avatar_owner = owner_of(world, entity).filter(|_| world.get::<Avatar>(entity).is_some());
    let owner = match avatar_owner {
        Some((_, uid)) => Some(uid),
        None => world.get::<PlayerOwned>(entity).map(|owned| owned.0),
    };
    let moving = world
        .get::<Motion>(entity)
        .is_some_and(|motion| motion.state != MotionState::NONE);
    let scene = world.get::<InScene>(entity).map(|in_scene| in_scene.scene);
    let field_mates = avatar_owner
        .and_then(|(player, _)| world.get::<ActiveTeam>(player))
        .map(|team| {
            team.avatars
                .iter()
                .copied()
                .filter(|mate| *mate != entity)
                .filter(|mate| world.get::<InScene>(*mate).map(|at| at.scene) == scene)
                .collect()
        })
        .unwrap_or_default();
    Some(AppearFacts {
        entity,
        category,
        owner,
        moving,
        field_mates,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entities(count: usize) -> Vec<Entity> {
        let mut world = World::new();
        (0..count).map(|_| world.spawn_empty().id()).collect()
    }

    fn facts(entity: Entity, category: EntityCategory, owner: Option<u32>) -> AppearFacts {
        AppearFacts {
            entity,
            category,
            owner: owner.map(Uid),
            moving: false,
            field_mates: Vec::new(),
        }
    }

    #[test]
    fn appear_extras_lists_another_players_field_mates_on_meet_only() {
        let [own, own_mate, guest, guest_mate, guest_mate2] = entities(5)[..] else {
            unreachable!()
        };
        let appearing = [
            AppearFacts {
                field_mates: vec![own_mate],
                ..facts(own, EntityCategory::Avatar, Some(1))
            },
            AppearFacts {
                field_mates: vec![guest_mate, guest_mate2],
                ..facts(guest, EntityCategory::Avatar, Some(2))
            },
        ];
        let meet = appear_extras(Uid(1), &appearing, VisionType::MEET);
        assert_eq!(meet.background, [guest_mate, guest_mate2]);
        let born = appear_extras(Uid(1), &appearing, VisionType::BORN);
        assert!(born.background.is_empty());
    }

    #[test]
    fn appear_extras_leaves_still_entities_and_own_avatars_out_of_last_motion() {
        let [own, walker, still, gadget] = entities(4)[..] else {
            unreachable!()
        };
        let appearing = [
            AppearFacts {
                moving: true,
                ..facts(own, EntityCategory::Avatar, Some(1))
            },
            AppearFacts {
                moving: true,
                ..facts(walker, EntityCategory::Monster, None)
            },
            facts(still, EntityCategory::Monster, None),
            AppearFacts {
                moving: true,
                ..facts(gadget, EntityCategory::Gadget, None)
            },
        ];
        let extras = appear_extras(Uid(1), &appearing, VisionType::MEET);
        assert_eq!(extras.last_motion, [walker]);
        let to_guest = appear_extras(Uid(2), &appearing, VisionType::MEET);
        assert_eq!(to_guest.last_motion, [own, walker]);
    }
}
