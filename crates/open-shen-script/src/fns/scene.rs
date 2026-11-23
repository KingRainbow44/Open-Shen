use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_lua::ScriptEvent;
use open_shen_lua::mlua::{self, Lua, Table};
use open_shen_player_core::basic::daily::DailyRules;
use open_shen_proto::game::CutSceneExtraParam;
use open_shen_types::{SceneId, TimeZone, Uid, Vec2};
use open_shen_world_group::api::{find_or_load_group, notify_lua};
use open_shen_world_group::consts::EventType;
use open_shen_world_group::event::GroupTarget;
use open_shen_world_group::group::Group;
use open_shen_world_scene::climate::{climate_area_type, modify_climate_area};
use open_shen_world_scene::cutscene::{self, CutScene, CutSceneOutcome};
use open_shen_world_scene::events::CutSceneEnded;
use open_shen_world_scene::ids::{SceneTagId, WeatherAreaId};
use open_shen_world_scene::scene::{SceneRoot, players_in_scene};
use open_shen_world_scene::tags::{
    SceneTagOp, TagOp, active_scene_tags, scene_tags_reachable, set_scene_tag,
};
use open_shen_world_scene::time::{MINUTES_PER_DAY, game_minutes, skip_game_time};
use open_shen_world_scene::weather::{self, WeatherCells, close_weather_area, open_weather_area};
use tracing::debug;

use super::player::scene_player;
use super::{bad, owner_player};
use crate::bind::bind;
use crate::cx::ScriptCx;
use crate::error::ScriptError;

pub(super) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(lua, lib, "GetSceneUidList", get_scene_uid_list)?;
    bind(lua, lib, "GetServerTime", get_server_time)?;
    bind(lua, lib, "GetSceneOwnerUid", get_scene_owner_uid)?;
    bind(lua, lib, "GetGameHour", get_game_hour)?;
    bind(lua, lib, "GetGameTimePassed", get_game_time_passed)?;
    bind(lua, lib, "GetServerTimeByDate", get_server_time_by_date)?;
    bind(lua, lib, "GetServerTimeByWeek", get_server_time_by_week)?;
    bind(lua, lib, "GetGmtOffset", get_gmt_offset)?;
    bind(lua, lib, "GetSceneTimeSeconds", get_scene_time_seconds)?;
    bind(lua, lib, "GetTimeOffsetSec", get_time_offset_sec)?;
    bind(lua, lib, "SetWeatherAreaState", set_weather_area_state)?;
    bind(lua, lib, "EnterWeatherArea", enter_weather_area)?;
    bind(lua, lib, "CloseClimateArea", close_climate_area)?;
    bind(
        lua,
        lib,
        "ModifyClimatePolygonParamTable",
        modify_climate_polygon_param_table,
    )?;
    bind(lua, lib, "AddSceneTag", add_scene_tag)?;
    bind(lua, lib, "DelSceneTag", del_scene_tag)?;
    bind(lua, lib, "CheckSceneTag", check_scene_tag)?;
    bind(lua, lib, "GetLevelTagNameById", get_level_tag_name_by_id)?;
    bind(
        lua,
        lib,
        "GetCurrentGroupWeather",
        get_current_group_weather,
    )?;
    bind(lua, lib, "PlayCutScene", play_cut_scene)?;
    bind(lua, lib, "PlayCutSceneWithParam", play_cut_scene_with_param)?;
    bind(lua, lib, "SkipTeyvatTime", skip_teyvat_time)
}

/// Official -1 without the context player in the scene, or when 039's skip refuses.
fn skip_teyvat_time(
    cx: &mut ScriptCx,
    (skip_teyvat_minute, sim_speed): (u32, u32),
) -> Result<i64, ScriptError> {
    let uid = cx.frame.uid.ok_or(ScriptError::BadArgument {
        name: "context",
        message: "no uid".to_owned(),
    })?;
    let player = scene_player(cx, uid.0).ok_or(ScriptError::NoPlayer(uid))?;
    let scene = cx.frame.scene;
    skip_game_time(cx.world, player, scene, skip_teyvat_minute, sim_speed).map_err(|error| {
        ScriptError::BadArgument {
            name: "skip_teyvat_minute",
            message: error.to_string(),
        }
    })?;
    Ok(0)
}

/// Official -1 when the area is already in that state or has no weather row.
fn set_weather_area_state(
    cx: &mut ScriptCx,
    (height_area_id, open): (u32, u32),
) -> Result<i64, ScriptError> {
    let scene = frame_scene_id(cx)?;
    let area = WeatherAreaId(height_area_id);
    let changed = match open {
        0 => close_weather_area(cx.world, scene, area),
        _ => open_weather_area(cx.world, scene, area),
    };
    changed.map_err(|error| ScriptError::BadArgument {
        name: "height_area_id",
        message: error.to_string(),
    })?;

    Ok(0)
}

