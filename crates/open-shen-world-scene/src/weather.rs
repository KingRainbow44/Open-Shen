use std::cmp::Reverse;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::SceneAreaWeatherNotify;
use open_shen_resources::{SceneTables, WeatherRow};
use open_shen_types::{SceneId, Vec2, Vec3};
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

/// The Normal load mesh cell holding a position, corners on x and z.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MeshCell {
    pub low: Vec2,
    pub high: Vec2,
}

/// Official `Scene::findWeatherByPosition` with the areas open at scene init; `NONE` with none.
pub fn climate_at(tables: &SceneTables, scene: SceneId, pos: Vec3, cell: MeshCell) -> ClimateType {
    let Some(shapes) = tables.weather_areas.get(&scene) else {
        return ClimateType::NONE;
    };

    let rows: Vec<&WeatherRow> = tables
        .weathers
        .iter()
        .filter(|row| row.scene_id == scene)
        .collect();
    let rows_of = |area: u32| -> Vec<&WeatherRow> {
        let mut named: Vec<_> = rows
            .iter()
            .copied()
            .filter(|row| row.weather_area_id == area)
            .collect();
        named.sort_by(|a, b| ceiling(a).total_cmp(&ceiling(b)));
        named
    };

    let centre = Vec3::new(
        (cell.low.x + cell.high.x) / 2.0,
        0.0,
        (cell.low.y + cell.high.y) / 2.0,
    );
    let mut candidates = Vec::new();
    for (&area, shape) in &shapes.areas {
        let border = shape.touches_cell(cell.low, cell.high);
        if border || shape.polygon.contains(centre) {
            let priority = rows_of(area).first().map_or(0, |row| row.priority);
            candidates.push((priority, area, shape, border));
        }
    }
    candidates.sort_by_key(|&(priority, area, ..)| Reverse((priority, area)));

    for (_, area, shape, border) in candidates {
        let named = rows_of(area);
        let closed = named.iter().any(|row| !row.is_default_valid);
        let outside = border && !(shape.is_accurate_border && shape.polygon.contains(pos));
        if closed || outside || !shape.holds_height(pos.y) {
            continue;
        }

        let height_area = named
            .iter()
            .find(|row| ceiling(row) >= pos.y)
            .or(named.last());
        return height_area.map_or(ClimateType::NONE, |row| default_climate(row));
    }

    ClimateType::NONE
}

/// Official `max_height`, `f32::MAX` when unset.
fn ceiling(row: &WeatherRow) -> f32 {
    row.max_height.unwrap_or(f32::MAX)
}

/// 7.2's `CLIMATE_VOLCANO_OUTSIDE` has no recovered code and stays `NONE`.
fn default_climate(row: &WeatherRow) -> ClimateType {
    ClimateType::from_name(&row.default_climate).unwrap_or_else(|| {
        debug!("climate {} has no known code", row.default_climate);
        ClimateType::NONE
    })
}

/// Quest exec `LockWeather`; does nothing while the owner is out of this world.
pub fn lock_weather(world: &mut World, lock: WeatherLock) {
    let Some(mut owned) = owned_world_mut(world) else {
        debug!("weather lock {lock:?} with the owner away, ignored");
        return;
    };
    owned.weather_lock = lock;
}

