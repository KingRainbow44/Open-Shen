//! Official `WeatherArea::refreshWeatherArea`: a height area's climate rolled from its template.

use std::collections::{BTreeSet, VecDeque};

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{SceneWeatherForcastReq, SceneWeatherForcastRsp};
use open_shen_resources::{ConstValues, SceneTables, WeatherRow};
use open_shen_types::{Retcode, SceneId, SceneType};
use tracing::debug;

use crate::events::WeatherChanged;
use crate::ids::WeatherAreaId;
use crate::scene::scene_entity;
use crate::time::game_minutes;
use crate::weather::{
    ClimateType, ForcedClimates, PlayerWeather, WeatherAreas, WeatherLock, default_climate,
    players_in, retune_standing, row_climate, scene_type, scene_weather_areas,
    set_standing_climate, store_weather_areas,
};
use crate::world::{WorldState, owned_world};

const WEATHER_INTERVAL: &str = "CONST_VALUE_WEATHER_INTERVAL";

/// Official `getWeatherForcastNum`, an inline 3.4 getter never recovered; AGS-GC uses 12.
pub(crate) const FORECAST_COUNT: usize = 12;

/// Official `getGameHourSeconds`: game time counts minutes.
const GAME_HOUR_MINUTES: f32 = 60.0;

/// Official `WeatherArea`'s rolled state, for a row without `isUseDefault`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AreaForecast {
    pub climate: ClimateType,
    /// Game minutes; 0 before the first refresh.
    pub next_climate_time: u64,
    pub forecast: VecDeque<ClimateType>,
}

/// Official `RefreshWeatherType`: `Hour` alone notifies, `Hour` and `Enter` move env animals.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Refresh {
    Hour,
    Enter,
    Query,
    Init,
}

/// Official `refreshWeatherArea` past its lock and owner checks, `interval` in game minutes.
pub(crate) fn roll(
    state: &mut AreaForecast,
    row: &WeatherRow,
    tables: &SceneTables,
    game_time: u64,
    interval: u64,
    rng: &mut WorldRng,
) {
    let next_change = interval - game_time % interval + game_time;
    if game_time < state.next_climate_time {
        if state.next_climate_time > next_change {
            debug!(
                "weather area {}: clock set back to {game_time}",
                row.area_id
            );
            state.next_climate_time = next_change;
        }
        return;
    }

    while state.next_climate_time < next_change {
        let Some(climate) = state.forecast.pop_front() else {
            break;
        };
        state.climate = climate;
        state.next_climate_time += interval;
    }

    if state.next_climate_time < next_change {
        state.climate = if state.next_climate_time == 0 {
            default_climate(row)
        } else {
            rand_next_weather(tables, row, default_climate(row), rng)
        };
        state.next_climate_time = next_change;
    }

    while state.forecast.len() < FORECAST_COUNT {
        let prev = state.forecast.back().copied().unwrap_or(state.climate);
        let next = rand_next_weather(tables, row, prev, rng);
        state.forecast.push_back(next);
    }
}

/// Official `randNextWeather`: the template's odds after `prev`; the default without any.
pub(crate) fn rand_next_weather(
    tables: &SceneTables,
    row: &WeatherRow,
    prev: ClimateType,
    rng: &mut WorldRng,
) -> ClimateType {
    let fallback = default_climate(row);
    let Some(template) = prev
        .name()
        .and_then(|name| tables.weather_template(&row.template_name, name))
    else {
        return fallback;
    };

    let probs = template.probs();
    let total: f32 = probs.iter().sum();
    if total == 0.0 {
        return fallback;
    }

    // Official `rand<float>(0, total)`, then the first climate whose odds cover what is left.
    let mut left = (f64::from(rng.next_u32()) / f64::from(u32::MAX)) * f64::from(total);
    for (code, prob) in (1..).zip(probs) {
        if f64::from(prob) >= left {
            return ClimateType(code);
        }
        left -= f64::from(prob);
    }

    fallback
}

