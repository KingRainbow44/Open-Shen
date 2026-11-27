use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::SceneAreaWeatherNotify;
use open_shen_resources::{SceneTables, WeatherRow};
use open_shen_types::{SceneId, SceneType, Vec2, Vec3};
use tracing::debug;

use crate::enter::{Entering, ScenePresence};
use crate::error::SceneError;
use crate::forecast::{AreaForecast, Refresh, refresh_weather_areas};
use crate::ids::WeatherAreaId;
use crate::location::PlayerLocation;
use crate::scene::scene_entity;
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

    /// Keep in order: the position is the code; the last is the 7.2 client's.
    const NAMES: [&str; 9] = [
        "CLIMATE_NONE",
        "CLIMATE_SUNNY",
        "CLIMATE_CLOUDY",
        "CLIMATE_RAIN",
        "CLIMATE_THUNDERSTORM",
        "CLIMATE_SNOW",
        "CLIMATE_MIST",
        "CLIMATE_DESERT",
        "CLIMATE_VOLCANO_OUTSIDE",
    ];

    pub fn from_name(name: &str) -> Option<Self> {
        (0..)
            .zip(Self::NAMES)
            .find(|(_, known)| *known == name)
            .map(|(code, _)| Self(code))
    }

    /// The official name, `None` for a code past `CLIMATE_VOLCANO_OUTSIDE`.
    pub fn name(self) -> Option<&'static str> {
        Self::NAMES.get(self.0 as usize).copied()
    }
}

/// The open height area the player stands in (official `weather_area_wtr_`); runtime only.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PlayerWeather {
    /// 0 outside every open area.
    pub area: WeatherAreaId,
    pub climate: ClimateType,
    /// Official `prev_weather_area_id_`: the last `weatherAreaId` entered, kept after leaving it.
    pub prev: u32,
}

/// Official `check_climate_position_`: where the player's weather area was last looked up.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct ClimateCheck(pub Vec3);

pub type WeatherCellFn = fn(&World, SceneId, Vec2) -> Option<MeshCell>;

/// The scene script's Normal mesh cell of a position; the crate loading scene scripts installs it.
#[derive(Resource, Default)]
pub struct WeatherCells(pub Option<WeatherCellFn>);

/// A spawned scene's weather areas when it is no world or room scene, which official never saves.
#[derive(Component, Clone, Debug, Default)]
pub struct SceneWeather(pub WeatherAreas);

/// Official GM `WEATHER`'s climate on a height area, in place of its default; runtime only.
#[derive(Resource, Default)]
pub struct ForcedClimates(pub HashMap<WeatherAreaId, ClimateType>);

/// Official `WeatherArea`'s `ability_climate_type_` and `trans_duration_`; runtime only.
#[derive(Resource, Default)]
pub struct AbilityClimates(pub HashMap<WeatherAreaId, AbilityClimate>);

/// What `ChangeEnviroWeather` left on a height area; `NONE` shows the area's own climate.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AbilityClimate {
    pub climate: ClimateType,
    pub trans_duration_s: f32,
}

/// Official looks the weather area up with the climate meter, once a second.
pub(crate) const WEATHER_CHECK_PERIOD: Duration = Duration::from_secs(1);

/// Official `SceneAllWeatherInfoBin` of one scene: its weather and climate area state.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WeatherAreas {
    /// Height areas, a weather row's `areaID`.
    pub open: BTreeSet<WeatherAreaId>,
    /// A weather row's `weatherAreaId`.
    pub closed: BTreeSet<u32>,
    /// Official `climate_area_map_`: a climate area's type in place of its config's.
    pub climate_types: BTreeMap<u32, u32>,
    /// Official `closed_climate_area_set_`.
    pub closed_climates: BTreeSet<u32>,
    /// Open height areas a forecast refresh rolled; one never rolled reads its default.
    pub forecasts: BTreeMap<WeatherAreaId, AreaForecast>,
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

/// The scene's stored state, else what `init` gives a fresh scene; a room inits none.
pub fn scene_weather_areas(world: &World, scene: SceneId) -> WeatherAreas {
    if let Some(stored) = stored_weather_areas(world, scene) {
        return stored;
    }
    if scene_type(world, scene) == Some(SceneType::Room) {
        return WeatherAreas::default();
    }

    let tables = world.resource::<GameData>().0.scene();
    WeatherAreas::default().init(tables, scene)
}

