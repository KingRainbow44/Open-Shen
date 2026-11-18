use open_shen_ecs::prelude::*;
use open_shen_types::UnixMillis;

/// When the player first logged in; set once, never changed.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Registration {
    pub at: UnixMillis,
}

/// What new-player schedules count from.
pub fn register_time(world: &World, player: Entity) -> UnixMillis {
    world
        .get::<Registration>(player)
        .map_or(UnixMillis::default(), |registration| registration.at)
}

pub(crate) fn on_first_login(world: &mut World, player: Entity) {
    let at = world.resource::<WallClock>().now();
    world.entity_mut(player).insert(Registration { at });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::basic::testing::{Harness, NOW};

    #[test]
    fn register_time_is_set_on_first_login_and_kept_on_later_logins() {
        let mut harness = Harness::spawned();
        assert_eq!(register_time(&harness.world, harness.player), NOW);

        let envelope = harness.snapshot();
        let later = NOW.saturating_add(std::time::Duration::from_secs(86_400 * 3));
        let harness = Harness::restored(&envelope, later, false);
        assert_eq!(register_time(&harness.world, harness.player), NOW);
    }
}
