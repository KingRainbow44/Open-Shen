use open_shen_ecs::prelude::*;
use open_shen_lua::mlua::{self, Lua, Table};
use open_shen_player_core::basic::daily::DailyRules;
use open_shen_types::{SceneId, Uid};
use open_shen_world_scene::ids::WeatherAreaId;
use open_shen_world_scene::kind::SceneKind;
use open_shen_world_scene::scene::{SceneRoot, players_in_scene};
use open_shen_world_scene::time::{MINUTES_PER_DAY, game_minutes};
use open_shen_world_scene::weather::{self, close_weather_area, open_weather_area};
use tracing::trace;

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
    bind(lua, lib, "SwitchSceneEnvAnimal", switch_scene_env_animal)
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

fn frame_scene_id(cx: &ScriptCx) -> Result<SceneId, ScriptError> {
    cx.world
        .get::<SceneRoot>(cx.frame.scene)
        .map(|root| root.id)
        .ok_or(ScriptError::BadArgument {
            name: "context",
            message: "no scene".to_owned(),
        })
}

/// Official -1 off the big world or past type 2; no env animal spawner exists to switch yet.
fn switch_scene_env_animal(cx: &mut ScriptCx, kind: u32) -> Result<i64, ScriptError> {
    let big_world = cx
        .world
        .get::<SceneRoot>(cx.frame.scene)
        .is_some_and(|root| root.kind == SceneKind::BigWorld);
    if !big_world || kind > 2 {
        return Err(ScriptError::BadArgument {
            name: "type",
            message: format!("{kind} off the big world or past 2"),
        });
    }
    trace!("group {} switched env animals to {kind}", cx.frame.group_id);

    Ok(0)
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
    let offset = gmt_offset_secs(cx.world);
    let secs = local_midnight(year, month, day, offset).map_or(0, |secs| secs as u32);
    Ok(secs.into())
}

/// Official `getTimeWeekDay`: Monday 1 to Sunday 7, local time.
fn get_server_time_by_week(cx: &mut ScriptCx, (): ()) -> Result<i64, ScriptError> {
    let now = i64::try_from(cx.world.resource::<WallClock>().now().0 / 1000).unwrap_or(i64::MAX);
    // The epoch fell on a Thursday, three days after a Monday.
    let since_monday = now + gmt_offset_secs(cx.world) + 3 * DAY_SECS;
    Ok(since_monday.rem_euclid(7 * DAY_SECS) / DAY_SECS + 1)
}

/// Official returns the offset as `uint32_t`, so west of UTC wraps.
fn get_gmt_offset(cx: &mut ScriptCx, (): ()) -> Result<i64, ScriptError> {
    Ok((gmt_offset_secs(cx.world) as u32).into())
}

const DAY_SECS: i64 = 86_400;

/// Official `TimeUtils::gmtoff`: the region's offset, 0 in a world without `DailyRules`.
fn gmt_offset_secs(world: &World) -> i64 {
    world
        .get_resource::<DailyRules>()
        .map_or(0, |rules| i64::from(rules.utc_offset_minutes) * 60)
}

/// Unix seconds of local midnight; a date `timegm` would roll over is `None`, as official.
fn local_midnight(year: i32, month: i32, day: i32, offset_secs: i64) -> Option<i64> {
    let month = u32::try_from(month)
        .ok()
        .filter(|month| (1..=12).contains(month))?;
    let day = u32::try_from(day)
        .ok()
        .filter(|day| (1..=days_in_month(year, month)).contains(day))?;
    Some(days_from_civil(year.into(), month, day) * DAY_SECS - offset_secs)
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
    use open_shen_ecs::prelude::*;
    use open_shen_lua::ScriptEvent;
    use open_shen_player_core::basic::daily::DailyRules;
    use open_shen_types::UnixMillis;
    use open_shen_world_group::consts::EventType;
    use open_shen_world_scene::ids::WeatherAreaId;
    use open_shen_world_scene::kind::SceneKind;
    use open_shen_world_scene::scene::SceneRoot;
    use open_shen_world_scene::time::force_set_game_time;
    use open_shen_world_scene::weather::PlayerWeather;

    use crate::testing::{Harness, OWNER, group_script};

    /// Runs `call` once after `setup`, offset `utc_offset_minutes`; the log.
    fn run(utc_offset_minutes: i16, setup: impl FnOnce(&mut World), call: &str) -> Vec<String> {
        let script = group_script(
            &[],
            &[("EVENT_LUA_NOTIFY", "action_call")],
            &format!("function action_call(context, evt)\n{call}\nend"),
        );
        let mut harness = Harness::new(&[(7, &script)]);
        let group = harness.load(7);
        harness.world.insert_resource(DailyRules {
            reset_hour: 4,
            utc_offset_minutes,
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

        let log = run(0, |_| {}, &calls.join("\n"));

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

    fn at(world: &mut World, unix_ms: u64) {
        world.resource_mut::<WallClock>().set(UnixMillis(unix_ms));
    }

    #[test]
    fn the_owner_uid_and_the_game_hour_come_from_the_world() {
        let log = run(
            0,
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
            480,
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
        assert_eq!(run(0, |world| at(world, 1_704_067_200_000), week), ["7 1"]);
        assert_eq!(run(0, |world| at(world, sunday_evening), week), ["7 7"]);
        assert_eq!(run(480, |world| at(world, sunday_evening), week), ["7 1"]);
    }

    #[test]
    fn the_gmt_offset_is_in_seconds_and_wraps_below_zero_as_a_u32() {
        let offset = "Record(context, ScriptLib.GetGmtOffset(context))";
        assert_eq!(run(480, |_| {}, offset), ["7 28800"]);
        assert_eq!(run(-60, |_| {}, offset), ["7 4294963696"]);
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
            utc_offset_minutes: 0,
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

    #[test]
    fn switch_scene_env_animal_takes_types_up_to_two_in_the_big_world_only() {
        let calls =
            "for kind = 0, 3 do Record(context, ScriptLib.SwitchSceneEnvAnimal(context, kind)) end";
        assert_eq!(run(0, |_| {}, calls), ["7 0", "7 0", "7 0", "7 -1"]);

        let dungeon = |world: &mut World| {
            let mut roots = world.query::<&mut SceneRoot>();
            for mut root in roots.iter_mut(world) {
                root.kind = SceneKind::Dungeon;
            }
        };
        assert_eq!(run(0, dungeon, calls), ["7 -1", "7 -1", "7 -1", "7 -1"]);
    }
}
