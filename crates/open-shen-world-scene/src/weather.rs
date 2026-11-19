use std::cmp::Reverse;
use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::SceneAreaWeatherNotify;
use open_shen_resources::{SceneTables, WeatherRow};
use open_shen_types::{SceneId, Vec2, Vec3};
use tracing::debug;

use crate::enter::ScenePresence;
use crate::error::SceneError;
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

/// Official `weather_area_map_` and `closed_weather_area_set_` of one scene.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WeatherAreas {
    /// Height areas, a weather row's `areaID`.
    pub open: BTreeSet<WeatherAreaId>,
    /// A weather row's `weatherAreaId`.
    pub closed: BTreeSet<u32>,
}

impl WeatherAreas {
    /// Official `initWeatherArea` over this state: rows of `scene` it does not name take defaults.
    pub fn init(mut self, tables: &SceneTables, scene: SceneId) -> Self {
        for row in tables.weathers.iter().filter(|row| row.scene_id == scene) {
            let height = WeatherAreaId(row.area_id);
            if self.open.contains(&height) || self.closed.contains(&row.weather_area_id) {
                continue;
            }

            if row.is_default_valid {
                self.open.insert(height);
            } else {
                self.closed.insert(row.weather_area_id);
            }
        }

        self
    }
}

/// The owner's stored state with `init` over it; the defaults with the owner away.
pub fn scene_weather_areas(world: &World, scene: SceneId) -> WeatherAreas {
    let stored = owned_world(world)
        .and_then(|owned| owned.scenes.get(&scene))
        .and_then(|owned| owned.weather_areas.clone())
        .unwrap_or_default();
    let tables = world.resource::<GameData>().0.scene();
    stored.init(tables, scene)
}

/// Official `Scene::addWeatherArea` on the row's scene of the owned world.
pub fn open_weather_area(world: &mut World, area: WeatherAreaId) -> Result<(), SceneError> {
    edit_weather_areas(world, area, |areas, weather_area| {
        if !areas.open.insert(area) {
            return Err(SceneError::WeatherAreaOpen(area));
        }
        areas.closed.remove(&weather_area);
        Ok(())
    })
}

/// Official `Scene::removeWeatherArea`: closes the row's whole weather area, not only its height.
pub fn close_weather_area(world: &mut World, area: WeatherAreaId) -> Result<(), SceneError> {
    edit_weather_areas(world, area, |areas, weather_area| {
        if !areas.open.remove(&area) {
            return Err(SceneError::WeatherAreaNotOpen(area));
        }
        areas.closed.insert(weather_area);
        Ok(())
    })
}

/// `edit` gets the scene's state and the row's `weatherAreaId`; the owner away changes nothing.
fn edit_weather_areas(
    world: &mut World,
    area: WeatherAreaId,
    edit: impl FnOnce(&mut WeatherAreas, u32) -> Result<(), SceneError>,
) -> Result<(), SceneError> {
    let row = world.resource::<GameData>().0.scene().weathers.get(area.0);
    let Some((scene, weather_area)) = row.map(|row| (row.scene_id, row.weather_area_id)) else {
        return Err(SceneError::UnknownWeatherArea(area));
    };
    if owned_world(world).is_none() {
        debug!("weather area {area:?} with the owner away, ignored");
        return Ok(());
    }

    let mut areas = scene_weather_areas(world, scene);
    edit(&mut areas, weather_area)?;

    let mut owned = owned_world_mut(world).expect("the owned world was read above");
    owned.scenes.entry(scene).or_default().weather_areas = Some(areas);
    Ok(())
}

/// The Normal load mesh cell holding a position, corners on x and z.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MeshCell {
    pub low: Vec2,
    pub high: Vec2,
}