/// Official -1 when the area is not open in the frame's scene or the context player is offline.
fn enter_weather_area(cx: &mut ScriptCx, height_area_id: u32) -> Result<i64, ScriptError> {
    let scene = frame_scene_id(cx)?;
    let uid = cx.frame.uid.unwrap_or(Uid(0));
    let player = cx
        .world
        .resource::<PlayerIndex>()
        .get(uid)
        .ok_or(ScriptError::NoPlayer(uid))?;
    let area = WeatherAreaId(height_area_id);
    weather::enter_weather_area(cx.world, scene, player, area).map_err(|error| {
        ScriptError::BadArgument {
            name: "height_area_id",
            message: error.to_string(),
        }
    })?;

    Ok(0)
}

/// Official -1 for an area with no config in the frame's scene; a closed one closes again.
fn close_climate_area(cx: &mut ScriptCx, area: u32) -> Result<i64, ScriptError> {
    let scene = frame_scene_id(cx)?;
    modify_climate(cx, scene, area, 0, 0.0)
}

/// Official 0 without a change when the area already has the type, an unknown area reading 0.
fn modify_climate_polygon_param_table(
    cx: &mut ScriptCx,
    (area, params): (u32, Table),
) -> Result<i64, ScriptError> {
    let scene = frame_scene_id(cx)?;
    let climate_type: u32 = params
        .get("climate_type")
        .map_err(|error| bad("climate_type", &error))?;
    let meter_inherit_ratio: f32 = params
        .get("meter_inherit_ratio")
        .map_err(|error| bad("meter_inherit_ratio", &error))?;

    if climate_area_type(cx.world, scene, area) == climate_type {
        return Ok(0);
    }
    modify_climate(cx, scene, area, climate_type, meter_inherit_ratio)
}

fn modify_climate(
    cx: &mut ScriptCx,
    scene: SceneId,
    area: u32,
    climate_type: u32,
    meter_inherit_ratio: f32,
) -> Result<i64, ScriptError> {
    let modified = modify_climate_area(cx.world, scene, area, climate_type, meter_inherit_ratio);
    modified.map_err(|error| ScriptError::BadArgument {
        name: "climate_area_id",
        message: error.to_string(),
    })?;

    Ok(0)
}

fn add_scene_tag(cx: &mut ScriptCx, (scene_id, tag): (u32, u32)) -> Result<i64, ScriptError> {
    scene_tag(cx, scene_id, tag, TagOp::Add)
}

fn del_scene_tag(cx: &mut ScriptCx, (scene_id, tag): (u32, u32)) -> Result<i64, ScriptError> {
    scene_tag(cx, scene_id, tag, TagOp::Remove)
}

/// Official `processSceneTag` skips a tag of another scene and still answers 0.
fn scene_tag(cx: &mut ScriptCx, scene_id: u32, tag: u32, op: TagOp) -> Result<i64, ScriptError> {
    let scene = tag_scene(cx, scene_id)?;
    let op = SceneTagOp {
        tag: SceneTagId(tag),
        op,
    };
    if let Err(error) = set_scene_tag(cx.world, scene, op) {
        debug!("group {} skipped a scene tag: {error}", cx.frame.group_id);
    }

    Ok(0)
}

fn check_scene_tag(cx: &mut ScriptCx, (scene_id, tag): (u32, u32)) -> Result<bool, ScriptError> {
    let scene = tag_scene(cx, scene_id)?;
    Ok(active_scene_tags(cx.world, scene).contains(&SceneTagId(tag)))
}

/// Scene 0 is the frame's; official finds no scene without the owner or out of its reach.
fn tag_scene(cx: &ScriptCx, scene_id: u32) -> Result<SceneId, ScriptError> {
    owner_player(cx)?;
    let scene = match scene_id {
        0 => frame_scene_id(cx)?,
        id => SceneId(id),
    };
    if !scene_tags_reachable(cx.world, scene) {
        return Err(ScriptError::BadArgument {
            name: "scene_id",
            message: format!("{scene} has no row or no tags the owner reaches"),
        });
    }

    Ok(scene)
}

fn get_level_tag_name_by_id(cx: &mut ScriptCx, level_tag_id: u32) -> Result<String, ScriptError> {
    let data = &cx.world.resource::<GameData>().0;
    let row = data.scene().level_tags.get(level_tag_id);
    row.map(|row| row.level_tag_name.clone())
        .ok_or_else(|| ScriptError::BadArgument {
            name: "level_tag_id",
            message: format!("{level_tag_id} has no level tag row"),
        })
}

