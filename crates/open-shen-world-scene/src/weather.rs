use open_shen_ecs::prelude::*;
use open_shen_proto::game::SceneAreaWeatherNotify;
use tracing::debug;

use crate::enter::ScenePresence;
use crate::ids::WeatherAreaId;
use crate::world::{owned_world, owned_world_mut};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WeatherLock {
    #[default]
    Free,
    Locked,
}

/// Official `ClimateType` code; the base schema has no such enum.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ClimateType(pub u32);

impl ClimateType {
    pub const NONE: Self = Self(0);
    pub const SUNNY: Self = Self(1);

    /// Keep in order: the position is the official code. 7.2 adds names with no recovered code.
    const NAMES: [&str; 8] = [
        "CLIMATE_NONE",
        "CLIMATE_SUNNY",
        "CLIMATE_CLOUDY",
        "CLIMATE_RAIN",
        "CLIMATE_THUNDERSTORM",
        "CLIMATE_SNOW",
        "CLIMATE_MIST",
        "CLIMATE_DESERT",
    ];

    pub fn from_name(name: &str) -> Option<Self> {
        (0..)
            .zip(Self::NAMES)
            .find(|(_, known)| *known == name)
            .map(|(code, _)| Self(code))
    }
}

/// What scripts and quests last set for this player; runtime only, absent until the first set.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PlayerWeather {
    pub area: WeatherAreaId,
    pub climate: ClimateType,
}

/// Quest exec `LockWeather`; does nothing while the owner is out of this world.
pub fn lock_weather(world: &mut World, lock: WeatherLock) {
    let Some(mut owned) = owned_world_mut(world) else {
        debug!("weather lock {lock:?} with the owner away, ignored");
        return;
    };
    owned.weather_lock = lock;
}

/// Official `SetWeatherAreaState`: area 0 clears, `NONE` takes the row's default climate.
pub fn set_weather_area(
    world: &mut World,
    player: Entity,
    area: WeatherAreaId,
    climate: ClimateType,
) {
    if owned_world(world).is_some_and(|owned| owned.weather_lock == WeatherLock::Locked) {
        debug!("weather area {area:?} set while the weather is locked, ignored");
        return;
    }
    let weather = if area == WeatherAreaId(0) {
        PlayerWeather::default()
    } else {
        let data = &world.resource::<GameData>().0;
        let Some(row) = data.scene().weathers.get(area.0) else {
            debug!("weather area {area:?} is not in the pack, ignored");
            return;
        };
        let climate = match climate {
            ClimateType::NONE => {
                ClimateType::from_name(&row.default_climate).unwrap_or_else(|| {
                    debug!("climate {} has no known code", row.default_climate);
                    ClimateType::NONE
                })
            }
            climate => climate,
        };
        PlayerWeather { area, climate }
    };
    let Ok(mut entity) = world.get_entity_mut(player) else {
        debug!("weather area {area:?} set on {player}, which is gone");
        return;
    };
    entity.insert(weather);
    let (Some(uid), true) = (
        world.get::<PlayerUid>(player).map(|uid| uid.0),
        world.get::<ScenePresence>(player).is_some(),
    ) else {
        return;
    };
    let notify = weather_notify(world, player);
    send(world, Recipient::Player(uid), notify);
}

/// Official `WeatherArea::toClient`; a row of another scene goes out as area 0, sunny (AstaPS).
pub(crate) fn weather_notify(world: &World, player: Entity) -> SceneAreaWeatherNotify {
    let weather = world
        .get::<PlayerWeather>(player)
        .copied()
        .unwrap_or_default();
    if weather.area == WeatherAreaId(0) {
        return SceneAreaWeatherNotify::default();
    }
    let row_scene = world
        .resource::<GameData>()
        .0
        .scene()
        .weathers
        .get(weather.area.0)
        .map(|row| row.scene_id);
    let player_scene = world
        .get::<ScenePresence>(player)
        .map(|presence| presence.scene_id);
    let (area, climate) = match row_scene {
        Some(scene_id) if Some(scene_id) == player_scene => (weather.area, weather.climate),
        _ => (WeatherAreaId(0), ClimateType::SUNNY),
    };
    SceneAreaWeatherNotify {
        weather_area_id: area.0,
        climate_type: climate.0,
        ..SceneAreaWeatherNotify::default()
    }
}