/// Official `SetWeatherAreaState` open flag, one area per player; area 0 clears either way.
pub fn set_weather_area(world: &mut World, player: Entity, area: WeatherAreaId, open: bool) {
    if owned_world(world).is_some_and(|owned| owned.weather_lock == WeatherLock::Locked) {
        debug!("weather area {area:?} set while the weather is locked, ignored");
        return;
    }
    let current = world
        .get::<PlayerWeather>(player)
        .map(|weather| weather.area);
    let weather = if area == WeatherAreaId(0) {
        PlayerWeather::default()
    } else if !open {
        if current != Some(area) {
            debug!("weather area {area:?} closed while not the current one, ignored");
            return;
        }
        PlayerWeather::default()
    } else {
        let data = &world.resource::<GameData>().0;
        let Some(row) = data.scene().weathers.get(area.0) else {
            debug!("weather area {area:?} is not in the pack, ignored");
            return;
        };
        let climate = default_climate(row);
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

/// Official `WeatherArea::toClient`; no area in the player's scene sends the empty notify.
pub(crate) fn weather_notify(world: &World, player: Entity) -> SceneAreaWeatherNotify {
    let weather = world
        .get::<PlayerWeather>(player)
        .copied()
        .unwrap_or_default();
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
    if row_scene.is_none() || row_scene != player_scene {
        return SceneAreaWeatherNotify::default();
    }
    SceneAreaWeatherNotify {
        weather_area_id: weather.area.0,
        climate_type: weather.climate.0,
        ..SceneAreaWeatherNotify::default()
    }
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{AreaPolygon, Table, WeatherAreaShape, WeatherAreaShapes};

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
    fn opening_a_weather_area_takes_its_default_climate_and_notifies() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        harness.clear_sent();

        set_weather_area(&mut harness.world, owner, testing::RAINY, true);
        let rainy = PlayerWeather {
            area: testing::RAINY,
            climate: ClimateType(3),
        };
        assert_eq!(harness.world.get::<PlayerWeather>(owner), Some(&rainy));
        assert_eq!(sent_weather(&mut harness), [(testing::RAINY.0, 3, 0)]);

        set_weather_area(&mut harness.world, owner, WeatherAreaId(99), true);
        assert!(sent_weather(&mut harness).is_empty());

        set_weather_area(&mut harness.world, owner, WeatherAreaId(0), true);
        assert_eq!(sent_weather(&mut harness), [(0, 0, 0)]);
        assert_eq!(
            harness.world.get::<PlayerWeather>(owner),
            Some(&PlayerWeather::default())
        );
    }

    #[test]
    fn closing_clears_only_the_current_weather_area() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        set_weather_area(&mut harness.world, owner, testing::RAINY, true);
        harness.clear_sent();

        set_weather_area(
            &mut harness.world,
            owner,
            testing::LOCKED_WORLD_WEATHER,
            false,
        );
        assert!(sent_weather(&mut harness).is_empty());
        assert_eq!(
            harness.world.get::<PlayerWeather>(owner).unwrap().area,
            testing::RAINY
        );

        set_weather_area(&mut harness.world, owner, testing::RAINY, false);
        assert_eq!(sent_weather(&mut harness), [(0, 0, 0)]);
        assert_eq!(
            harness.world.get::<PlayerWeather>(owner),
            Some(&PlayerWeather::default())
        );
    }

    #[test]
    fn a_locked_weather_ignores_set_weather_area() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        lock_weather(&mut harness.world, WeatherLock::Locked);
        harness.clear_sent();

        set_weather_area(&mut harness.world, owner, testing::RAINY, true);

        assert!(harness.world.get::<PlayerWeather>(owner).is_none());
        assert!(sent_weather(&mut harness).is_empty());
        lock_weather(&mut harness.world, WeatherLock::Free);
        set_weather_area(&mut harness.world, owner, testing::RAINY, true);
        assert_eq!(sent_weather(&mut harness).len(), 1);
    }

    #[test]
    fn a_weather_area_of_another_scene_is_sent_empty() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        let set = |harness: &mut testing::Harness, area| {
            set_weather_area(&mut harness.world, owner, area, true);
        };

        set(&mut harness, testing::LOCKED_WORLD_WEATHER);
        assert_eq!(
            weather_notify(&harness.world, owner),
            SceneAreaWeatherNotify::default()
        );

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
        assert_eq!(
            weather_notify(&harness.world, owner),
            SceneAreaWeatherNotify::default()
        );
    }

    #[test]
    fn done_sends_the_weather_area_set_before_the_entry() {
        let mut harness = testing::harness();
        let owner = harness.initialized_owner();
        set_weather_area(&mut harness.world, owner, testing::RAINY, true);
        harness.clear_sent();

        harness.done_and_post(harness.owner);

        assert_eq!(sent_weather(&mut harness), [(testing::RAINY.0, 3, 0)]);
    }

    const SCENE: SceneId = SceneId(3);

    struct Area {
        id: u32,
        square: (f32, f32),
        accurate: bool,
        heights: Option<(f32, f32)>,
    }

    fn area(id: u32, low: f32, high: f32) -> Area {
        Area {
            id,
            square: (low, high),
            accurate: false,
            heights: None,
        }
    }

    fn row(area_id: u32, weather_area_id: u32, climate: &str, priority: u32) -> WeatherRow {
        WeatherRow {
            area_id,
            weather_area_id,
            scene_id: SCENE,
            default_climate: climate.to_owned(),
            is_default_valid: true,
            priority,
            ..WeatherRow::default()
        }
    }

    fn tables(areas: Vec<Area>, rows: Vec<WeatherRow>) -> SceneTables {
        let shape = |area: Area| {
            let (low, high) = area.square;
            let corners = [(low, low), (high, low), (high, high), (low, high)];
            let road_points = corners.map(|(x, z)| Vec3::new(x, 0.0, z)).to_vec();
            let (bottom, top) = area.heights.unwrap_or_default();
            let shape = WeatherAreaShape {
                polygon: AreaPolygon { road_points },
                is_accurate_border: area.accurate,
                is_use_height_border: area.heights.is_some(),
                top,
                bottom,
            };
            (area.id, shape)
        };
        let areas = areas.into_iter().map(shape).collect();
        SceneTables {
            weathers: Table::from_rows("WeatherExcelConfigData.json", rows).unwrap(),
            weather_areas: [(SCENE, WeatherAreaShapes { areas })].into(),
            ..SceneTables::default()
        }
    }

    /// The 20 m cell from `(x, z)`.
    fn cell(x: f32, z: f32) -> MeshCell {
        MeshCell {
            low: Vec2::new(x, z),
            high: Vec2::new(x + 20.0, z + 20.0),
        }
    }

    fn at(tables: &SceneTables, x: f32, y: f32, z: f32) -> ClimateType {
        let low = |value: f32| (value / 20.0).floor() * 20.0;
        climate_at(tables, SCENE, Vec3::new(x, y, z), cell(low(x), low(z)))
    }

    const SUNNY: ClimateType = ClimateType(1);
    const CLOUDY: ClimateType = ClimateType(2);
    const RAIN: ClimateType = ClimateType(3);

    #[test]
    fn no_weather_area_at_a_position_is_climate_none() {
        let tables = tables(
            vec![area(1, 0.0, 100.0)],
            vec![row(1, 1, "CLIMATE_RAIN", 1)],
        );

        assert_eq!(at(&tables, 50.0, 0.0, 50.0), RAIN);
        assert_eq!(at(&tables, 150.0, 0.0, 50.0), ClimateType::NONE);
        let other = climate_at(
            &tables,
            SceneId(5),
            Vec3::new(50.0, 0.0, 50.0),
            cell(40.0, 40.0),
        );
        assert_eq!(other, ClimateType::NONE);
    }

    #[test]
    fn the_higher_priority_area_wins_and_ties_go_to_the_higher_id() {
        let areas = vec![
            area(1, 0.0, 200.0),
            area(2, 0.0, 200.0),
            area(3, 0.0, 200.0),
        ];
        let rows = vec![
            row(1, 1, "CLIMATE_RAIN", 10),
            row(2, 2, "CLIMATE_SUNNY", 50),
            row(3, 3, "CLIMATE_CLOUDY", 50),
        ];
        let tables = tables(areas, rows);

        assert_eq!(at(&tables, 100.0, 0.0, 100.0), CLOUDY);
    }

    #[test]
    fn a_border_cell_matches_only_an_accurate_area_with_the_position_inside() {
        let mut accurate = area(2, 0.0, 105.0);
        accurate.accurate = true;
        let areas = vec![area(1, 0.0, 105.0), accurate, area(3, 0.0, 400.0)];
        let rows = vec![
            row(1, 1, "CLIMATE_RAIN", 30),
            row(2, 2, "CLIMATE_SUNNY", 20),
            row(3, 3, "CLIMATE_CLOUDY", 10),
        ];
        let tables = tables(areas, rows);

        assert_eq!(at(&tables, 50.0, 0.0, 50.0), RAIN);
        assert_eq!(at(&tables, 102.0, 0.0, 50.0), SUNNY);
        assert_eq!(at(&tables, 110.0, 0.0, 50.0), CLOUDY);
    }

    #[test]
    fn a_closed_area_or_one_out_of_its_heights_gives_way_to_the_next() {
        let mut high = area(2, 0.0, 200.0);
        high.heights = Some((100.0, 300.0));
        let areas = vec![area(1, 0.0, 200.0), high, area(3, 0.0, 200.0)];
        let closed = WeatherRow {
            is_default_valid: false,
            ..row(3, 3, "CLIMATE_SUNNY", 30)
        };
        let rows = vec![
            row(1, 1, "CLIMATE_RAIN", 10),
            row(2, 2, "CLIMATE_CLOUDY", 20),
            closed,
        ];
        let tables = tables(areas, rows);

        assert_eq!(at(&tables, 100.0, 150.0, 100.0), CLOUDY);
        assert_eq!(at(&tables, 100.0, 300.0, 100.0), CLOUDY);
        assert_eq!(at(&tables, 100.0, 301.0, 100.0), RAIN);
        assert_eq!(at(&tables, 100.0, 99.0, 100.0), RAIN);

        let low = WeatherRow {
            max_height: Some(100.0),
            ..row(4, 4, "CLIMATE_SUNNY", 30)
        };
        let high = WeatherRow {
            is_default_valid: false,
            ..row(104, 4, "CLIMATE_SUNNY", 30)
        };
        let rows = vec![row(1, 1, "CLIMATE_RAIN", 10), low, high];
        let mixed = self::tables(vec![area(1, 0.0, 200.0), area(4, 0.0, 200.0)], rows);
        assert_eq!(at(&mixed, 100.0, 50.0, 100.0), RAIN);
    }

    #[test]
    fn the_height_area_is_the_first_row_whose_ceiling_holds_the_position() {
        let capped = |area_id, climate, ceiling| WeatherRow {
            max_height: ceiling,
            ..row(area_id, 7, climate, 10)
        };
        let rows = vec![
            capped(107, "CLIMATE_CLOUDY", Some(250.0)),
            capped(7, "CLIMATE_RAIN", Some(100.0)),
            capped(207, "CLIMATE_SUNNY", None),
        ];
        let layered = tables(vec![area(7, 0.0, 200.0)], rows);

        assert_eq!(at(&layered, 100.0, 100.0, 100.0), RAIN);
        assert_eq!(at(&layered, 100.0, 100.5, 100.0), CLOUDY);
        assert_eq!(at(&layered, 100.0, 9000.0, 100.0), SUNNY);
        let unnamed = tables(vec![area(8, 0.0, 200.0)], Vec::new());
        assert_eq!(at(&unnamed, 100.0, 0.0, 100.0), ClimateType::NONE);
    }
}