/// Official `initWeatherArea` over the saved state, then each area's refresh; a room has none.
pub(crate) fn init_scene_weather(world: &mut World, scene: SceneId) {
    if scene_type(world, scene) == Some(SceneType::Room) {
        return;
    }

    if let Some(stored) = stored_weather_areas(world, scene) {
        let tables = world.resource::<GameData>().0.scene();
        let inited = stored.clone().init(tables, scene);
        if inited != stored {
            store_weather_areas(world, scene, inited);
        }
    }

    let open: Vec<WeatherAreaId> = scene_weather_areas(world, scene).open.into_iter().collect();
    refresh_weather_areas(world, scene, &open, Refresh::Init);
}

/// Official `Scene::addWeatherArea`, then `onAddWeather` for every player in the scene.
pub fn open_weather_area(
    world: &mut World,
    scene: SceneId,
    area: WeatherAreaId,
) -> Result<(), SceneError> {
    let weather_area = weather_area_id(world, area)?;
    let mut areas = scene_weather_areas(world, scene);
    if !areas.open.insert(area) {
        return Err(SceneError::WeatherAreaOpen(area));
    }
    areas.closed.remove(&weather_area);
    store_weather_areas(world, scene, areas);
    refresh_weather_areas(world, scene, &[area], Refresh::Init);

    for player in players_in(world, scene) {
        refresh_weather(world, player, None);
    }

    Ok(())
}

/// Official `Scene::removeWeatherArea`: the area closes, drops its GM climate, players look again.
pub fn close_weather_area(
    world: &mut World,
    scene: SceneId,
    area: WeatherAreaId,
) -> Result<(), SceneError> {
    let mut areas = scene_weather_areas(world, scene);
    if !areas.open.remove(&area) {
        return Err(SceneError::WeatherAreaNotOpen(area));
    }
    let weather_area = weather_area_id(world, area)?;
    areas.closed.insert(weather_area);
    areas.forecasts.remove(&area);
    store_weather_areas(world, scene, areas);

    if let Some(mut forced) = world.get_resource_mut::<ForcedClimates>() {
        forced.0.remove(&area);
    }
    if let Some(mut ability) = world.get_resource_mut::<AbilityClimates>() {
        ability.0.remove(&area);
    }

    let standing = players_in(world, scene).into_iter().filter(|&player| {
        world
            .get::<PlayerWeather>(player)
            .is_some_and(|weather| weather.area == area)
    });
    for player in standing.collect::<Vec<_>>() {
        let prev = previous_area(world, player);
        refresh_weather(world, player, prev);
    }

    Ok(())
}

/// Official `ScriptLib::EnterWeatherArea`: `player` takes `area`, wherever it stands, if open.
pub fn enter_weather_area(
    world: &mut World,
    scene: SceneId,
    player: Entity,
    area: WeatherAreaId,
) -> Result<(), SceneError> {
    if !scene_weather_areas(world, scene).open.contains(&area) {
        return Err(SceneError::WeatherAreaNotOpen(area));
    }

    update_current_weather(world, player, Some(area));
    Ok(())
}

fn weather_area_id(world: &World, area: WeatherAreaId) -> Result<u32, SceneError> {
    let row = world.resource::<GameData>().0.scene().weathers.get(area.0);
    row.map(|row| row.weather_area_id)
        .ok_or(SceneError::UnknownWeatherArea(area))
}

pub(crate) fn scene_type(world: &World, scene: SceneId) -> Option<SceneType> {
    let row = world.resource::<GameData>().0.scene().scenes.get(scene)?;
    Some(row.scene_type)
}

/// Official `isPlayerScene`: the world and room scenes the owned world saves.
fn is_player_scene(world: &World, scene: SceneId) -> bool {
    matches!(
        scene_type(world, scene),
        Some(SceneType::World | SceneType::Room)
    )
}

fn stored_weather_areas(world: &World, scene: SceneId) -> Option<WeatherAreas> {
    if is_player_scene(world, scene) {
        let owned = owned_world(world)?.scenes.get(&scene)?;
        return owned.weather_areas.clone();
    }

    let root = scene_entity(world, scene)?;
    world
        .get::<SceneWeather>(root)
        .map(|weather| weather.0.clone())
}

/// A world or room scene with the owner away, or another scene not spawned, keeps nothing.
pub(crate) fn store_weather_areas(world: &mut World, scene: SceneId, areas: WeatherAreas) {
    if is_player_scene(world, scene) {
        let Some(mut owned) = owned_world_mut(world) else {
            debug!("weather areas of scene {scene} with the owner away, dropped");
            return;
        };
        owned.scenes.entry(scene).or_default().weather_areas = Some(areas);
        return;
    }

    let Some(root) = scene_entity(world, scene) else {
        debug!("weather areas of scene {scene}, which is not spawned, dropped");
        return;
    };
    world.entity_mut(root).insert(SceneWeather(areas));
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
    forced: Option<&ForcedClimates>,
) -> ClimateType {
    weather_area_at(tables, scene, pos, cell, areas, None)
        .map_or(ClimateType::NONE, |row| row_climate(row, areas, forced))
}