/// Official `findWeatherByPosition` at the group's block position; off the mesh is no climate.
fn get_current_group_weather(cx: &mut ScriptCx, (): ()) -> Result<i64, ScriptError> {
    let group = cx.group()?;
    let held = cx
        .world
        .get::<Group>(group)
        .ok_or(ScriptError::NoGroup(cx.frame.group_id))?;
    let (scene, pos) = (held.scene_id, held.entry.pos);
    let cell_of = cx
        .world
        .get_resource::<WeatherCells>()
        .and_then(|cells| cells.0);
    let Some(cell) = cell_of.and_then(|cell_of| cell_of(cx.world, scene, Vec2::new(pos.x, pos.z)))
    else {
        return Ok(0);
    };

    let tables = cx.world.resource::<GameData>().0.scene();
    let areas = weather::scene_weather_areas(cx.world, scene);
    let forced = cx.world.get_resource::<weather::ForcedClimates>();
    let climate = weather::climate_at(tables, scene, pos, cell, &areas, forced);

    Ok(climate.0.into())
}

fn play_cut_scene(
    cx: &mut ScriptCx,
    (cutscene_id, wait_time): (u32, u32),
) -> Result<i64, ScriptError> {
    cut_scene(cx, cutscene_id, wait_time, Vec::new())
}

/// Official refuses an empty list and any inner list that is not all numbers.
fn play_cut_scene_with_param(
    cx: &mut ScriptCx,
    (cutscene_id, wait_time, params): (u32, u32, Vec<Vec<f64>>),
) -> Result<i64, ScriptError> {
    if params.is_empty() {
        return Err(ScriptError::BadArgument {
            name: "param_list",
            message: "empty".to_owned(),
        });
    }
    cut_scene(cx, cutscene_id, wait_time, params)
}

/// Official `SceneMiscComp::playCutScene`, `wait_time` in seconds; 039 keeps the wait.
fn cut_scene(
    cx: &mut ScriptCx,
    cutscene_id: u32,
    wait_time: u32,
    params: Vec<Vec<f64>>,
) -> Result<i64, ScriptError> {
    cx.group()?;

    let extra_param_list = params
        .into_iter()
        .map(|detail_param_list| CutSceneExtraParam {
            detail_param_list,
            ..CutSceneExtraParam::default()
        })
        .collect();
    let played = CutScene {
        group_id: cx.frame.group_id,
        cutscene_id,
        wait: Duration::from_secs(u64::from(wait_time)),
        extra_param_list,
    };

    cutscene::play_cut_scene(cx.world, cx.frame.scene, played).map_err(|error| {
        ScriptError::BadArgument {
            name: "cutscene_id",
            message: error.to_string(),
        }
    })?;

    Ok(0)
}

/// Official `playCutSceneEnd`: `EVENT_CUTSCENE_END` on the group, which `findGroup` may load.
pub(crate) fn on_cut_scene_ended(world: &mut World, ended: &CutSceneEnded) {
    let Some(group) = find_or_load_group(world, ended.scene, ended.group_id) else {
        debug!(
            "cutscene {} ended with group {} gone",
            ended.cutscene_id, ended.group_id
        );
        return;
    };
    let finished = match ended.outcome {
        CutSceneOutcome::Finished => 1,
        CutSceneOutcome::TimedOut => 0,
    };
    let event = ScriptEvent {
        event_type: i64::from(EventType::CutsceneEnd.code()),
        param1: i64::from(ended.cutscene_id),
        param2: finished,
        source_name: ended.cutscene_id.to_string(),
        ..ScriptEvent::default()
    };

    notify_lua(world, GroupTarget::Group(group), event);
}

pub(super) fn frame_scene_id(cx: &ScriptCx) -> Result<SceneId, ScriptError> {
    cx.world
        .get::<SceneRoot>(cx.frame.scene)
        .map(|root| root.id)
        .ok_or(ScriptError::BadArgument {
            name: "context",
            message: "no scene".to_owned(),
        })
}

/// Official `Scene::getSceneTimeMs` / 1000, as `uint32_t`.
fn get_scene_time_seconds(cx: &mut ScriptCx, (): ()) -> Result<i64, ScriptError> {
    let ms = cx
        .world
        .get::<PausableClock>(cx.frame.scene)
        .map_or(0, PausableClock::now_ms);
    Ok((ms / 1000) as u32 as i64)
}

/// Official `ConstValueExcelConfigMgr::getTimeOffsetSec`: 3600 times the daily reset hour.
fn get_time_offset_sec(cx: &mut ScriptCx, (): ()) -> Result<i64, ScriptError> {
    let rules = cx
        .world
        .get_resource::<DailyRules>()
        .copied()
        .unwrap_or_default();
    Ok(3600 * i64::from(rules.reset_hour))
}

/// Official `getSceneOwnerId`: the world owner.
fn get_scene_owner_uid(cx: &mut ScriptCx, (): ()) -> Result<i64, ScriptError> {
    Ok(cx.frame.owner_uid.0.into())
}

fn get_game_hour(cx: &mut ScriptCx, (): ()) -> Result<i64, ScriptError> {
    let (hour, _) = game_time_of_day(cx.world);
    Ok(hour.into())
}

/// `{hour, minute_in_day}`, official's push order.
fn get_game_time_passed(cx: &mut ScriptCx, (): ()) -> Result<Vec<u32>, ScriptError> {
    let (hour, minute) = game_time_of_day(cx.world);
    Ok(vec![hour, minute])
}