/// Official `getWeatherChangeInterval` hours in game minutes; `None` for a zero interval.
fn interval_minutes(consts: &ConstValues) -> Option<u64> {
    let hours: f32 = consts.get(WEATHER_INTERVAL)?.first()?.parse().ok()?;
    let minutes = (GAME_HOUR_MINUTES * hours) as u64;

    (minutes > 0).then_some(minutes)
}

/// Official `refreshWeatherArea` on `areas` of `scene`, then the notifies and the env animal hook.
pub(crate) fn refresh_weather_areas(
    world: &mut World,
    scene: SceneId,
    areas: &[WeatherAreaId],
    refresh: Refresh,
) {
    let Some(lock) = owned_world(world).map(|owned| owned.weather_lock) else {
        debug!("weather refresh in scene {scene} with the owner away, skipped");
        return;
    };
    if lock == WeatherLock::Locked {
        return;
    }

    let data = world.resource::<GameData>().0.clone();
    let Some(interval) = interval_minutes(&data.item().const_values) else {
        debug!("{WEATHER_INTERVAL} is 0 or missing, no weather refresh");
        return;
    };

    let game_time = game_minutes(world);
    let before = scene_weather_areas(world, scene);
    let (after, changed) = roll_areas(world, &before, areas, game_time, interval);
    if after != before {
        store_weather_areas(world, scene, after);
    }

    for &area in &changed {
        if refresh == Refresh::Hour {
            retune_standing(world, area);
        } else {
            set_standing_climate(world, area);
        }
    }

    let moves_animals = matches!(refresh, Refresh::Hour | Refresh::Enter);
    let big_world = scene_type(world, scene) == Some(SceneType::World);
    if changed.is_empty() || !moves_animals || !big_world {
        return;
    }
    if let Some(scene) = scene_entity(world, scene) {
        emit(world, WeatherChanged { scene });
    }
}

/// The scene's areas with `areas` rolled, and those whose rolled climate moved.
fn roll_areas(
    world: &mut World,
    before: &WeatherAreas,
    areas: &[WeatherAreaId],
    game_time: u64,
    interval: u64,
) -> (WeatherAreas, Vec<WeatherAreaId>) {
    let data = world.resource::<GameData>().0.clone();
    let tables = data.scene();
    let mut rng = world.resource_mut::<WorldRng>();

    let mut after = before.clone();
    let mut changed = Vec::new();
    for &area in areas {
        let Some(row) = tables.weathers.get(area.0) else {
            continue;
        };
        if row.is_use_default || !after.open.contains(&area) {
            continue;
        }

        let state = after.forecasts.entry(area).or_default();
        let old = if state.next_climate_time == 0 {
            default_climate(row)
        } else {
            state.climate
        };
        roll(state, row, tables, game_time, interval, &mut rng);
        if state.climate != old {
            changed.push(area);
        }
    }

    (after, changed)
}

/// Official `PlayerWorldScene::refreshWeatherOnTime` on the main scene, plus a catch-up of the rest.
pub(crate) fn refresh_weather_on_time(world: &mut World) {
    let Some(scene) = world.resource::<WorldState>().main_scene else {
        return;
    };
    if scene_entity(world, scene).is_none() {
        return;
    }

    let standing: BTreeSet<WeatherAreaId> = players_in(world, scene)
        .into_iter()
        .filter_map(|player| world.get::<PlayerWeather>(player))
        .map(|weather| weather.area)
        .filter(|&area| area != WeatherAreaId::default())
        .collect();
    let standing: Vec<WeatherAreaId> = standing.into_iter().collect();
    refresh_weather_areas(world, scene, &standing, Refresh::Hour);

    // Official rolls an area nobody stands in when it is read; readers here only borrow the world.
    let rest: Vec<WeatherAreaId> = scene_weather_areas(world, scene)
        .open
        .into_iter()
        .filter(|area| !standing.contains(area))
        .collect();
    refresh_weather_areas(world, scene, &rest, Refresh::Query);
}