/// Official `findWeatherAreaByPosition`: the open height area's row; a plain area in a border
/// cell matches only as `prev`.
pub fn weather_area_at<'t>(
    tables: &'t SceneTables,
    scene: SceneId,
    pos: Vec3,
    cell: MeshCell,
    areas: &WeatherAreas,
    prev: Option<u32>,
) -> Option<&'t WeatherRow> {
    let shapes = tables.weather_areas.get(&scene)?;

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
        let matched = if shape.is_accurate_border {
            shape.polygon.contains(pos)
        } else {
            prev == Some(area)
        };
        let outside = border && !matched;
        if areas.closed.contains(&area) || outside || !shape.holds_height(pos.y) {
            continue;
        }

        let named = rows_of(area);
        return named
            .iter()
            .find(|row| ceiling(row) >= pos.y)
            .or(named.last())
            .copied()
            .filter(|row| areas.open.contains(&WeatherAreaId(row.area_id)));
    }

    None
}

/// Official `max_height`, `f32::MAX` when unset.
fn ceiling(row: &WeatherRow) -> f32 {
    row.max_height.unwrap_or(f32::MAX)
}

pub(crate) fn default_climate(row: &WeatherRow) -> ClimateType {
    ClimateType::from_name(&row.default_climate).unwrap_or_else(|| {
        debug!("climate {} has no known code", row.default_climate);
        ClimateType::NONE
    })
}

/// Official `playerEnter`: the area at the arrival point, with no previous area.
pub(crate) fn enter_weather(world: &mut World, player: Entity) {
    refresh_weather(world, player, None);
}

/// Official `playerLeave`.
pub(crate) fn leave_weather(world: &mut World, player: Entity) {
    update_current_weather(world, player, None);
}

/// Official `updateClimateMeter`'s weather half, for each player in a scene and not entering.
pub(crate) fn check_weather(world: &mut World, _: Fired) {
    let mut players = world.query_filtered::<(
        Entity,
        &ScenePresence,
        &PlayerLocation,
        Option<&ClimateCheck>,
    ), Without<Entering>>();
    let due: Vec<(Entity, SceneId, Vec3)> = players
        .iter(world)
        .filter_map(|(player, presence, location, last)| {
            let check = next_check(last.map(|check| check.0), location.pos)?;
            Some((player, presence.scene_id, check))
        })
        .collect();

    for (player, scene, check) in due {
        world.entity_mut(player).insert(ClimateCheck(check));
        let prev = previous_area(world, player);
        let area = area_at(world, scene, check, prev);
        update_current_weather(world, player, area);
    }
}

/// Official moves x and z past 0.5 m on the plane, y past 10 m; None when neither moved.
pub fn next_check(last: Option<Vec3>, pos: Vec3) -> Option<Vec3> {
    let Some(mut check) = last else {
        return Some(pos);
    };
    let plane = Vec2::new(pos.x - check.x, pos.z - check.z).length();
    let moved_flat = plane > 0.5;
    let moved_up = (pos.y - check.y).abs() > 10.0;
    if moved_flat {
        check.x = pos.x;
        check.z = pos.z;
    }
    if moved_up {
        check.y = pos.y;
    }

    (moved_flat || moved_up).then_some(check)
}

pub(crate) fn players_in(world: &mut World, scene: SceneId) -> Vec<Entity> {
    let mut players = world.query::<(Entity, &ScenePresence)>();
    players
        .iter(world)
        .filter(|(_, presence)| presence.scene_id == scene)
        .map(|(player, _)| player)
        .collect()
}

fn previous_area(world: &World, player: Entity) -> Option<u32> {
    let prev = world.get::<PlayerWeather>(player)?.prev;
    (prev != 0).then_some(prev)
}

fn refresh_weather(world: &mut World, player: Entity, prev: Option<u32>) {
    let scene = world.get::<ScenePresence>(player).map(|at| at.scene_id);
    let pos = world
        .get::<PlayerLocation>(player)
        .map(|location| location.pos);
    let area = scene
        .zip(pos)
        .and_then(|(scene, pos)| area_at(world, scene, pos, prev));
    update_current_weather(world, player, area);
}