#[cfg(test)]
mod tests {
    use open_shen_types::{SceneId, Vec3};

    use super::*;
    use crate::enter::{TransferDest, TransferReason};
    use crate::testing;

    fn sent_weather(harness: &mut testing::Harness) -> Vec<(u32, u32, u32)> {
        harness
            .sent::<SceneAreaWeatherNotify>()
            .into_iter()
            .map(|(_, notify)| {
                (
                    notify.weather_area_id,
                    notify.climate_type,
                    notify.weather_gadget_id,
                )
            })
            .collect()
    }

    #[test]
    fn climate_names_map_to_the_official_codes() {
        assert_eq!(
            ClimateType::from_name("CLIMATE_NONE"),
            Some(ClimateType::NONE)
        );
        assert_eq!(ClimateType::from_name("CLIMATE_RAIN"), Some(ClimateType(3)));
        assert_eq!(
            ClimateType::from_name("CLIMATE_DESERT"),
            Some(ClimateType(7))
        );
        assert_eq!(ClimateType::from_name("CLIMATE_VOLCANO_OUTSIDE"), None);
    }

    #[test]
    fn setting_a_weather_area_resolves_the_default_climate_and_notifies() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        harness.clear_sent();

        set_weather_area(&mut harness.world, owner, testing::RAINY, ClimateType::NONE);
        let rainy = PlayerWeather {
            area: testing::RAINY,
            climate: ClimateType(3),
        };
        assert_eq!(harness.world.get::<PlayerWeather>(owner), Some(&rainy));
        assert_eq!(sent_weather(&mut harness), [(testing::RAINY.0, 3, 0)]);

        set_weather_area(&mut harness.world, owner, testing::RAINY, ClimateType(4));
        assert_eq!(sent_weather(&mut harness), [(testing::RAINY.0, 4, 0)]);

        set_weather_area(&mut harness.world, owner, WeatherAreaId(99), ClimateType(4));
        assert!(sent_weather(&mut harness).is_empty());

        set_weather_area(&mut harness.world, owner, WeatherAreaId(0), ClimateType(4));
        assert_eq!(sent_weather(&mut harness), [(0, 0, 0)]);
    }

    #[test]
    fn a_locked_weather_ignores_set_weather_area() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        lock_weather(&mut harness.world, WeatherLock::Locked);
        harness.clear_sent();

        set_weather_area(&mut harness.world, owner, testing::RAINY, ClimateType::NONE);

        assert!(harness.world.get::<PlayerWeather>(owner).is_none());
        assert!(sent_weather(&mut harness).is_empty());
        lock_weather(&mut harness.world, WeatherLock::Free);
        set_weather_area(&mut harness.world, owner, testing::RAINY, ClimateType::NONE);
        assert_eq!(sent_weather(&mut harness).len(), 1);
    }

    #[test]
    fn a_weather_area_of_another_scene_is_sent_as_sunny_area_zero() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        let set = |harness: &mut testing::Harness, area| {
            set_weather_area(&mut harness.world, owner, area, ClimateType::NONE);
        };

        set(&mut harness, testing::LOCKED_WORLD_WEATHER);
        assert_eq!(
            weather_notify(&harness.world, owner).climate_type,
            ClimateType::SUNNY.0
        );
        assert_eq!(weather_notify(&harness.world, owner).weather_area_id, 0);

        set(&mut harness, testing::RAINY);
        let dest = TransferDest::Pos {
            scene_id: testing::LOCKED_WORLD,
            pos: Vec3::ZERO,
            rot: None,
        };
        harness.transfer(owner, dest, TransferReason::Gm);
        assert_eq!(
            harness.world.get::<ScenePresence>(owner).unwrap().scene_id,
            SceneId(5)
        );
        let notify = weather_notify(&harness.world, owner);
        assert_eq!((notify.weather_area_id, notify.climate_type), (0, 1));
    }

    #[test]
    fn done_sends_the_weather_area_set_before_the_entry() {
        let mut harness = testing::harness();
        let owner = harness.initialized_owner();
        set_weather_area(&mut harness.world, owner, testing::RAINY, ClimateType::NONE);
        harness.clear_sent();

        harness.done_and_post(harness.owner);

        assert_eq!(sent_weather(&mut harness), [(testing::RAINY.0, 3, 0)]);
    }
}
