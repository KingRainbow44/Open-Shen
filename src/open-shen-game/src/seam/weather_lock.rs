//! 054's `IS_WEATHER_LOCKED` prop of the world owner mirrored onto 039's world weather lock.

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::prop;
use open_shen_player_core::basic::props::PlayerProp;
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
use open_shen_world_scene::weather::{WeatherLock, lock_weather};
use open_shen_world_scene::world::WorldState;

pub(super) fn register(r: &mut Registrar) {
    r.on_player(PlayerPhase::Spawned, follow_prop);
    r.on_event(prop_changed);
}

fn prop_changed(world: &mut World, event: &PlayerEvent) {
    if let PlayerEventKind::PropChanged {
        prop: PlayerProp::IsWeatherLocked,
        ..
    } = event.kind
    {
        follow_prop(world, event.player);
    }
}

/// Official reads the scene owner's prop alone, so a guest's never touches the host's weather.
fn follow_prop(world: &mut World, player: Entity) {
    let owner = world.resource::<WorldState>().owner;
    if world.get::<PlayerUid>(player).map(|uid| uid.0) != Some(owner) {
        return;
    }
    let lock = match prop(world, player, PlayerProp::IsWeatherLocked) {
        0 => WeatherLock::Free,
        _ => WeatherLock::Locked,
    };

    lock_weather(world, lock);
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_player_core::basic::set_prop;
    use open_shen_types::{Uid, UnixMillis};
    use open_shen_world_scene::world::{OwnedWorld, owned_world};

    use super::*;
    use crate::runtime::testing::{LEVEL, fixture_pack};

    const OWNER: Uid = Uid(1);

    struct Owner {
        registry: Arc<Registry>,
        world: World,
        react: Schedule,
        player: Entity,
    }

    impl Owner {
        /// The owner spawned with an unlocked world weather and no lock prop written yet.
        fn spawned() -> Self {
            let mut registrar = Registrar::new();
            registrar.add(crate::seam::PLUGIN);
            registrar.persist(LEVEL);
            let registry = Arc::new(registrar.finish().unwrap());
            let init = WorldInit {
                owner: OWNER,
                kind: WorldKind::Big,
                seed: 1,
                data: Arc::new(fixture_pack()),
                now: UnixMillis(1_000_000),
            };
            let parts = registry.new_world(&init, &|_| {});
            let mut world = parts.world;
            let player = registry
                .restore_player(
                    &mut world,
                    OWNER,
                    &SaveEnvelope::default(),
                    WorldRole::Owner,
                )
                .unwrap();
            world.entity_mut(player).insert(OwnedWorld::default());

            Self {
                registry,
                world,
                react: parts.react,
                player,
            }
        }

        fn set_lock_prop(&mut self, value: i64) {
            set_prop(
                &mut self.world,
                self.player,
                PlayerProp::IsWeatherLocked,
                value,
            );
            let routes = self.registry.routes();
            settle(
                &mut self.world,
                routes,
                &mut self.react,
                SettleLimits::default(),
            );
        }

        fn world_lock(&self) -> WeatherLock {
            owned_world(&self.world).unwrap().weather_lock
        }
    }

    #[test]
    fn writing_the_lock_prop_locks_and_unlocks_the_world_weather_at_once() {
        let mut owner = Owner::spawned();

        owner.set_lock_prop(1);
        let locked = owner.world_lock();
        owner.set_lock_prop(0);
        let unlocked = owner.world_lock();

        assert_eq!(locked, WeatherLock::Locked);
        assert_eq!(unlocked, WeatherLock::Free);
    }

    #[test]
    fn the_owners_spawn_drops_a_saved_world_lock_its_prop_no_longer_holds() {
        let mut owner = Owner::spawned();
        let stale = OwnedWorld {
            weather_lock: WeatherLock::Locked,
            ..OwnedWorld::default()
        };
        owner.world.entity_mut(owner.player).insert(stale);

        let registry = owner.registry.clone();
        registry.run_player_hooks(&mut owner.world, PlayerPhase::Spawned, owner.player);

        assert_eq!(owner.world_lock(), WeatherLock::Free);
    }
}