/// Official `findWeatherAreaByPosition`; none without a mesh cell there.
fn area_at(world: &World, scene: SceneId, pos: Vec3, prev: Option<u32>) -> Option<WeatherAreaId> {
    let cell_of = world.get_resource::<WeatherCells>()?.0?;
    let cell = cell_of(world, scene, Vec2::new(pos.x, pos.z))?;
    let tables = world.resource::<GameData>().0.scene();
    let areas = scene_weather_areas(world, scene);
    let row = weather_area_at(tables, scene, pos, cell, &areas, prev)?;

    Some(WeatherAreaId(row.area_id))
}

/// Official `updateCurrentWeatherArea`: a change notifies the player while it is in a scene.
fn update_current_weather(world: &mut World, player: Entity, area: Option<WeatherAreaId>) {
    let current = world
        .get::<PlayerWeather>(player)
        .copied()
        .unwrap_or_default();
    let area = area.unwrap_or_default();
    if current.area == area {
        return;
    }

    let row_scene = world
        .resource::<GameData>()
        .0
        .scene()
        .weathers
        .get(area.0)
        .map(|row| row.scene_id);
    if let Some(scene) = row_scene {
        refresh_weather_areas(world, scene, &[area], Refresh::Enter);
    }

    let row = world.resource::<GameData>().0.scene().weathers.get(area.0);
    let weather = PlayerWeather {
        area,
        climate: area_climate(world, area),
        prev: row.map_or(current.prev, |row| row.weather_area_id),
    };
    world.entity_mut(player).insert(weather);
    notify_weather(world, player);
}

/// Official `getCurClimateType`: the ability's climate, else the forced, rolled or default one.
fn area_climate(world: &World, area: WeatherAreaId) -> ClimateType {
    let ability = world
        .get_resource::<AbilityClimates>()
        .and_then(|held| held.0.get(&area))
        .map(|held| held.climate);
    if let Some(climate) = ability.filter(|&climate| climate != ClimateType::NONE) {
        return climate;
    }

    let Some(row) = world.resource::<GameData>().0.scene().weathers.get(area.0) else {
        return ClimateType::NONE;
    };
    let areas = scene_weather_areas(world, row.scene_id);
    let forced = world.get_resource::<ForcedClimates>();
    row_climate(row, &areas, forced)
}

/// The forced climate, else the rolled one, else the row's default.
pub(crate) fn row_climate(
    row: &WeatherRow,
    areas: &WeatherAreas,
    forced: Option<&ForcedClimates>,
) -> ClimateType {
    let area = WeatherAreaId(row.area_id);
    if let Some(&climate) = forced.and_then(|forced| forced.0.get(&area)) {
        return climate;
    }

    areas
        .forecasts
        .get(&area)
        .map_or_else(|| default_climate(row), |rolled| rolled.climate)
}

fn notify_weather(world: &mut World, player: Entity) {
    let uid = world.get::<PlayerUid>(player).map(|uid| uid.0);
    let (Some(uid), true) = (uid, world.get::<ScenePresence>(player).is_some()) else {
        return;
    };
    let notify = weather_notify(world, player);
    send(world, Recipient::Player(uid), notify);
}

/// Official GM `WEATHER` on the player's height area; `None` clears, and no area returns `None`.
pub fn force_climate(
    world: &mut World,
    player: Entity,
    climate: Option<ClimateType>,
) -> Option<WeatherAreaId> {
    let area = world.get::<PlayerWeather>(player)?.area;
    if area == WeatherAreaId::default() {
        return None;
    }

    let mut forced = world.get_resource_or_init::<ForcedClimates>();
    match climate {
        Some(climate) => forced.0.insert(area, climate),
        None => forced.0.remove(&area),
    };
    retune_standing(world, area);

    Some(area)
}

/// Official `notifyWeatherToPlayers` after an area's climate changed.
pub(crate) fn retune_standing(world: &mut World, area: WeatherAreaId) {
    for player in set_standing_climate(world, area) {
        notify_weather(world, player);
    }
}

/// The area's climate onto each player standing in it, who are returned; nothing is sent.
pub(crate) fn set_standing_climate(world: &mut World, area: WeatherAreaId) -> Vec<Entity> {
    let climate = area_climate(world, area);

    let mut players = world.query::<(Entity, &mut PlayerWeather)>();
    let mut standing = Vec::new();
    for (player, mut weather) in players.iter_mut(world) {
        if weather.area == area {
            weather.climate = climate;
            standing.push(player);
        }
    }

    standing
}

/// Official `changeEnviroWeatherHander`'s tail on an open height area, then its players' notifies.
pub fn set_ability_climate(
    world: &mut World,
    scene: SceneId,
    area: WeatherAreaId,
    ability: AbilityClimate,
) -> Result<(), SceneError> {
    if !scene_weather_areas(world, scene).open.contains(&area) {
        return Err(SceneError::WeatherAreaNotOpen(area));
    }

    let mut held = world.get_resource_or_init::<AbilityClimates>();
    held.0.insert(area, ability);
    retune_standing(world, area);
    Ok(())
}

