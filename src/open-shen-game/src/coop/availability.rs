//! Official `PlayerMpComp`'s co-op availability, kept as player prop `IS_MP_MODE_AVAILABLE`.

use bevy_ecs::query::QueryState;
use open_shen_ecs::prelude::{
    Changed, Component, Entity, IntoScheduleConfigs, Phase, PlayerIndex, Registrar, World,
};
use open_shen_player_core::basic::props::PlayerProp;
use open_shen_player_core::basic::{set_prop, set_prop_and_notify};
use open_shen_player_quest::event::{ParentQuestStateChanged, QuestStateChanged};
use open_shen_types::Uid;
use open_shen_world_scene::enter::ScenePresence;

use super::judge::mp_mode_available;
use crate::login::burst::RANK_MP;

pub(super) fn register(r: &mut Registrar) {
    r.login_notify(RANK_MP, notify_all);
    r.on_event(on_quest_state);
    r.on_event(on_parent_state);
    r.react(|schedule| {
        schedule.add_systems(refresh_moved.in_set(Phase::Player));
    });
}

/// Runtime only: the login burst sent the prop, so a refresh may send a flip.
#[derive(Component)]
struct Sent;

/// Official `notifyAllData`: sent whether or not it changed.
fn notify_all(world: &mut World, player: Entity) {
    let available = i64::from(mp_mode_available(world, player).is_ok());
    set_prop_and_notify(world, player, PlayerProp::IsMpModeAvailable, available);
    world.entity_mut(player).insert(Sent);
}

/// Official `refreshMpModeAvailability`: `set_prop` notifies only a flip.
fn refresh(world: &mut World, player: Entity) {
    // Before the burst the saved value is stale, and a flip from it would race the login send.
    if world.get::<Sent>(player).is_none() {
        return;
    }

    let available = i64::from(mp_mode_available(world, player).is_ok());
    set_prop(world, player, PlayerProp::IsMpModeAvailable, available);
}

fn refresh_uid(world: &mut World, uid: Uid) {
    if let Some(player) = world.resource::<PlayerIndex>().get(uid) {
        refresh(world, player);
    }
}

fn on_quest_state(world: &mut World, changed: &QuestStateChanged) {
    refresh_uid(world, changed.uid);
}

fn on_parent_state(world: &mut World, changed: &ParentQuestStateChanged) {
    refresh_uid(world, changed.uid);
}

fn refresh_moved(world: &mut World, moved: &mut QueryState<Entity, Changed<ScenePresence>>) {
    let moved: Vec<Entity> = moved.iter(world).collect();
    for player in moved {
        refresh(world, player);
    }
}

#[cfg(test)]
mod tests {
    use open_shen_ecs::prelude::{Outbox, Registry, SettleLimits};
    use open_shen_proto::MessageKind;
    use open_shen_proto::game::PlayerPropNotify;
    use open_shen_world_dungeon::def::DungeonKind;
    use open_shen_world_scene::kind::SceneKind;

    use super::*;
    use crate::coop::testing::{self, HOST, into_dungeon};

    /// Every value of prop 10018 sent so far, one per `PlayerPropNotify` carrying it.
    fn sent_availability(world: &mut World) -> Vec<i64> {
        let id = PlayerProp::IsMpModeAvailable.id();
        world
            .resource_mut::<Outbox>()
            .take()
            .into_iter()
            .filter(|sent| sent.packet.kind() == MessageKind::PlayerPropNotify)
            .filter_map(|sent| {
                let notify = PlayerPropNotify::try_from(sent.packet).unwrap();
                notify.prop_map.get(&id).map(|value| value.val)
            })
            .collect()
    }

    fn settle(world: &mut World, registry: &Registry) {
        let mut react = registry.build_react();
        let limits = SettleLimits::default();
        open_shen_ecs::prelude::settle(world, registry.routes(), &mut react, limits);
    }

    fn logged_in() -> (std::sync::Arc<Registry>, World, Entity) {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        let host = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        registry.run_login_burst(&mut world, host);
        (registry, world, host)
    }

    #[test]
    fn the_login_burst_sends_mp_mode_available() {
        let (_, mut world, _) = logged_in();
        assert_eq!(sent_availability(&mut world), [1]);
    }

    #[test]
    fn a_plot_dungeon_flips_mp_mode_off_and_leaving_flips_it_back() {
        let (registry, mut world, host) = logged_in();
        settle(&mut world, &registry);
        sent_availability(&mut world);
        let big_world = *world.get::<ScenePresence>(host).unwrap();

        into_dungeon(&mut world, host, DungeonKind::Plot);
        settle(&mut world, &registry);
        assert_eq!(sent_availability(&mut world), [0]);

        world.entity_mut(host).insert(big_world);
        settle(&mut world, &registry);
        assert_eq!(sent_availability(&mut world), [1]);
    }

    #[test]
    fn nothing_is_sent_before_the_login_burst() {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        let host = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        settle(&mut world, &registry);
        assert!(sent_availability(&mut world).is_empty());

        registry.run_login_burst(&mut world, host);
        assert_eq!(sent_availability(&mut world), [1]);
    }

    #[test]
    fn an_unchanged_availability_sends_no_notify() {
        let (registry, mut world, host) = logged_in();
        settle(&mut world, &registry);
        assert_eq!(sent_availability(&mut world), [1]);

        into_dungeon(&mut world, host, DungeonKind::Fight);
        settle(&mut world, &registry);
        assert!(sent_availability(&mut world).is_empty());
    }
}