/// Official `getGameHour` and `getGameMinuteInDay`: a 1440 minute day of 60 minute hours.
fn game_time_of_day(world: &World) -> (u32, u32) {
    let minute = game_minutes(world) % u64::from(MINUTES_PER_DAY);
    let minute = u32::try_from(minute).expect("a minute of the day fits u32");
    (minute / 60, minute)
}

/// Official `TimeUtils::getTimeByDate` at midnight, returned as `uint32_t`.
fn get_server_time_by_date(
    cx: &mut ScriptCx,
    (year, month, day): (i32, i32, i32),
) -> Result<i64, ScriptError> {
    let zone = time_zone(cx.world);
    let secs = civil_day(year, month, day).map_or(0, |day| {
        let instant = zone.day_start(day, 0);
        u32::try_from(instant.as_secs()).unwrap_or(u32::MAX)
    });
    Ok(secs.into())
}

/// Official `getTimeWeekDay`: Monday 1 to Sunday 7, local time.
fn get_server_time_by_week(cx: &mut ScriptCx, (): ()) -> Result<i64, ScriptError> {
    let now = cx.world.resource::<WallClock>().now();
    Ok(time_zone(cx.world).week_day(now, 0).into())
}

/// Official returns the offset as `uint32_t`, so west of UTC wraps.
fn get_gmt_offset(cx: &mut ScriptCx, (): ()) -> Result<i64, ScriptError> {
    Ok((gmt_offset_secs(cx.world) as u32).into())
}

/// Official `TimeUtils::gmtoff`: the region's offset now, 0 in a world without `DailyRules`.
fn gmt_offset_secs(world: &World) -> i64 {
    let now = world.resource::<WallClock>().now();
    let now_ms = i64::try_from(now.0).unwrap_or(i64::MAX);
    (time_zone(world).to_local(now) - now_ms) / 1000
}

fn time_zone(world: &World) -> TimeZone {
    world
        .get_resource::<DailyRules>()
        .map_or_else(TimeZone::default, |rules| rules.timezone)
}

/// Local days since the epoch; a date `timegm` would roll over is `None`, as official.
fn civil_day(year: i32, month: i32, day: i32) -> Option<i64> {
    let month = u32::try_from(month)
        .ok()
        .filter(|month| (1..=12).contains(month))?;
    let day = u32::try_from(day)
        .ok()
        .filter(|day| (1..=days_in_month(year, month)).contains(day))?;
    Some(days_from_civil(year.into(), month, day))
}