/// Official `Scene::findWeatherAreaByPosition` with no previous area.
pub fn weather_area_by_position(world: &World, scene: SceneId, pos: Vec3) -> Option<WeatherAreaId> {
    area_at(world, scene, pos, None)
}

/// The owner's `IS_WEATHER_LOCKED` mirror, which official reads only in the forecast refresh.
pub fn lock_weather(world: &mut World, lock: WeatherLock) {
    let Some(mut owned) = owned_world_mut(world) else {
        debug!("weather lock {lock:?} with the owner away, ignored");
        return;
    };
    owned.weather_lock = lock;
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
    let trans_duration = world
        .get_resource::<AbilityClimates>()
        .and_then(|held| held.0.get(&weather.area))
        .map_or(0.0, |held| held.trans_duration_s);
    SceneAreaWeatherNotify {
        weather_area_id: weather.area.0,
        climate_type: weather.climate.0,
        trans_duration,
        ..SceneAreaWeatherNotify::default()
    }
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{AreaPolygon, Table, WeatherAreaShape, WeatherAreaShapes};

    use open_shen_proto::game::MotionState;
    use open_shen_types::UnixMillis;

    use super::*;
    use crate::enter::{TransferDest, TransferReason};
    use crate::kind::SceneKind;
    use crate::team::current_avatar;
    use crate::testing;

    /// The open and closed sets alone; `forecast.rs` covers the forecasts.
    fn sets(world: &World, scene: SceneId) -> WeatherAreas {
        WeatherAreas {
            forecasts: BTreeMap::new(),
            ..scene_weather_areas(world, scene)
        }
    }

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
        assert_eq!(
            ClimateType::from_name("CLIMATE_VOLCANO_OUTSIDE"),
            Some(ClimateType(8))
        );
        assert_eq!(ClimateType::from_name("CLIMATE_LATER"), None);
        assert_eq!(ClimateType(4).name(), Some("CLIMATE_THUNDERSTORM"));
        assert_eq!(ClimateType(9).name(), None);
    }

    fn fire_check(harness: &mut testing::Harness) -> WeatherAreaId {
        let now = harness.world.resource::<WallClock>().now().0;
        let later = UnixMillis(now + WEATHER_CHECK_PERIOD.as_millis() as u64);
        harness.world.resource_mut::<WallClock>().set(later);
        fire_due(&mut harness.world, &mut |_| {});
        let owner = harness.player(harness.owner);
        harness.world.get::<PlayerWeather>(owner).unwrap().area
    }

    #[test]
    fn opening_and_closing_moves_the_players_standing_in_the_area() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        harness.clear_sent();

        open_weather_area(&mut harness.world, SceneId(3), testing::RAINY).unwrap();
        let rainy = PlayerWeather {
            area: testing::RAINY,
            climate: ClimateType(3),
            prev: testing::RAINY.0 + 100,
        };
        assert_eq!(harness.world.get::<PlayerWeather>(owner), Some(&rainy));
        assert_eq!(sent_weather(&mut harness), [(testing::RAINY.0, 3, 0)]);

        force_climate(&mut harness.world, owner, Some(ClimateType(5)));
        harness.clear_sent();

        close_weather_area(&mut harness.world, SceneId(3), testing::RAINY).unwrap();
        let outside = PlayerWeather {
            prev: rainy.prev,
            ..PlayerWeather::default()
        };
        assert_eq!(harness.world.get::<PlayerWeather>(owner), Some(&outside));
        assert_eq!(sent_weather(&mut harness), [(0, 0, 0)]);

        open_weather_area(&mut harness.world, SceneId(3), testing::RAINY).unwrap();
        assert_eq!(harness.world.get::<PlayerWeather>(owner), Some(&rainy));
        assert_eq!(sent_weather(&mut harness), [(testing::RAINY.0, 3, 0)]);
    }

    #[test]
    fn moving_rechecks_past_half_a_metre_or_ten_metres_up() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        let avatar = current_avatar(&harness.world, owner).unwrap();
        open_weather_area(&mut harness.world, SceneId(3), testing::RAINY).unwrap();
        let top = testing::RAINY_TOP;
        let walk_to = |harness: &mut testing::Harness, x: f32, y: f32| {
            harness.walk(
                harness.owner,
                avatar,
                Vec3::new(x, y, 3.0),
                MotionState::WALK,
            );
            fire_check(harness)
        };

        assert_eq!(walk_to(&mut harness, 1.0, top - 5.0), testing::RAINY);
        assert_eq!(walk_to(&mut harness, 1.0, top + 2.0), testing::RAINY);
        assert_eq!(walk_to(&mut harness, 1.0, top + 6.0), WeatherAreaId(0));
        assert_eq!(walk_to(&mut harness, 1.4, top - 5.0), testing::RAINY);
        assert_eq!(walk_to(&mut harness, 150.0, top - 5.0), WeatherAreaId(0));
    }

    #[test]
    fn a_forced_climate_holds_through_leaving_the_area_until_cleared() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        let avatar = current_avatar(&harness.world, owner).unwrap();
        open_weather_area(&mut harness.world, SceneId(3), testing::RAINY).unwrap();
        harness.clear_sent();
        let climate = |harness: &testing::Harness| {
            let weather = harness.world.get::<PlayerWeather>(owner).unwrap();
            (weather.area, weather.climate)
        };
        let snow = ClimateType(5);

        let forced = force_climate(&mut harness.world, owner, Some(snow));
        assert_eq!(forced, Some(testing::RAINY));
        assert_eq!(climate(&harness), (testing::RAINY, snow));
        assert_eq!(sent_weather(&mut harness), [(testing::RAINY.0, 5, 0)]);

        let top = testing::RAINY_TOP;
        for (x, area) in [(150.0, WeatherAreaId(0)), (1.0, testing::RAINY)] {
            let to = Vec3::new(x, top - 5.0, 3.0);
            harness.walk(harness.owner, avatar, to, MotionState::WALK);
            assert_eq!(fire_check(&mut harness), area);
        }
        assert_eq!(climate(&harness), (testing::RAINY, snow));
        let back = [(0, 0, 0), (testing::RAINY.0, 5, 0)];
        assert_eq!(sent_weather(&mut harness), back);

        let cleared = force_climate(&mut harness.world, owner, None);
        assert_eq!(cleared, Some(testing::RAINY));
        assert_eq!(climate(&harness), (testing::RAINY, ClimateType(3)));
        assert_eq!(sent_weather(&mut harness), [(testing::RAINY.0, 3, 0)]);
    }

    #[test]
    fn forcing_a_climate_outside_every_weather_area_changes_nothing() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        harness.clear_sent();

        let forced = force_climate(&mut harness.world, owner, Some(ClimateType(3)));

        assert_eq!(forced, None);
        let forced = harness.world.get_resource::<ForcedClimates>();
        assert!(forced.is_none_or(|forced| forced.0.is_empty()));
        assert_eq!(sent_weather(&mut harness), []);
    }

    #[test]
    fn entering_and_leaving_a_scene_take_and_drop_the_weather_area() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        open_weather_area(&mut harness.world, SceneId(3), testing::RAINY).unwrap();
        harness.clear_sent();
        let to = |scene_id, pos| TransferDest::Pos {
            scene_id,
            pos,
            rot: None,
        };

        harness.transfer(
            owner,
            to(testing::LOCKED_WORLD, Vec3::ZERO),
            TransferReason::Gm,
        );
        assert_eq!(sent_weather(&mut harness), [(0, 0, 0), (0, 0, 0)]);
        let back = to(SceneId(3), Vec3::new(1.0, 2.0, 3.0));
        harness.transfer(owner, back, TransferReason::Gm);
        let rainy = (testing::RAINY.0, 3, 0);
        assert_eq!(sent_weather(&mut harness), [rainy, rainy]);
    }

    #[test]
    fn a_dungeon_keeps_its_weather_areas_on_the_scene() {
        let mut harness = testing::harness();
        harness.entered_owner();
        let area = testing::DUNGEON_WEATHER;
        let closed = areas(&[], &[area.0 + 100]);

        open_weather_area(&mut harness.world, testing::DUNGEON, area).unwrap();
        assert_eq!(sets(&harness.world, testing::DUNGEON), closed);
        let scene = harness.scene(testing::DUNGEON, SceneKind::Dungeon);
        open_weather_area(&mut harness.world, testing::DUNGEON, area).unwrap();

        let opened = areas(&[area.0], &[]);
        assert_eq!(sets(&harness.world, testing::DUNGEON), opened);
        assert!(harness.world.get::<SceneWeather>(scene).is_some());
        let owned = owned_world(&harness.world).unwrap();
        let saved = owned.scenes.get(&testing::DUNGEON);
        assert!(saved.is_none_or(|scene| scene.weather_areas.is_none()));
    }

    #[test]
    fn opening_one_height_area_of_a_shut_weather_area_keeps_it_open() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();

        open_weather_area(&mut harness.world, SceneId(3), testing::RAINY).unwrap();

        let opened = areas(&[testing::RAINY.0], &[]);
        assert_eq!(sets(&harness.world, SceneId(3)), opened);
        let weather = harness.world.get::<PlayerWeather>(owner).unwrap();
        assert_eq!(weather.area, testing::RAINY);
    }

    #[test]
    fn entering_a_weather_area_needs_it_open_and_ignores_position() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        let avatar = current_avatar(&harness.world, owner).unwrap();
        let away = Vec3::new(150.0, 2.0, 3.0);
        harness.walk(harness.owner, avatar, away, MotionState::WALK);

        let shut = enter_weather_area(&mut harness.world, SceneId(3), owner, testing::RAINY);
        assert!(matches!(shut, Err(SceneError::WeatherAreaNotOpen(_))));
        open_weather_area(&mut harness.world, SceneId(3), testing::RAINY).unwrap();
        harness.clear_sent();
        enter_weather_area(&mut harness.world, SceneId(3), owner, testing::RAINY).unwrap();

        let weather = harness.world.get::<PlayerWeather>(owner).unwrap();
        assert_eq!(weather.area, testing::RAINY);
        assert_eq!(sent_weather(&mut harness), [(testing::RAINY.0, 3, 0)]);
    }

    #[test]
    fn a_saved_world_scene_takes_init_once_when_it_spawns() {
        let mut harness = testing::harness();
        harness.entered_owner();
        let saved = &mut owned_world_mut(&mut harness.world).unwrap().scenes;
        saved
            .entry(testing::LOCKED_WORLD)
            .or_default()
            .weather_areas = Some(WeatherAreas::default());
        let before = scene_weather_areas(&harness.world, testing::LOCKED_WORLD);
        assert_eq!(before, WeatherAreas::default());

        harness.scene(testing::LOCKED_WORLD, SceneKind::BigWorld);

        let snowy = testing::LOCKED_WORLD_WEATHER.0 + 100;
        let after = scene_weather_areas(&harness.world, testing::LOCKED_WORLD);
        assert_eq!(after, areas(&[], &[snowy]));
    }

    #[test]
    fn a_room_scene_inits_no_weather_areas() {
        let mut harness = testing::harness();
        harness.entered_owner();
        let saved = &mut owned_world_mut(&mut harness.world).unwrap().scenes;
        saved.entry(testing::ROOM).or_default().weather_areas = Some(WeatherAreas::default());

        harness.scene(testing::ROOM, SceneKind::Room);

        let room = scene_weather_areas(&harness.world, testing::ROOM);
        assert_eq!(room, WeatherAreas::default());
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
            None,
        )
    }

    fn areas(open: &[u32], closed: &[u32]) -> WeatherAreas {
        WeatherAreas {
            open: open.iter().copied().map(WeatherAreaId).collect(),
            closed: closed.iter().copied().collect(),
            ..WeatherAreas::default()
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
            None,
        );
        assert_eq!(other, ClimateType::NONE);
    }

    #[test]
    fn a_forced_climate_replaces_the_default_of_its_height_area_only() {
        let areas_ = vec![area(1, 0.0, 100.0), area(2, 100.0, 200.0)];
        let rows = vec![row(1, 1, "CLIMATE_SUNNY", 1), row(2, 2, "CLIMATE_SUNNY", 1)];
        let tables = tables(areas_, rows);
        let defaults = WeatherAreas::default().init(&tables, SCENE);
        let forced = ForcedClimates([(WeatherAreaId(1), RAIN)].into());
        let forced_at = |at: f32| {
            let low = (at / 20.0).floor() * 20.0;
            let (pos, cell) = (Vec3::new(at, 0.0, at), cell(low, low));
            climate_at(&tables, SCENE, pos, cell, &defaults, Some(&forced))
        };

        assert_eq!(forced_at(50.0), RAIN);
        assert_eq!(forced_at(150.0), SUNNY);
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
    fn a_border_cell_matches_a_plain_area_only_as_the_previous_one() {
        let areas_ = vec![area(1, 0.0, 105.0), area(3, 0.0, 400.0)];
        let rows = vec![
            row(1, 1, "CLIMATE_RAIN", 30),
            row(3, 3, "CLIMATE_CLOUDY", 10),
        ];
        let tables = tables(areas_, rows);
        let defaults = WeatherAreas::default().init(&tables, SCENE);
        let found = |prev| {
            let pos = Vec3::new(102.0, 0.0, 50.0);
            weather_area_at(&tables, SCENE, pos, cell(100.0, 40.0), &defaults, prev)
                .map(|row| row.area_id)
        };

        assert_eq!(found(None), Some(3));
        assert_eq!(found(Some(1)), Some(1));
        assert_eq!(found(Some(3)), Some(3));
    }

    #[test]
    fn opening_and_closing_moves_the_owner_scene_weather_areas() {
        let mut harness = testing::harness();
        harness.entered_owner();
        let world = &mut harness.world;
        let rainy = testing::RAINY.0;
        let three = SceneId(3);
        assert_eq!(sets(world, three), areas(&[], &[rainy + 100]));

        let shut = close_weather_area(world, three, testing::RAINY);
        assert!(matches!(shut, Err(SceneError::WeatherAreaNotOpen(_))));
        open_weather_area(world, three, testing::RAINY).unwrap();
        assert_eq!(sets(world, three), areas(&[rainy], &[]));
        let again = open_weather_area(world, three, testing::RAINY);
        assert!(matches!(again, Err(SceneError::WeatherAreaOpen(_))));

        close_weather_area(world, three, testing::RAINY).unwrap();
        assert_eq!(sets(world, three), areas(&[], &[rainy + 100]));
        let unknown = open_weather_area(world, three, WeatherAreaId(99));
        assert!(matches!(unknown, Err(SceneError::UnknownWeatherArea(_))));
        let snowy = testing::LOCKED_WORLD_WEATHER.0;
        let untouched = sets(world, testing::LOCKED_WORLD);
        assert_eq!(untouched, areas(&[], &[snowy + 100]));
    }

    fn sent_transitions(harness: &mut testing::Harness) -> Vec<(u32, u32, f32)> {
        harness
            .sent::<SceneAreaWeatherNotify>()
            .into_iter()
            .map(|(_, notify)| {
                let area = notify.weather_area_id;
                (area, notify.climate_type, notify.trans_duration)
            })
            .collect()
    }

    #[test]
    fn an_ability_climate_wins_over_the_default_and_keeps_its_transition() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        open_weather_area(&mut harness.world, SceneId(3), testing::RAINY).unwrap();
        harness.clear_sent();
        let snow = AbilityClimate {
            climate: ClimateType(5),
            trans_duration_s: 2.0,
        };
        let own = AbilityClimate {
            climate: ClimateType::NONE,
            trans_duration_s: 3.0,
        };

        set_ability_climate(&mut harness.world, SceneId(3), testing::RAINY, snow).unwrap();
        let weather = *harness.world.get::<PlayerWeather>(owner).unwrap();
        assert_eq!(weather.climate, ClimateType(5));
        assert_eq!(sent_transitions(&mut harness), [(testing::RAINY.0, 5, 2.0)]);
        set_ability_climate(&mut harness.world, SceneId(3), testing::RAINY, own).unwrap();

        let weather = *harness.world.get::<PlayerWeather>(owner).unwrap();
        assert_eq!(weather.climate, ClimateType(3));
        assert_eq!(sent_transitions(&mut harness), [(testing::RAINY.0, 3, 3.0)]);
    }

    #[test]
    fn an_ability_climate_needs_an_open_area_and_closing_drops_it() {
        let mut harness = testing::harness();
        harness.entered_owner();
        let snow = AbilityClimate {
            climate: ClimateType(5),
            trans_duration_s: 2.0,
        };

        let closed = set_ability_climate(&mut harness.world, SceneId(3), testing::RAINY, snow);
        assert!(matches!(closed, Err(SceneError::WeatherAreaNotOpen(_))));
        open_weather_area(&mut harness.world, SceneId(3), testing::RAINY).unwrap();
        set_ability_climate(&mut harness.world, SceneId(3), testing::RAINY, snow).unwrap();
        close_weather_area(&mut harness.world, SceneId(3), testing::RAINY).unwrap();

        let held = harness.world.resource::<AbilityClimates>();
        assert!(held.0.is_empty());
    }

    #[test]
    fn the_area_by_position_is_the_open_height_area_there() {
        let mut harness = testing::harness();
        harness.entered_owner();
        let inside = Vec3::new(1.0, testing::RAINY_TOP - 5.0, 3.0);
        let outside = Vec3::new(150.0, testing::RAINY_TOP - 5.0, 3.0);

        let before = weather_area_by_position(&harness.world, SceneId(3), inside);
        open_weather_area(&mut harness.world, SceneId(3), testing::RAINY).unwrap();
        let world = &harness.world;

        assert_eq!(before, None);
        assert_eq!(
            weather_area_by_position(world, SceneId(3), inside),
            Some(testing::RAINY)
        );
        assert_eq!(weather_area_by_position(world, SceneId(3), outside), None);
    }
}