/// Official `onSceneWeatherForcastReq`: an open area of the main scene, after a `Query` refresh.
pub(crate) fn on_scene_weather_forcast(
    world: &mut World,
    ctx: &HandlerCtx,
    req: SceneWeatherForcastReq,
) -> SceneWeatherForcastRsp {
    let failed = SceneWeatherForcastRsp {
        retcode: Retcode::FAIL.0,
        ..SceneWeatherForcastRsp::default()
    };
    let area = WeatherAreaId(req.weather_area_id);
    // Official reads the asker's own world; a guest here gets the host's.
    let Some(scene) = world.resource::<WorldState>().main_scene else {
        debug!(
            "{} asked a weather forecast in a world with no main scene",
            ctx.uid
        );
        return failed;
    };
    if !scene_weather_areas(world, scene).open.contains(&area) {
        debug!(
            "{} asked the forecast of weather area {}, not open",
            ctx.uid, area.0
        );
        return failed;
    }

    refresh_weather_areas(world, scene, &[area], Refresh::Query);

    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.scene().weathers.get(area.0) else {
        return failed;
    };
    let areas = scene_weather_areas(world, scene);
    let climate = row_climate(row, &areas, world.get_resource::<ForcedClimates>());
    let rolled = areas.forecasts.get(&area);
    let forecast = rolled.into_iter().flat_map(|rolled| &rolled.forecast);

    SceneWeatherForcastRsp {
        forcast_climate_list: std::iter::once(climate)
            .chain(forecast.copied())
            .map(|climate| climate.0)
            .collect(),
        next_climate_time: rolled.map_or(0, |rolled| rolled.next_climate_time),
        retcode: Retcode::SUCC.0,
        ..SceneWeatherForcastRsp::default()
    }
}

