use open_shen_ecs::prelude::*;
use tracing::debug;

use crate::world::owned_world_mut;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WeatherLock {
    #[default]
    Free,
    Locked,
}

/// Quest exec `LockWeather`; does nothing while the owner is out of this world.
pub fn lock_weather(world: &mut World, lock: WeatherLock) {
    let Some(mut owned) = owned_world_mut(world) else {
        debug!("weather lock {lock:?} with the owner away, ignored");
        return;
    };
    owned.weather_lock = lock;
}