/// Official `Scene::findWeatherByPosition` over the scene's `areas`; `NONE` with no open area.
pub fn climate_at(
    tables: &SceneTables,
    scene: SceneId,
    pos: Vec3,
    cell: MeshCell,
    areas: &WeatherAreas,
) -> ClimateType {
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
        let outside = border && !(shape.is_accurate_border && shape.polygon.contains(pos));
        if areas.closed.contains(&area) || outside || !shape.holds_height(pos.y) {
            continue;
        }

        let named = rows_of(area);
        let height_area = named
            .iter()
            .find(|row| ceiling(row) >= pos.y)
            .or(named.last())
            .filter(|row| areas.open.contains(&WeatherAreaId(row.area_id)));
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

    /// With the areas open and closed at scene init.
    fn at(tables: &SceneTables, x: f32, y: f32, z: f32) -> ClimateType {
        let defaults = WeatherAreas::default().init(tables, SCENE);
        at_in(tables, &defaults, x, y, z)
    }

    fn at_in(tables: &SceneTables, areas: &WeatherAreas, x: f32, y: f32, z: f32) -> ClimateType {
        let low = |value: f32| (value / 20.0).floor() * 20.0;
        climate_at(
            tables,
            SCENE,
            Vec3::new(x, y, z),
            cell(low(x), low(z)),
            areas,
        )
    }

    fn areas(open: &[u32], closed: &[u32]) -> WeatherAreas {
        WeatherAreas {
            open: open.iter().copied().map(WeatherAreaId).collect(),
            closed: closed.iter().copied().collect(),
        }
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
            &areas(&[1], &[]),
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

    #[test]
    fn init_opens_valid_height_areas_and_closes_the_rest() {
        let closed = WeatherRow {
            is_default_valid: false,
            ..row(3, 30, "CLIMATE_SUNNY", 1)
        };
        let elsewhere = WeatherRow {
            scene_id: SceneId(5),
            ..row(4, 40, "CLIMATE_SUNNY", 1)
        };
        let rows = vec![
            row(1, 10, "CLIMATE_RAIN", 1),
            row(2, 10, "CLIMATE_RAIN", 1),
            closed,
            elsewhere,
            row(5, 50, "CLIMATE_RAIN", 1),
        ];
        let tables = tables(Vec::new(), rows);

        let fresh = WeatherAreas::default().init(&tables, SCENE);
        assert_eq!(fresh, areas(&[1, 2, 5], &[30]));

        let saved = areas(&[2], &[10, 30]);
        assert_eq!(saved.init(&tables, SCENE), areas(&[2, 5], &[10, 30]));
    }

    #[test]
    fn climate_at_skips_a_closed_weather_area_and_reads_an_opened_one() {
        let shut = WeatherRow {
            is_default_valid: false,
            ..row(2, 2, "CLIMATE_SUNNY", 20)
        };
        let rows = vec![row(1, 1, "CLIMATE_RAIN", 10), shut];
        let tables = tables(vec![area(1, 0.0, 200.0), area(2, 0.0, 200.0)], rows);

        assert_eq!(at(&tables, 100.0, 0.0, 100.0), RAIN);
        assert_eq!(
            at_in(&tables, &areas(&[1, 2], &[]), 100.0, 0.0, 100.0),
            SUNNY
        );
        assert_eq!(
            at_in(&tables, &areas(&[1, 2], &[2]), 100.0, 0.0, 100.0),
            RAIN
        );
    }

    #[test]
    fn a_height_area_not_open_is_climate_none() {
        let capped = WeatherRow {
            max_height: Some(100.0),
            ..row(7, 7, "CLIMATE_RAIN", 20)
        };
        let rows = vec![
            row(1, 1, "CLIMATE_SUNNY", 10),
            capped,
            row(107, 7, "CLIMATE_CLOUDY", 20),
        ];
        let tables = tables(vec![area(1, 0.0, 200.0), area(7, 0.0, 200.0)], rows);
        let lower_shut = areas(&[1, 107], &[]);

        assert_eq!(
            at_in(&tables, &lower_shut, 100.0, 50.0, 100.0),
            ClimateType::NONE
        );
        assert_eq!(at_in(&tables, &lower_shut, 100.0, 150.0, 100.0), CLOUDY);
    }

    #[test]
    fn opening_and_closing_moves_the_owner_scene_weather_areas() {
        let mut harness = testing::harness();
        harness.entered_owner();
        let world = &mut harness.world;
        let rainy = testing::RAINY.0;
        let three = SceneId(3);
        assert_eq!(
            scene_weather_areas(world, three),
            areas(&[], &[rainy + 100])
        );

        let shut = close_weather_area(world, testing::RAINY);
        assert!(matches!(shut, Err(SceneError::WeatherAreaNotOpen(_))));
        open_weather_area(world, testing::RAINY).unwrap();
        assert_eq!(scene_weather_areas(world, three), areas(&[rainy], &[]));
        let again = open_weather_area(world, testing::RAINY);
        assert!(matches!(again, Err(SceneError::WeatherAreaOpen(_))));

        close_weather_area(world, testing::RAINY).unwrap();
        assert_eq!(
            scene_weather_areas(world, three),
            areas(&[], &[rainy + 100])
        );
        let unknown = open_weather_area(world, WeatherAreaId(99));
        assert!(matches!(unknown, Err(SceneError::UnknownWeatherArea(_))));
        let snowy = testing::LOCKED_WORLD_WEATHER.0;
        let untouched = scene_weather_areas(world, testing::LOCKED_WORLD);
        assert_eq!(untouched, areas(&[], &[snowy + 100]));
    }
}
