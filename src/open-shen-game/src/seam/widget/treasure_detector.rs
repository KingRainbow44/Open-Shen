//! The treasure map detector's play team entity, which a find spawns and a timer ends.

use std::collections::BTreeMap;
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_feature_widget::WidgetSlotsChanged;
use open_shen_feature_widget::slot::WidgetSlots;
use open_shen_types::{GadgetId, ItemId};
use open_shen_world_ability::init_play_team_abilities;
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::ids::InScene;
use open_shen_world_scene::team::entities::{
    delete_play_team_entity, spawn_play_team_entity, sync_play_team_entities,
};
use tracing::debug;

/// Official `treasure_detector_entity_wtr_` and `treasure_detector_timer_`, one per detector.
#[derive(Component, Debug, Default)]
struct DetectorEntities(BTreeMap<ItemId, Placed>);

#[derive(Clone, Copy, Debug)]
struct Placed {
    entity: Entity,
    timer: Option<TimerId>,
}

/// Official `addPlayTeamEntity` and `notifyPlayTeamEntity` in the player's scene, then the timer.
pub(super) fn place(
    world: &mut World,
    player: Entity,
    material: ItemId,
    gadget: GadgetId,
    lasting: Duration,
) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };
    let Some(scene) = world.get::<ScenePresence>(player).map(|at| at.scene) else {
        return;
    };

    let entity = match spawn_play_team_entity(world, scene, uid, gadget) {
        Ok(entity) => entity,
        Err(error) => return debug!("treasure detector {material}: no entity for {uid}: {error}"),
    };
    init_play_team_abilities(world, entity, gadget);
    sync_play_team_entities(world, scene, &[entity]);

    let spec = TimerSpec {
        clock: Clock::Wall,
        delay: lasting,
        repeat: Repeat::Once,
        owner: player,
        callback: expired,
        payload: material.0.into(),
    };
    let timer = schedule(world, spec).ok();

    let mut held = world.entity_mut(player);
    let mut held = held.entry::<DetectorEntities>().or_default().into_mut();
    held.0.insert(material, Placed { entity, timer });
}

/// Official `killTreasureDetectorEntity`: the entity leaves its own scene and its timer stops.
pub(super) fn kill(world: &mut World, player: Entity, material: ItemId) {
    let held = world.get_mut::<DetectorEntities>(player);
    if let Some(placed) = held.and_then(|mut held| held.0.remove(&material)) {
        end(world, placed);
    }
}

/// Official `onClearActionPanel`: a detector off the quick-use slot loses its entity.
pub(super) fn slots_changed(world: &mut World, event: &WidgetSlotsChanged) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    let slotted = world
        .get::<WidgetSlots>(player)
        .and_then(|slots| slots.quick_use);
    let Some(held) = world.get::<DetectorEntities>(player) else {
        return;
    };

    let cleared: Vec<ItemId> = held
        .0
        .keys()
        .copied()
        .filter(|&material| Some(material) != slotted)
        .collect();
    for material in cleared {
        kill(world, player, material);
    }
}

/// Official `onLogout`, on any leave since the entity's scene is in the leaver's own world.
pub(super) fn leaving(world: &mut World, player: Entity) {
    let Some(held) = world.entity_mut(player).take::<DetectorEntities>() else {
        return;
    };
    for placed in held.0.into_values() {
        end(world, placed);
    }
}

fn expired(world: &mut World, fired: Fired) {
    kill(world, fired.owner, ItemId(fired.payload as u32));
}

