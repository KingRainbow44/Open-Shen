//! 054's game time lock prop and client lock carried onto 039's world clock.

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::prop;
use open_shen_player_core::basic::props::PlayerProp;
use open_shen_player_core::basic::time::GameTimeLock;
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
use open_shen_world_scene::time::{TimeLock, lock_game_time, set_client_lock};
use open_shen_world_scene::world::WorldState;

pub(super) fn register(r: &mut Registrar) {
    r.on_player(PlayerPhase::Spawned, follow_prop);
    r.on_event(player_event);
}

fn player_event(world: &mut World, event: &PlayerEvent) {
    match &event.kind {
        PlayerEventKind::PropChanged {
            prop: PlayerProp::IsGameTimeLocked,
            ..
        } => follow_prop(world, event.player),
        PlayerEventKind::ClientTimeLockChanged { lock } => {
            let lock = match lock {
                GameTimeLock::Free => TimeLock::Running,
                GameTimeLock::Locked => TimeLock::Locked,
            };
            set_client_lock(world, event.player, lock);
        }
        _ => {}
    }
}

/// Official reads the owner's prop alone, so a guest's never touches the host's clock.
fn follow_prop(world: &mut World, player: Entity) {
    let owner = world.resource::<WorldState>().owner;
    if world.get::<PlayerUid>(player).map(|uid| uid.0) != Some(owner) {
        return;
    }
    let lock = match prop(world, player, PlayerProp::IsGameTimeLocked) {
        0 => TimeLock::Running,
        _ => TimeLock::Locked,
    };

    lock_game_time(world, lock);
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
        /// The owner spawned with a running world clock and no lock prop written yet.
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

        fn settle(&mut self) {
            let routes = self.registry.routes();
            settle(
                &mut self.world,
                routes,
                &mut self.react,
                SettleLimits::default(),
            );
        }

        fn set_lock_prop(&mut self, value: i64) {
            set_prop(
                &mut self.world,
                self.player,
                PlayerProp::IsGameTimeLocked,
                value,
            );
            self.settle();
        }

        fn clock(&self) -> (TimeLock, ClockState) {
            let root = self.world.resource::<WorldState>().root;
            let clock = self.world.get::<PausableClock>(root).unwrap().state();
            (owned_world(&self.world).unwrap().game_lock, clock)
        }
    }

    #[test]
    fn writing_the_lock_prop_locks_and_unlocks_the_world_clock_at_once() {
        let mut owner = Owner::spawned();

        owner.set_lock_prop(1);
        let locked = owner.clock();
        owner.set_lock_prop(0);
        let unlocked = owner.clock();

        assert_eq!(locked, (TimeLock::Locked, ClockState::Paused));
        assert_eq!(unlocked, (TimeLock::Running, ClockState::Running));
    }

    #[test]
    fn the_owners_spawn_drops_a_saved_clock_lock_its_prop_no_longer_holds() {
        let mut owner = Owner::spawned();
        let stale = OwnedWorld {
            game_lock: TimeLock::Locked,
            ..OwnedWorld::default()
        };
        owner.world.entity_mut(owner.player).insert(stale);

        let registry = owner.registry.clone();
        registry.run_player_hooks(&mut owner.world, PlayerPhase::Spawned, owner.player);

        assert_eq!(owner.clock(), (TimeLock::Running, ClockState::Running));
    }

    #[test]
    fn the_owners_client_lock_stops_the_world_clock() {
        let mut owner = Owner::spawned();
        let locked = PlayerEvent {
            uid: OWNER,
            player: owner.player,
            kind: PlayerEventKind::ClientTimeLockChanged {
                lock: GameTimeLock::Locked,
            },
        };
        emit(&mut owner.world, locked);
        owner.settle();

        assert_eq!(owner.clock(), (TimeLock::Running, ClockState::Paused));
    }
}