/// Official GM `WEATHER`'s count: the area's first `count` forecasts turn `climate`; how many did.
pub fn force_forecast(
    world: &mut World,
    player: Entity,
    climate: ClimateType,
    count: usize,
) -> usize {
    let Some(area) = world
        .get::<PlayerWeather>(player)
        .map(|weather| weather.area)
    else {
        return 0;
    };

    let data = world.resource::<GameData>().0.clone();
    let Some(scene) = data.scene().weathers.get(area.0).map(|row| row.scene_id) else {
        return 0;
    };

    let mut areas = scene_weather_areas(world, scene);
    let Some(rolled) = areas.forecasts.get_mut(&area) else {
        return 0;
    };
    let overwritten = count.min(rolled.forecast.len());
    for forecast in rolled.forecast.iter_mut().take(count) {
        *forecast = climate;
    }
    store_weather_areas(world, scene, areas);

    overwritten
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{MotionState, SceneAreaWeatherNotify};
    use open_shen_resources::{Area, ResourcePack, ResourcesConfig, Table, WeatherTemplateRow};
    use open_shen_types::{UnixMillis, Vec3};

    use super::*;
    use crate::team::current_avatar;
    use crate::testing;
    use crate::time::force_set_game_time;
    use crate::weather::{
        WEATHER_CHECK_PERIOD, close_weather_area, force_climate, lock_weather, open_weather_area,
    };

    const RAIN: ClimateType = ClimateType(3);
    const SNOW: ClimateType = ClimateType(5);
    const INTERVAL: u64 = 480;

    fn row() -> WeatherRow {
        WeatherRow {
            area_id: 1,
            weather_area_id: 1,
            default_climate: "CLIMATE_RAIN".to_owned(),
            template_name: "Weather_Test".to_owned(),
            ..WeatherRow::default()
        }
    }

    fn template(weather_type: &str, probs: [f32; 7]) -> WeatherTemplateRow {
        let [sunny, cloudy, rain, thunderstorm, snow, mist, desert] = probs;
        WeatherTemplateRow {
            template_name: "Weather_Test".to_owned(),
            weather_type: weather_type.to_owned(),
            sunny_prob: sunny,
            cloudy_prob: cloudy,
            rain_prob: rain,
            thunderstorm_prob: thunderstorm,
            snow_prob: snow,
            mist_prob: mist,
            desert_prob: desert,
        }
    }

    /// Rain is followed by snow, snow by rain.
    fn tables() -> SceneTables {
        SceneTables {
            weathers: Table::from_rows("WeatherExcelConfigData.json", vec![row()]).unwrap(),
            weather_templates: vec![
                template("CLIMATE_RAIN", [0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0]),
                template("CLIMATE_SNOW", [0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0]),
            ],
            ..SceneTables::default()
        }
    }

    fn alternating(first: ClimateType) -> VecDeque<ClimateType> {
        let other = if first == RAIN { SNOW } else { RAIN };
        (0..FORECAST_COUNT)
            .map(|index| if index % 2 == 0 { first } else { other })
            .collect()
    }

    #[test]
    fn the_first_refresh_takes_the_default_and_forecasts_from_the_template() {
        let mut state = AreaForecast::default();

        roll(
            &mut state,
            &row(),
            &tables(),
            100,
            INTERVAL,
            &mut WorldRng::from_seed(1),
        );

        let expected = AreaForecast {
            climate: RAIN,
            next_climate_time: INTERVAL,
            forecast: alternating(SNOW),
        };
        assert_eq!(state, expected);
    }

    #[test]
    fn each_interval_passed_takes_the_next_forecast_climate() {
        let tables = tables();
        let mut rng = WorldRng::from_seed(1);
        let mut state = AreaForecast::default();
        roll(&mut state, &row(), &tables, 100, INTERVAL, &mut rng);

        roll(
            &mut state,
            &row(),
            &tables,
            INTERVAL - 1,
            INTERVAL,
            &mut rng,
        );
        assert_eq!(state.climate, RAIN);

        roll(&mut state, &row(), &tables, INTERVAL, INTERVAL, &mut rng);
        assert_eq!(state.climate, SNOW);
        assert_eq!(state.next_climate_time, 2 * INTERVAL);
        assert_eq!(state.forecast, alternating(RAIN));

        roll(
            &mut state,
            &row(),
            &tables,
            3 * INTERVAL + 5,
            INTERVAL,
            &mut rng,
        );
        assert_eq!(state.climate, SNOW);
        assert_eq!(state.next_climate_time, 4 * INTERVAL);
        assert_eq!(state.forecast, alternating(RAIN));
    }

    #[test]
    fn a_forecast_run_dry_rolls_the_change_from_the_default() {
        let mut state = AreaForecast {
            climate: SNOW,
            next_climate_time: INTERVAL,
            forecast: VecDeque::from([SNOW]),
        };

        let game_time = 2 * INTERVAL + 1;
        roll(
            &mut state,
            &row(),
            &tables(),
            game_time,
            INTERVAL,
            &mut WorldRng::from_seed(1),
        );

        assert_eq!(state.climate, SNOW);
        assert_eq!(state.next_climate_time, 3 * INTERVAL);
        assert_eq!(state.forecast, alternating(RAIN));
    }

    #[test]
    fn a_clock_set_back_pulls_the_next_change_back() {
        let mut state = AreaForecast {
            climate: SNOW,
            next_climate_time: 3 * INTERVAL,
            forecast: alternating(RAIN),
        };

        roll(
            &mut state,
            &row(),
            &tables(),
            10,
            INTERVAL,
            &mut WorldRng::from_seed(1),
        );

        assert_eq!(state.climate, SNOW);
        assert_eq!(state.next_climate_time, INTERVAL);
    }

    #[test]
    fn a_climate_without_template_odds_is_followed_by_the_default() {
        let mut tables = tables();
        tables.weather_templates = vec![template("CLIMATE_RAIN", [0.0; 7])];
        let mut rng = WorldRng::from_seed(1);

        assert_eq!(rand_next_weather(&tables, &row(), RAIN, &mut rng), RAIN);
        assert_eq!(rand_next_weather(&tables, &row(), SNOW, &mut rng), RAIN);
        assert_eq!(
            rand_next_weather(&tables, &row(), ClimateType(9), &mut rng),
            RAIN
        );
    }

    #[test]
    fn a_roll_picks_only_climates_with_odds() {
        let mut tables = tables();
        let odds = [3.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0];
        tables.weather_templates = vec![template("CLIMATE_RAIN", odds)];
        let mut rng = WorldRng::from_seed(5);

        let rolled: BTreeSet<u32> = (0..200)
            .map(|_| rand_next_weather(&tables, &row(), RAIN, &mut rng).0)
            .collect();

        assert_eq!(rolled, BTreeSet::from([1, 6]));
    }

    #[test]
    fn weather_area_2000_of_the_7_2_pack_rolls_a_forecast_from_its_template() {
        let Some(pack) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
            eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
            return;
        };
        let config = ResourcesConfig { path: pack.into() };
        let data = ResourcePack::load(&config, &[Area::Item, Area::Scene]).unwrap();
        let tables = data.scene();
        let row = tables.weathers.get(2000).unwrap();
        let interval = interval_minutes(&data.item().const_values).unwrap();
        let template = tables.weather_template(&row.template_name, &row.default_climate);

        assert!(!row.is_use_default && row.is_default_valid);
        assert!(template.is_some());
        assert_eq!(interval, INTERVAL);

        let mut state = AreaForecast::default();
        let mut rng = WorldRng::from_seed(1);
        roll(&mut state, row, tables, 100, interval, &mut rng);

        assert_eq!(state.climate, ClimateType(1));
        assert_eq!(state.next_climate_time, INTERVAL);
        assert_eq!(state.forecast.len(), FORECAST_COUNT);
    }

    #[test]
    fn the_weather_interval_is_its_hours_in_game_minutes() {
        let consts = |value: &str| {
            let row = open_shen_resources::ConstValueRow {
                name: WEATHER_INTERVAL.to_owned(),
                value: vec![value.to_owned()],
            };
            ConstValues::from_rows("ConstValueExcelConfigData.json", vec![row]).unwrap()
        };

        assert_eq!(interval_minutes(&consts("8")), Some(480));
        assert_eq!(interval_minutes(&consts("0.5")), Some(30));
        assert_eq!(interval_minutes(&consts("0")), None);
        assert_eq!(interval_minutes(&ConstValues::default()), None);
    }

    fn sent_weather(harness: &mut testing::Harness) -> Vec<(u32, u32)> {
        harness
            .sent::<SceneAreaWeatherNotify>()
            .into_iter()
            .map(|(_, notify)| (notify.weather_area_id, notify.climate_type))
            .collect()
    }

    fn climate_of(harness: &testing::Harness, player: Entity) -> ClimateType {
        harness.world.get::<PlayerWeather>(player).unwrap().climate
    }

    /// The owner in `RAINY` at game minute 100, its forecast started there.
    fn standing_in_rain(lock: WeatherLock) -> (testing::Harness, Entity) {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        lock_weather(&mut harness.world, lock);
        force_set_game_time(&mut harness.world, 100, 0);
        open_weather_area(&mut harness.world, SceneId(3), testing::RAINY).unwrap();
        assert_eq!(climate_of(&harness, owner), RAIN);
        harness.clear_sent();
        (harness, owner)
    }

    #[test]
    fn the_game_hour_past_a_change_moves_the_area_and_notifies_who_stands_in_it() {
        let (mut harness, owner) = standing_in_rain(WeatherLock::Free);

        force_set_game_time(&mut harness.world, 481, 0);
        harness.settle();

        assert_eq!(climate_of(&harness, owner), SNOW);
        assert_eq!(sent_weather(&mut harness), [(testing::RAINY.0, SNOW.0)]);
        let scene = harness.big_world();
        assert_eq!(
            harness.events::<WeatherChanged>(),
            [WeatherChanged { scene }]
        );
    }

    #[test]
    fn a_locked_weather_holds_the_area_on_its_default() {
        let (mut harness, owner) = standing_in_rain(WeatherLock::Locked);

        force_set_game_time(&mut harness.world, 481, 0);
        harness.settle();

        assert_eq!(climate_of(&harness, owner), RAIN);
        assert_eq!(sent_weather(&mut harness), []);
        assert!(harness.events::<WeatherChanged>().is_empty());
        let areas = scene_weather_areas(&harness.world, SceneId(3));
        assert!(areas.forecasts.is_empty());
    }

    #[test]
    fn entering_an_area_past_its_change_takes_the_next_climate() {
        let (mut harness, owner) = standing_in_rain(WeatherLock::Free);
        let avatar = current_avatar(&harness.world, owner).unwrap();
        let walk = |harness: &mut testing::Harness, x: f32| {
            let to = Vec3::new(x, testing::RAINY_TOP - 5.0, 3.0);
            harness.walk(harness.owner, avatar, to, MotionState::WALK);
            let now = harness.world.resource::<WallClock>().now().0;
            let later = UnixMillis(now + WEATHER_CHECK_PERIOD.as_millis() as u64);
            harness.world.resource_mut::<WallClock>().set(later);
            fire_due(&mut harness.world, &mut |_| {});
        };
        walk(&mut harness, 150.0);
        lock_weather(&mut harness.world, WeatherLock::Locked);
        force_set_game_time(&mut harness.world, 481, 0);
        lock_weather(&mut harness.world, WeatherLock::Free);
        harness.clear_sent();

        walk(&mut harness, 1.0);
        harness.settle();

        assert_eq!(climate_of(&harness, owner), SNOW);
        assert_eq!(sent_weather(&mut harness), [(testing::RAINY.0, SNOW.0)]);
        assert_eq!(harness.events::<WeatherChanged>().len(), 1);
    }

    #[test]
    fn closing_an_area_drops_its_forecast_and_opening_starts_it_again() {
        let (mut harness, _) = standing_in_rain(WeatherLock::Free);
        let forecast = |harness: &testing::Harness| {
            let areas = scene_weather_areas(&harness.world, SceneId(3));
            areas.forecasts.get(&testing::RAINY).cloned()
        };
        assert_eq!(forecast(&harness).unwrap().next_climate_time, INTERVAL);

        close_weather_area(&mut harness.world, SceneId(3), testing::RAINY).unwrap();
        assert_eq!(forecast(&harness), None);

        force_set_game_time(&mut harness.world, 500, 0);
        open_weather_area(&mut harness.world, SceneId(3), testing::RAINY).unwrap();
        let reopened = forecast(&harness).unwrap();
        assert_eq!(
            (reopened.climate, reopened.next_climate_time),
            (RAIN, 2 * INTERVAL)
        );
    }

    fn query(harness: &mut testing::Harness, area: WeatherAreaId) -> SceneWeatherForcastRsp {
        let ctx = harness.ctx(harness.owner);
        let req = SceneWeatherForcastReq {
            weather_area_id: area.0,
            ..SceneWeatherForcastReq::default()
        };
        on_scene_weather_forcast(&mut harness.world, &ctx, req)
    }

    fn listed(climate: ClimateType, forecast: VecDeque<ClimateType>) -> Vec<u32> {
        std::iter::once(climate)
            .chain(forecast)
            .map(|climate| climate.0)
            .collect()
    }

    #[test]
    fn a_forecast_query_answers_the_climate_then_the_forecast_and_the_next_change() {
        let (mut harness, _) = standing_in_rain(WeatherLock::Free);

        let rsp = query(&mut harness, testing::RAINY);

        let expected = SceneWeatherForcastRsp {
            forcast_climate_list: listed(RAIN, alternating(SNOW)),
            next_climate_time: INTERVAL,
            retcode: Retcode::SUCC.0,
            ..SceneWeatherForcastRsp::default()
        };
        assert_eq!(rsp, expected);
    }

    #[test]
    fn a_forecast_query_past_a_change_rolls_the_area_without_a_notify() {
        let (mut harness, owner) = standing_in_rain(WeatherLock::Free);
        lock_weather(&mut harness.world, WeatherLock::Locked);
        force_set_game_time(&mut harness.world, 481, 0);
        lock_weather(&mut harness.world, WeatherLock::Free);
        harness.clear_sent();

        let rsp = query(&mut harness, testing::RAINY);

        assert_eq!(rsp.forcast_climate_list, listed(SNOW, alternating(RAIN)));
        assert_eq!(rsp.next_climate_time, 2 * INTERVAL);
        assert_eq!(climate_of(&harness, owner), SNOW);
        assert_eq!(sent_weather(&mut harness), []);
        assert!(harness.events::<WeatherChanged>().is_empty());
    }

    #[test]
    fn a_forecast_query_for_an_area_not_open_fails() {
        let (mut harness, _) = standing_in_rain(WeatherLock::Free);

        let failed = SceneWeatherForcastRsp {
            retcode: Retcode::FAIL.0,
            ..SceneWeatherForcastRsp::default()
        };
        for area in [testing::RAINY_ABOVE, WeatherAreaId(999)] {
            assert_eq!(query(&mut harness, area), failed, "{area:?}");
        }
    }

    #[test]
    fn a_locked_weather_answers_the_default_alone() {
        let (mut harness, _) = standing_in_rain(WeatherLock::Locked);

        let rsp = query(&mut harness, testing::RAINY);

        assert_eq!(rsp.forcast_climate_list, [RAIN.0]);
        assert_eq!(rsp.next_climate_time, 0);
        assert_eq!(rsp.retcode, Retcode::SUCC.0);
    }

    #[test]
    fn the_gm_forecast_count_overwrites_the_first_forecasts_after_the_forced_climate() {
        let (mut harness, owner) = standing_in_rain(WeatherLock::Free);
        force_climate(&mut harness.world, owner, Some(SNOW));

        let overwritten = force_forecast(&mut harness.world, owner, SNOW, 3);

        assert_eq!(overwritten, 3);
        let mut forecast = alternating(SNOW);
        forecast
            .iter_mut()
            .take(3)
            .for_each(|climate| *climate = SNOW);
        let rsp = query(&mut harness, testing::RAINY);
        assert_eq!(rsp.forcast_climate_list, listed(SNOW, forecast));
    }

    #[test]
    fn a_gm_forecast_count_stops_at_the_end_of_the_forecast() {
        let (mut harness, owner) = standing_in_rain(WeatherLock::Free);

        let overwritten = force_forecast(&mut harness.world, owner, RAIN, 50);

        assert_eq!(overwritten, FORECAST_COUNT);
        let areas = scene_weather_areas(&harness.world, SceneId(3));
        let forecast = &areas.forecasts[&testing::RAINY].forecast;
        assert!(forecast.iter().all(|&climate| climate == RAIN));
    }

    #[test]
    fn an_area_never_rolled_has_no_forecast_to_overwrite() {
        let (mut harness, owner) = standing_in_rain(WeatherLock::Locked);

        assert_eq!(force_forecast(&mut harness.world, owner, SNOW, 3), 0);
        let areas = scene_weather_areas(&harness.world, SceneId(3));
        assert!(areas.forecasts.is_empty());
    }
}