fn days_in_month(year: i32, month: u32) -> u32 {
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Days since 1970-01-01 of a proleptic Gregorian date (Howard Hinnant's algorithm).
fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let month_from_march = i64::from((month + 9) % 12);
    let day_of_year = (153 * month_from_march + 2) / 5 + i64::from(day) - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// Official `SceneTeam::getPlayerUidVec`: the scene's players, host first.
fn get_scene_uid_list(cx: &mut ScriptCx, (): ()) -> Result<Vec<u32>, ScriptError> {
    let uids = players_in_scene(cx.world, cx.frame.scene);
    Ok(uids.into_iter().map(|uid| uid.0).collect())
}

/// Unix seconds, official `TimeUtils::getNow`.
fn get_server_time(cx: &mut ScriptCx, (): ()) -> Result<i64, ScriptError> {
    let now = cx.world.resource::<WallClock>().now();
    Ok(i64::try_from(now.0 / 1000).unwrap_or(i64::MAX))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use open_shen_ecs::prelude::*;
    use open_shen_lua::ScriptEvent;
    use open_shen_player_core::basic::daily::DailyRules;
    use open_shen_types::{GroupId, UnixMillis};
    use open_shen_world_group::consts::EventType;
    use open_shen_world_scene::climate::climate_area_type;
    use open_shen_world_scene::cutscene::CutSceneOutcome;
    use open_shen_world_scene::events::CutSceneEnded;
    use open_shen_world_scene::ids::WeatherAreaId;
    use open_shen_world_scene::time::force_set_game_time;
    use open_shen_world_scene::weather::PlayerWeather;
    use open_shen_world_scene::world::owned_world;

    use open_shen_proto::game::{CutSceneBeginNotify, CutSceneExtraParam};
    use open_shen_proto::{Command, Packet};
    use open_shen_resources::{
        AreaPolygon, ClimateAreaTypes, LevelTagRow, Row, SceneRow, SceneTables, SceneTagRow,
        Table as ResourceTable, WeatherAreaShape, WeatherAreaShapes, WeatherRow,
    };
    use open_shen_types::{SceneId, SceneType, Vec3};

    use crate::testing::{Harness, OWNER, group_script};

    #[test]
    fn skip_teyvat_time_moves_the_clock_and_answers_official_codes() {
        let skip = |minutes: u32| {
            format!("Record(context, ScriptLib.SkipTeyvatTime(context, {minutes}, 1))")
        };
        let calls = [skip(0), skip(1441), skip(480)].join("\n");
        let script = group_script(
            &[],
            &[("EVENT_LUA_NOTIFY", "action_call")],
            &format!("function action_call(context, evt)\n{calls}\nend"),
        );
        let mut harness = Harness::new(&[(7, &script)]);
        let group = harness.load(7);
        let from = |uid| ScriptEvent {
            uid: Some(uid),
            ..ScriptEvent::default()
        };
        let start = open_shen_world_scene::time::game_minutes(&harness.world);

        harness.notify(group);
        harness.raise(group, EventType::LuaNotify, from(OWNER));
        assert_eq!(
            harness.log(),
            ["7 -1", "7 -1", "7 -1", "7 -1", "7 -1", "7 -1"]
        );
        harness.enter_guest(open_shen_types::Uid(2));
        harness.raise(group, EventType::LuaNotify, from(open_shen_types::Uid(2)));
        assert_eq!(harness.log(), ["7 -1", "7 -1", "7 -1"]);
        assert_eq!(
            open_shen_world_scene::time::game_minutes(&harness.world),
            start
        );

        harness.enter_owner();
        harness.raise(group, EventType::LuaNotify, from(OWNER));
        assert_eq!(harness.log(), ["7 -1", "7 -1", "7 0"]);
        let moved = open_shen_world_scene::time::game_minutes(&harness.world);
        assert_eq!(moved, start + 480);
    }

    /// Runs `call` once after `setup`, in time zone `zone`; the log.
    fn run(zone: &str, setup: impl FnOnce(&mut World), call: &str) -> Vec<String> {
        let script = group_script(
            &[],
            &[("EVENT_LUA_NOTIFY", "action_call")],
            &format!("function action_call(context, evt)\n{call}\nend"),
        );
        let mut harness = Harness::new(&[(7, &script)]);
        let group = harness.load(7);
        harness.world.insert_resource(DailyRules {
            reset_hour: 4,
            timezone: zone.parse().unwrap(),
        });
        setup(&mut harness.world);
        harness.notify(group);
        harness.log()
    }

    #[test]
    fn set_weather_area_state_fails_when_the_area_is_already_in_that_state() {
        let state =
            |open| format!("Record(context, ScriptLib.SetWeatherAreaState(context, 1, {open}))");
        let unknown = "Record(context, ScriptLib.SetWeatherAreaState(context, 99, 1))";
        let calls = [
            state(0),
            state(1),
            state(1),
            state(0),
            state(0),
            unknown.to_owned(),
        ];

        let log = run("UTC", |_| {}, &calls.join("\n"));

        assert_eq!(log, ["7 -1", "7 0", "7 -1", "7 0", "7 -1", "7 -1"]);
    }

    #[test]
    fn enter_weather_area_needs_the_area_open_and_the_context_player_online() {
        let enter = "Record(context, ScriptLib.EnterWeatherArea(context, 1))";
        let open = "Record(context, ScriptLib.SetWeatherAreaState(context, 1, 1))";
        let script = group_script(
            &[],
            &[("EVENT_LUA_NOTIFY", "action_call")],
            &format!("function action_call(context, evt)\n{enter}\n{open}\n{enter}\nend"),
        );
        let mut harness = Harness::new(&[(7, &script)]);
        let group = harness.load(7);
        let player = harness.world.resource::<PlayerIndex>().get(OWNER).unwrap();
        let from_owner = ScriptEvent {
            uid: Some(OWNER),
            ..ScriptEvent::default()
        };

        harness.raise(group, EventType::LuaNotify, from_owner);
        let weather = harness.world.get::<PlayerWeather>(player).unwrap();
        assert_eq!(weather.area, WeatherAreaId(1));
        harness.notify(group);

        let log = harness.log();
        assert_eq!(log, ["7 -1", "7 0", "7 0", "7 -1", "7 -1", "7 -1"]);
    }

    const SCENE_3: SceneId = SceneId(3);

    fn scene_row(id: u32) -> SceneRow {
        SceneRow {
            id: SceneId(id),
            scene_type: SceneType::World,
            ..SceneRow::default()
        }
    }

    /// A dungeon scene without the persistent subtype, as 20154 in the 7.2 pack.
    const DUNGEON: u32 = 20154;

    fn dungeon_row(id: u32) -> SceneRow {
        SceneRow {
            id: SceneId(id),
            scene_type: SceneType::Dungeon,
            ..SceneRow::default()
        }
    }

    fn rows<R: Row>(name: &str, rows: Vec<R>) -> ResourceTable<R> {
        ResourceTable::from_rows(name, rows).unwrap()
    }

    /// Runs `call` once over `tables`; the log and what went out.
    fn run_over(
        tables: SceneTables,
        call: &str,
    ) -> (Harness, Vec<String>, Vec<(Recipient, Packet)>) {
        let script = group_script(
            &[],
            &[("EVENT_LUA_NOTIFY", "action_call")],
            &format!("function action_call(context, evt)\n{call}\nend"),
        );
        let mut harness = Harness::new(&[(7, &script)]);
        let group = harness.load(7);
        harness.set_scene_tables(tables);
        harness.world.resource_mut::<Outbox>().take();

        harness.notify(group);

        let sent = harness.world.resource_mut::<Outbox>().take();
        let sent = sent.into_iter().map(|out| (out.to, out.packet)).collect();
        let log = harness.log();
        (harness, log, sent)
    }

    #[test]
    fn scene_tags_act_on_the_owners_world_and_scene_zero_is_the_frames() {
        let tag = |id, scene_id, is_default_valid| SceneTagRow {
            id,
            scene_id: SceneId(scene_id),
            is_default_valid,
            ..SceneTagRow::default()
        };
        let tables = SceneTables {
            scenes: rows(
                "SceneExcelConfigData.json",
                vec![scene_row(3), scene_row(5), dungeon_row(DUNGEON)],
            ),
            scene_tags: rows(
                "SceneTagConfigData.json",
                vec![
                    tag(1, 3, true),
                    tag(2, 3, false),
                    tag(3, 5, false),
                    tag(4, DUNGEON, false),
                ],
            ),
            ..SceneTables::default()
        };
        let call = |name: &str, scene: u32, tag: u32| {
            format!("Record(context, ScriptLib.{name}(context, {scene}, {tag}))")
        };
        let calls = [
            call("CheckSceneTag", 0, 1),
            call("CheckSceneTag", 3, 2),
            call("AddSceneTag", 0, 2),
            call("CheckSceneTag", 3, 2),
            call("DelSceneTag", 3, 1),
            call("CheckSceneTag", 0, 1),
            call("AddSceneTag", 3, 3),
            call("CheckSceneTag", 5, 3),
            call("AddSceneTag", 99, 2),
            call("CheckSceneTag", 99, 2),
            call("AddSceneTag", DUNGEON, 4),
            call("CheckSceneTag", DUNGEON, 4),
        ];

        let (harness, log, _) = run_over(tables, &calls.join("\n"));

        let expected = [
            "7 true", "7 false", "7 0", "7 true", "7 0", "7 false", "7 0", "7 false", "7 -1",
            "7 false", "7 -1", "7 false",
        ];
        assert_eq!(log, expected);
        let owned = owned_world(&harness.world).unwrap();
        assert!(!owned.scenes.contains_key(&SceneId(DUNGEON)));
    }

    #[test]
    fn get_level_tag_name_by_id_reads_the_row_and_is_empty_without_one() {
        let level_tag = LevelTagRow {
            id: 7,
            scene_id: SCENE_3,
            level_tag_name: "2_4_Day".to_owned(),
            ..LevelTagRow::default()
        };
        let tables = SceneTables {
            scenes: rows("SceneExcelConfigData.json", vec![scene_row(3)]),
            level_tags: rows("LevelTagExcelConfigData.json", vec![level_tag]),
            ..SceneTables::default()
        };

        let (_, log, _) = run_over(
            tables,
            "Record(context, ScriptLib.GetLevelTagNameById(context, 7))\n\
             Record(context, '[' .. ScriptLib.GetLevelTagNameById(context, 8) .. ']')",
        );

        assert_eq!(log, ["7 2_4_Day", "7 []"]);
    }

    #[test]
    fn the_current_group_weather_is_the_climate_at_the_group_position() {
        let rain = WeatherRow {
            area_id: 1,
            weather_area_id: 101,
            scene_id: SCENE_3,
            default_climate: "CLIMATE_RAIN".to_owned(),
            is_default_valid: true,
            ..WeatherRow::default()
        };
        let corners = [(0.0, 0.0), (300.0, 0.0), (300.0, 300.0), (0.0, 300.0)];
        let road_points = corners.map(|(x, z)| Vec3::new(x, 0.0, z)).to_vec();
        let shape = WeatherAreaShape {
            polygon: AreaPolygon { road_points },
            ..WeatherAreaShape::default()
        };
        let areas = [(101, shape)].into();
        let tables = SceneTables {
            scenes: rows("SceneExcelConfigData.json", vec![scene_row(3)]),
            weathers: rows("WeatherExcelConfigData.json", vec![rain]),
            weather_areas: [(SCENE_3, WeatherAreaShapes { areas })].into(),
            ..SceneTables::default()
        };

        let (_, log, _) = run_over(
            tables,
            "Record(context, ScriptLib.GetCurrentGroupWeather(context))\n\
             ScriptLib.SetWeatherAreaState(context, 1, 0)\n\
             Record(context, ScriptLib.GetCurrentGroupWeather(context))",
        );

        assert_eq!(log, ["7 3", "7 0"]);
    }

    /// Scene 3's climate area 1 is `ColdMonster` (3) by config; area 9 has no config.
    fn climate_tables() -> SceneTables {
        let types = ClimateAreaTypes {
            areas: [(1, 3)].into(),
            ..ClimateAreaTypes::default()
        };
        SceneTables {
            climate_areas: [(SCENE_3, types)].into(),
            ..scene_tables()
        }
    }

    fn modify_climate(area: u32, params: &str) -> String {
        format!(
            "Record(context, ScriptLib.ModifyClimatePolygonParamTable(context, {area}, {{ {params} }}))"
        )
    }

    #[test]
    fn modify_climate_polygon_answers_official_codes_and_changes_the_type() {
        let calls = [
            modify_climate(1, "climate_type = 4"),
            modify_climate(1, "meter_inherit_ratio = 0"),
            modify_climate(9, "climate_type = 4, meter_inherit_ratio = 0"),
            modify_climate(9, "climate_type = 0, meter_inherit_ratio = 0"),
            modify_climate(1, "climate_type = 3, meter_inherit_ratio = 0"),
            modify_climate(1, "climate_type = 4, meter_inherit_ratio = 0.5"),
        ];

        let (harness, log, _) = run_over(climate_tables(), &calls.join("\n"));

        assert_eq!(log, ["7 -1", "7 -1", "7 -1", "7 0", "7 0", "7 0"]);
        assert_eq!(climate_area_type(&harness.world, SCENE_3, 1), 4);
    }

    #[test]
    fn close_climate_area_closes_a_configured_area_only() {
        let calls = "Record(context, ScriptLib.CloseClimateArea(context, 1))\n\
                     Record(context, ScriptLib.CloseClimateArea(context, 9))";

        let (harness, log, _) = run_over(climate_tables(), calls);

        assert_eq!(log, ["7 0", "7 -1"]);
        assert_eq!(climate_area_type(&harness.world, SCENE_3, 1), 0);
        let stored = owned_world(&harness.world).unwrap().scenes[&SCENE_3]
            .weather_areas
            .clone()
            .unwrap();
        assert_eq!(stored.closed_climates, [1].into());
    }

    fn scene_tables() -> SceneTables {
        SceneTables {
            scenes: rows("SceneExcelConfigData.json", vec![scene_row(3)]),
            ..SceneTables::default()
        }
    }

    fn cutscene(cutscene_id: u32, params: Vec<Vec<f64>>) -> Packet {
        let extra_param_list = params
            .into_iter()
            .map(|detail_param_list| CutSceneExtraParam {
                detail_param_list,
                ..CutSceneExtraParam::default()
            })
            .collect();
        let notify = CutSceneBeginNotify {
            cutscene_id,
            extra_param_list,
            ..CutSceneBeginNotify::default()
        };
        notify.into()
    }

    #[test]
    fn a_cutscene_goes_to_the_scene_and_a_second_is_refused_while_one_waits() {
        let (harness, log, sent) = run_over(
            scene_tables(),
            "Record(context, ScriptLib.PlayCutScene(context, 9, 0))\n\
             Record(context, ScriptLib.PlayCutScene(context, 200201, 60))\n\
             Record(context, ScriptLib.PlayCutScene(context, 9, 0))",
        );

        assert_eq!(log, ["7 0", "7 0", "7 -1"]);
        let scene = Recipient::Scene {
            scene: harness.scene,
            except: None,
        };
        let waiting = CutSceneBeginNotify {
            cutscene_id: 200201,
            is_wait_others: true,
            ..CutSceneBeginNotify::default()
        };
        let sent: Vec<_> = sent
            .into_iter()
            .filter(|(_, packet)| packet.kind() == CutSceneBeginNotify::KIND)
            .collect();
        assert_eq!(
            sent,
            [
                (scene.clone(), cutscene(9, Vec::new())),
                (scene, waiting.into())
            ]
        );
    }

    #[test]
    fn a_waiting_cutscene_raises_cutscene_end_on_its_group() {
        let script = group_script(
            &[],
            &[
                ("EVENT_LUA_NOTIFY", "action_call"),
                ("EVENT_CUTSCENE_END", "action_end"),
            ],
            "function action_call(context, evt)\n\
               Record(context, ScriptLib.PlayCutScene(context, 200201, 60))\n\
             end\n\
             function action_end(context, evt)\n\
               Record(context, evt.param1 .. ' ' .. evt.param2 .. ' ' .. evt.source_name)\n\
             end",
        );
        let mut harness = Harness::new(&[(7, &script)]);
        let group = harness.load(7);
        harness.enter_owner();

        harness.notify(group);
        harness.advance(Duration::from_secs(59));
        assert_eq!(harness.log(), ["7 0"]);
        harness.advance(Duration::from_secs(1));
        assert_eq!(harness.log(), ["7 200201 0 200201"]);

        let ended = CutSceneEnded {
            scene: harness.scene,
            group_id: GroupId(7),
            cutscene_id: 9,
            outcome: CutSceneOutcome::Finished,
        };
        emit(&mut harness.world, ended);
        harness.settle();
        assert_eq!(harness.log(), ["7 9 1 9"]);
    }

    #[test]
    fn play_cut_scene_with_param_carries_each_list_and_refuses_a_bad_one() {
        let (harness, log, sent) = run_over(
            scene_tables(),
            "Record(context, ScriptLib.PlayCutSceneWithParam(context, 9, 0, { { 1, 2.5 }, {} }))\n\
             Record(context, ScriptLib.PlayCutSceneWithParam(context, 9, 0, {}))\n\
             Record(context, ScriptLib.PlayCutSceneWithParam(context, 9, 0, { { 'x' } }))",
        );

        assert_eq!(log, ["7 0", "7 -1", "7 -1"]);
        let scene = Recipient::Scene {
            scene: harness.scene,
            except: None,
        };
        let params = vec![vec![1.0, 2.5], Vec::new()];
        assert_eq!(sent, [(scene, cutscene(9, params))]);
    }

    fn at(world: &mut World, unix_ms: u64) {
        world.resource_mut::<WallClock>().set(UnixMillis(unix_ms));
    }

    #[test]
    fn the_owner_uid_and_the_game_hour_come_from_the_world() {
        let log = run(
            "UTC",
            |world| force_set_game_time(world, 2 * 1440 + 9 * 60 + 30, 0),
            "Record(context, ScriptLib.GetSceneOwnerUid(context))\n\
             Record(context, ScriptLib.GetGameHour(context))\n\
             local passed = ScriptLib.GetGameTimePassed(context)\n\
             Record(context, passed[1] .. ' ' .. passed[2])",
        );
        assert_eq!(
            log,
            [format!("7 {}", OWNER.0), "7 9".into(), "7 9 570".into()]
        );
    }

    #[test]
    fn server_time_by_date_is_local_midnight_and_zero_for_a_date_that_does_not_exist() {
        let log = run(
            "Asia/Shanghai",
            |_| {},
            "Record(context, ScriptLib.GetServerTimeByDate(context, 2024, 1, 1))\n\
             Record(context, ScriptLib.GetServerTimeByDate(context, 2024, 2, 29))\n\
             Record(context, ScriptLib.GetServerTimeByDate(context, 2023, 2, 29))\n\
             Record(context, ScriptLib.GetServerTimeByDate(context, 2023, 13, 1))",
        );
        assert_eq!(log, ["7 1704038400", "7 1709136000", "7 0", "7 0"]);
    }

    #[test]
    fn server_time_by_week_counts_local_monday_as_one() {
        let week = "Record(context, ScriptLib.GetServerTimeByWeek(context))";
        // 2024-01-07 is a Sunday; 20:00 UTC is already Monday at UTC+8.
        let sunday_evening = 1_704_657_600_000;
        assert_eq!(
            run("UTC", |world| at(world, 1_704_067_200_000), week),
            ["7 1"]
        );
        assert_eq!(run("UTC", |world| at(world, sunday_evening), week), ["7 7"]);
        assert_eq!(
            run("Asia/Shanghai", |world| at(world, sunday_evening), week),
            ["7 1"]
        );
    }

    #[test]
    fn the_gmt_offset_is_in_seconds_and_wraps_below_zero_as_a_u32() {
        let offset = "Record(context, ScriptLib.GetGmtOffset(context))";
        assert_eq!(run("Asia/Shanghai", |_| {}, offset), ["7 28800"]);
        assert_eq!(run("Etc/GMT+1", |_| {}, offset), ["7 4294963696"]);
    }

    #[test]
    fn scene_time_is_the_scene_clock_in_seconds_and_the_offset_is_the_reset_hour() {
        let script = group_script(
            &[],
            &[("EVENT_LUA_NOTIFY", "action_call")],
            "function action_call(context, evt)\n\
                 Record(context, ScriptLib.GetSceneTimeSeconds(context))\n\
                 Record(context, ScriptLib.GetTimeOffsetSec(context))\n\
             end",
        );
        let mut harness = Harness::new(&[(7, &script)]);
        let group = harness.load(7);
        let now = harness.world.resource::<WallClock>().now();
        harness
            .world
            .entity_mut(harness.scene)
            .insert(PausableClock::new(62_999, now));
        harness.world.insert_resource(DailyRules {
            reset_hour: 5,
            ..DailyRules::default()
        });

        harness.notify(group);

        assert_eq!(harness.log(), ["7 62", "7 18000"]);
    }

    #[test]
    fn the_scene_uid_list_holds_the_players_in_the_scene() {
        let script = group_script(
            &[],
            &[("EVENT_LUA_NOTIFY", "action_uids")],
            "function action_uids(context, evt)\n\
                 local uids = ScriptLib.GetSceneUidList(context)\n\
                 Record(context, #uids .. ' ' .. tostring(uids[1]))\n\
             end",
        );
        let mut harness = Harness::new(&[(7, &script)]);
        let group = harness.load(7);
        harness.notify(group);
        harness.enter_owner();
        harness.notify(group);
        assert_eq!(
            harness.log(),
            ["7 0 nil".to_owned(), format!("7 1 {}", OWNER.0)]
        );
    }
}