fn end(world: &mut World, placed: Placed) {
    if let Some(timer) = placed.timer {
        cancel(world, timer);
    }
    if let Some(scene) = world.get::<InScene>(placed.entity).map(|at| at.scene) {
        delete_play_team_entity(world, scene, placed.entity);
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::Packet;
    use open_shen_world_scene::kind::SceneKind;
    use open_shen_world_scene::team::entities::PlayTeamEntity;

    use super::*;
    use crate::coop::testing::{self, HOST, NOW};

    const DETECTOR: ItemId = ItemId(220013);
    const OTHER_DETECTOR: ItemId = ItemId(220037);
    const GADGET: GadgetId = GadgetId(70500013);
    const LASTING: Duration = Duration::from_secs(1800);

    fn host_in_the_big_world() -> (World, Entity) {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        let host = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        (world, host)
    }

    fn placed(world: &mut World, player: Entity, material: ItemId) -> Entity {
        place(world, player, material, GADGET, LASTING);
        let held = world.get::<DetectorEntities>(player).unwrap();
        held.0[&material].entity
    }

    fn alive(world: &World, entity: Entity) -> bool {
        world.get::<PlayTeamEntity>(entity).is_some()
    }

    fn at(world: &mut World, wait: Duration) {
        world
            .resource_mut::<WallClock>()
            .set(NOW.saturating_add(wait));
        fire_due(world, &mut |_| {});
    }

    /// The entity ids of each queued sync and delete notify, in order.
    fn play_team_notifies(world: &mut World) -> Vec<(&'static str, Vec<u32>)> {
        let notifies = testing::sent(world)
            .into_iter()
            .filter_map(|(_, packet)| match packet {
                Packet::SyncScenePlayTeamEntityNotify(sync) => {
                    let ids = sync.entity_info_list.iter().map(|info| info.entity_id);
                    Some(("sync", ids.collect()))
                }
                Packet::DelScenePlayTeamEntityNotify(del) => Some(("del", del.del_entity_id_list)),
                _ => None,
            });
        notifies.collect()
    }

    fn entity_id(world: &World, entity: Entity) -> u32 {
        world.get::<InScene>(entity).unwrap().id.raw()
    }

    #[test]
    fn a_found_spot_s_entity_reaches_the_scene_and_dies_with_its_timer() {
        let (mut world, host) = host_in_the_big_world();
        testing::sent(&mut world);

        let entity = placed(&mut world, host, DETECTOR);
        let id = entity_id(&world, entity);
        let team = *world.get::<PlayTeamEntity>(entity).unwrap();
        let spawned = play_team_notifies(&mut world);
        at(&mut world, LASTING - Duration::from_secs(1));
        let before = alive(&world, entity);
        at(&mut world, LASTING);

        assert_eq!((team.owner, team.gadget), (HOST, GADGET));
        assert_eq!(spawned, [("sync", vec![id])]);
        assert!(before && !alive(&world, entity));
        assert_eq!(play_team_notifies(&mut world), [("del", vec![id])]);
    }

    #[test]
    fn a_new_use_kills_the_last_entity_and_its_timer() {
        let (mut world, host) = host_in_the_big_world();
        let first = placed(&mut world, host, DETECTOR);
        let first_id = entity_id(&world, first);
        testing::sent(&mut world);

        kill(&mut world, host, DETECTOR);
        let killed = play_team_notifies(&mut world);
        at(&mut world, Duration::from_secs(60));
        let second = placed(&mut world, host, DETECTOR);
        at(&mut world, LASTING);

        assert!(!alive(&world, first));
        assert_eq!(killed, [("del", vec![first_id])]);
        assert!(alive(&world, second));
    }

    #[test]
    fn leaving_the_quick_use_slot_kills_only_that_detector_s_entity() {
        let (mut world, host) = host_in_the_big_world();
        let cleared = placed(&mut world, host, DETECTOR);
        let slotted = placed(&mut world, host, OTHER_DETECTOR);
        let slots = WidgetSlots {
            quick_use: Some(OTHER_DETECTOR),
            ..WidgetSlots::default()
        };
        world.entity_mut(host).insert(slots);

        let changed = WidgetSlotsChanged {
            uid: HOST,
            slots: Vec::new(),
        };
        slots_changed(&mut world, &changed);

        assert!(!alive(&world, cleared));
        assert!(alive(&world, slotted));
    }

    #[test]
    fn leaving_the_world_kills_every_detector_s_entity() {
        let (mut world, host) = host_in_the_big_world();
        let first = placed(&mut world, host, DETECTOR);
        let second = placed(&mut world, host, OTHER_DETECTOR);

        leaving(&mut world, host);

        assert!(!alive(&world, first) && !alive(&world, second));
        assert!(world.get::<DetectorEntities>(host).is_none());
    }
}
