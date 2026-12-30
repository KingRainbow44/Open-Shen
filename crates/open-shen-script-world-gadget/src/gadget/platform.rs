use open_shen_ecs::prelude::*;
use open_shen_lua::mlua::{self, FromLua, IntoLuaMulti, Lua, MultiValue, Table};
use open_shen_script::{Ret, ScriptCx, ScriptError, bind};
use open_shen_types::{ConfigId, Uid, Vec3};
use open_shen_world_gadget::{
    GadgetError, PointArraySetup, RecordMode, RouteType, place_player_train, platform_point_array,
    point_array_point, send_along_curve, set_monster_route, set_player_train_state,
    set_point_array, set_route, set_route_index_to_next, start_platform, stop_platform,
};
use open_shen_world_group::group::MemberKind;
use open_shen_world_group::member;

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(lua, lib, "MoveGadgetOnCurve", move_on_curve)?;
    bind(lua, lib, "PlacePlayerTrain", place_train)?;
    bind(lua, lib, "SetPlayerTrainState", set_train_state)?;
    bind(lua, lib, "StartPlatform", start)?;
    bind(lua, lib, "StopPlatform", stop)?;
    bind(lua, lib, "SetPlatformRouteId", set_platform_route_id)?;
    bind(lua, lib, "SetPlatformPointArray", set_platform_point_array)?;
    bind(
        lua,
        lib,
        "GetPlatformArrayInfoByPointId",
        get_platform_array_info_by_point_id,
    )?;
    bind(lua, lib, "GetPlatformPointArray", get_platform_point_array)?;
    bind(
        lua,
        lib,
        "SetPlatformRouteIndexToNext",
        set_platform_route_index_to_next,
    )
}

/// From the curve's first point, or from `start` where a script names one.
fn move_on_curve(
    cx: &mut ScriptCx,
    (config_id, curve_id, speed, start): (u32, u32, f32, Option<u32>),
) -> Result<i64, ScriptError> {
    let gadget = own_gadget(cx, config_id)?;
    let start = start.unwrap_or_default();
    send_along_curve(cx.world, gadget, curve_id, speed, start).map_err(refused)?;

    Ok(0)
}

/// A player's own train, at the start of a train curve and with the curves of `line` on its way.
fn place_train(
    cx: &mut ScriptCx,
    (uid, curve_id, line): (u32, u32, Table),
) -> Result<i64, ScriptError> {
    let line = line
        .sequence_values()
        .collect::<mlua::Result<Vec<u32>>>()
        .map_err(|error| bad("line", &error))?;
    place_player_train(cx.world, cx.frame.scene, Uid(uid), curve_id, line).map_err(refused)?;

    Ok(0)
}

fn set_train_state(cx: &mut ScriptCx, (uid, state): (u32, u32)) -> Result<i64, ScriptError> {
    set_player_train_state(cx.world, cx.frame.scene, Uid(uid), state).map_err(refused)?;

    Ok(0)
}

fn start(cx: &mut ScriptCx, config_id: u32) -> Result<i64, ScriptError> {
    let gadget = own_gadget(cx, config_id)?;
    start_platform(cx.world, gadget).map_err(refused)?;

    Ok(0)
}

fn stop(cx: &mut ScriptCx, config_id: u32) -> Result<i64, ScriptError> {
    let gadget = own_gadget(cx, config_id)?;
    stop_platform(cx.world, gadget).map_err(refused)?;

    Ok(0)
}

fn set_platform_route_id(
    cx: &mut ScriptCx,
    (config_id, route_id): (u32, u32),
) -> Result<i64, ScriptError> {
    let gadget = own_gadget(cx, config_id)?;
    set_route(cx.world, gadget, route_id).map_err(refused)?;

    Ok(0)
}

/// A gadget takes a point array platform, a monster a route.
fn set_platform_point_array(
    cx: &mut ScriptCx,
    (config_id, point_array_id, point_ids, params): (u32, u32, Table, Option<Table>),
) -> Result<i64, ScriptError> {
    let group = cx.group()?;
    let point_ids: Vec<u32> = point_ids
        .sequence_values()
        .collect::<mlua::Result<_>>()
        .map_err(|error| bad("point_id_list", &error))?;
    let setup = point_array_setup(point_array_id, point_ids, params.as_ref())?;

    let config = ConfigId(config_id);
    if let Some(gadget) = member(cx.world, group, MemberKind::Gadget, config) {
        set_point_array(cx.world, gadget, setup).map_err(refused)?;
    } else if let Some(monster) = member(cx.world, group, MemberKind::Monster, config) {
        set_monster_route(cx.world, monster, setup).map_err(refused)?;
    } else {
        return Err(ScriptError::NoEntity { group_id: cx.frame.group_id, config_id: config });
    }

    Ok(0)
}

fn point_array_setup(
    point_array_id: u32,
    point_ids: Vec<u32>,
    params: Option<&Table>,
) -> Result<PointArraySetup, ScriptError> {
    let route_type = param::<i64>(params, "route_type")?.unwrap_or(0);
    let route_type = RouteType::from_code(route_type).ok_or(ScriptError::BadArgument {
        name: "route_type",
        message: "not a `RouteType`".into(),
    })?;

    Ok(PointArraySetup {
        point_array_id,
        point_ids,
        route_type,
        turn_mode: param(params, "turn_mode")?.unwrap_or(false),
        speed_level: lenient_param(params, "speed_level").unwrap_or(0),
        arrive_range: lenient_param(params, "arrive_range").unwrap_or(0.0),
        record_mode: lenient_param::<i64>(params, "record_mode")
            .map_or(RecordMode::None, RecordMode::from_code),
    })
}

/// A wrong type keeps the default.
fn lenient_param<T: FromLua>(params: Option<&Table>, name: &'static str) -> Option<T> {
    params?.get::<Option<T>>(name).ok().flatten()
}

fn param<T: FromLua>(params: Option<&Table>, name: &'static str) -> Result<Option<T>, ScriptError> {
    let Some(params) = params else {
        return Ok(None);
    };

    params
        .get::<Option<T>>(name)
        .map_err(|error| bad(name, &error))
}

/// Answers `(retcode, pos, rot)`.
///
/// The vectors are `{ x, y, z }` tables, zero on failure.
struct PointInfo(i64, Vec3, Vec3);

impl Ret for PointInfo {
    fn failure() -> Self {
        Self(-1, Vec3::ZERO, Vec3::ZERO)
    }
}

impl IntoLuaMulti for PointInfo {
    fn into_lua_multi(self, lua: &Lua) -> mlua::Result<MultiValue> {
        let vector = |v: Vec3| {
            let table = lua.create_table()?;
            table.set("x", v.x)?;
            table.set("y", v.y)?;
            table.set("z", v.z)?;

            Ok::<_, mlua::Error>(table)
        };

        (self.0, vector(self.1)?, vector(self.2)?).into_lua_multi(lua)
    }
}

fn get_platform_array_info_by_point_id(
    cx: &mut ScriptCx,
    (point_array_id, point_id): (u32, u32),
) -> Result<PointInfo, ScriptError> {
    let point = point_array_point(cx.world, cx.frame.scene, point_array_id, point_id).ok_or(
        ScriptError::BadArgument {
            name: "point_id",
            message: format!("no point {point_id} in point array {point_array_id}"),
        },
    )?;
    Ok(PointInfo(0, point.position, point.rotation))
}

/// Answers `{ point_array_id, point_id }`, empty for any platform not on a point array.
fn get_platform_point_array(cx: &mut ScriptCx, config_id: u32) -> Result<Vec<u32>, ScriptError> {
    let gadget = own_gadget(cx, config_id)?;
    let at = platform_point_array(cx.world, gadget).map_err(refused)?;

    Ok(at.map_or_else(Vec::new, |(point_array_id, point_id)| {
        vec![point_array_id, point_id]
    }))
}

fn set_platform_route_index_to_next(cx: &mut ScriptCx, config_id: u32) -> Result<i64, ScriptError> {
    let gadget = own_gadget(cx, config_id)?;
    set_route_index_to_next(cx.world, gadget).map_err(refused)?;

    Ok(0)
}

fn own_gadget(cx: &ScriptCx, config_id: u32) -> Result<Entity, ScriptError> {
    let group = cx.group()?;
    member(cx.world, group, MemberKind::Gadget, ConfigId(config_id)).ok_or(ScriptError::NoEntity {
        group_id: cx.frame.group_id,
        config_id: ConfigId(config_id),
    })
}

fn refused(error: GadgetError) -> ScriptError {
    ScriptError::BadArgument { name: "config_id", message: error.to_string() }
}

fn bad(name: &'static str, error: &mlua::Error) -> ScriptError {
    ScriptError::BadArgument { name, message: error.to_string() }
}

#[cfg(test)]
mod tests {
    use open_shen_types::SceneId;
    use open_shen_world_gadget::{
        Gadget, GadgetStateComp, MonsterRoute, Platform, PlatformKind, PlatformRun,
    };
    use open_shen_world_scene::enter::ScenePresence;
    use open_shen_world_scene::events::SceneInitFinished;
    use open_shen_world_scene::kind::SceneKind;

    use super::*;
    use crate::testing::{
        BIG_WORLD, HILI, Harness, OWNER, PLAIN, PLATFORM, PLAYER_TRAIN, POINT_ARRAY, TRAIN_CURVE,
    };

    fn group(body: &str) -> String {
        format!(
            "gadgets = {{\n\
               {{ config_id = 1, gadget_id = {PLATFORM}, pos = {{ x = 150, y = 0, z = 150 }}, \
                  level = 1, route_id = 7, start_route = false }},\n\
               {{ config_id = 2, gadget_id = {PLAIN}, pos = {{ x = 151, y = 0, z = 150 }}, level = 1 }},\n\
               {{ config_id = 3, gadget_id = {PLAIN}, pos = {{ x = 152, y = 0, z = 150 }}, level = 1, \
                  is_use_point_array = true }},\n\
             }}\n\
             monsters = {{ {{ config_id = 4, monster_id = {HILI}, pos = {{ x = 153, y = 0, z = 150 }}, \
                level = 1 }} }}\n\
             triggers = {{ {{ config_id = 100, name = \"call\", event = EventType.EVENT_LUA_NOTIFY, \
               source = \"\", action = \"action_call\", trigger_count = 0 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ 1, 2, 3 }}, monsters = {{ 4 }}, triggers = {{ \"call\" }}, rand_weight = 100 }} }}\n\
             function action_call(context, evt)\n{body}\nend\n"
        )
    }

    fn run(body: &str) -> (Harness, bevy_ecs::entity::Entity) {
        let source = group(body);
        let mut harness = Harness::new(&[(7, source.as_str())]);
        let own = harness.load(7);
        harness.notify(own);

        (harness, own)
    }

    fn platform(harness: &Harness, own: bevy_ecs::entity::Entity, config: u32) -> Platform {
        let gadget = harness.gadget(own, config).unwrap();
        harness.world.get::<Platform>(gadget).unwrap().clone()
    }

    #[test]
    fn a_script_places_the_train_of_a_player_in_its_scene_and_sets_its_state() {
        let source = group(&format!(
            "local line = {{ {TRAIN_CURVE} }}\n\
             Record(context, ScriptLib.SetPlayerTrainState(context, {OWNER}, 902))\n\
             Record(context, ScriptLib.PlacePlayerTrain(context, 99, {TRAIN_CURVE}, line))\n\
             Record(context, ScriptLib.PlacePlayerTrain(context, {OWNER}, 7, line))\n\
             Record(context, ScriptLib.PlacePlayerTrain(context, {OWNER}, {TRAIN_CURVE}, line))\n\
             Record(context, ScriptLib.SetPlayerTrainState(context, {OWNER}, 902))"
        ));
        let mut harness = Harness::new(&[(7, source.as_str())]);
        let own = harness.load(7);
        let scene = harness.scene();
        join(&mut harness, scene, BIG_WORLD);

        harness.notify(own);

        assert_eq!(harness.log(), ["-1", "-1", "-1", "0", "0"]);
        assert_eq!(train_states(&mut harness), [902]);
    }

    fn join(harness: &mut Harness, scene: Entity, scene_id: SceneId) {
        let presence = ScenePresence { scene, scene_id, kind: SceneKind::BigWorld };
        let player = harness.player();
        harness.world.entity_mut(player).insert(presence);
        let joined = SceneInitFinished { uid: OWNER, scene_id };
        emit(&mut harness.world, joined);
        harness.settle();
    }

    fn train_states(harness: &mut Harness) -> Vec<u32> {
        let mut gadgets = harness.world.query::<(&Gadget, &GadgetStateComp)>();

        gadgets
            .iter(&harness.world)
            .filter(|(gadget, _)| gadget.gadget_id == PLAYER_TRAIN)
            .map(|(_, state)| state.0)
            .collect()
    }

    /// A script that placed the train while its player was still loading in.
    fn placed_at_login() -> Harness {
        let (mut harness, _) = run(&format!(
            "Record(context, ScriptLib.PlacePlayerTrain(context, {OWNER}, {TRAIN_CURVE}, {{ {TRAIN_CURVE} }}))\n\
             Record(context, ScriptLib.SetPlayerTrainState(context, {OWNER}, 902))"
        ));
        assert_eq!(harness.log(), ["0", "0"]);
        assert!(train_states(&mut harness).is_empty());

        harness
    }

    #[test]
    fn a_train_placed_during_the_login_stands_there_once_its_player_joins() {
        let mut harness = placed_at_login();

        let scene = harness.scene();
        join(&mut harness, scene, BIG_WORLD);

        assert_eq!(train_states(&mut harness), [902]);
    }

    #[test]
    fn a_train_placed_during_the_login_is_dropped_if_its_player_joins_another_scene() {
        let mut harness = placed_at_login();

        let elsewhere = harness.world.spawn_empty().id();
        join(&mut harness, elsewhere, SceneId(1158));
        let scene = harness.scene();
        join(&mut harness, scene, BIG_WORLD);

        assert!(train_states(&mut harness).is_empty());
    }

    #[test]
    fn start_stop_and_route_bindings_drive_the_own_groups_platform() {
        let (mut harness, own) = run("Record(context, ScriptLib.StartPlatform(context, 1))\n\
             Record(context, ScriptLib.StartPlatform(context, 1))\n\
             Record(context, ScriptLib.StopPlatform(context, 1))\n\
             Record(context, ScriptLib.StopPlatform(context, 1))\n\
             Record(context, ScriptLib.SetPlatformRouteId(context, 1, 8))\n\
             Record(context, ScriptLib.SetPlatformRouteId(context, 1, 8))\n\
             Record(context, ScriptLib.SetPlatformRouteId(context, 1, 0))\n\
             Record(context, ScriptLib.StartPlatform(context, 2))\n\
             Record(context, ScriptLib.StopPlatform(context, 99))\n\
             Record(context, ScriptLib.SetPlatformRouteId(context, 3, 8))\n\
             Record(context, ScriptLib.StartPlatform(context, 3))");
        assert_eq!(
            harness.log(),
            ["0", "0", "0", "0", "0", "0", "-1", "-1", "-1", "-1", "-1"]
        );
        let held = platform(&harness, own, 1);
        assert_eq!((held.route_id, held.run), (8, PlatformRun::Stopped));
    }

    #[test]
    fn set_platform_point_array_starts_the_route_from_the_listed_points() {
        let (mut harness, own) = run(&format!(
            "Record(context, ScriptLib.SetPlatformPointArray(context, 3, {POINT_ARRAY}, {{ 3, 1 }}, \
               {{ route_type = RouteType.Loop, turn_mode = false }}))\n\
             Record(context, ScriptLib.SetPlatformPointArray(context, 3, {POINT_ARRAY}, {{ 1, 9 }}, {{}}))\n\
             Record(context, ScriptLib.SetPlatformPointArray(context, 3, 901, {{ 1 }}, {{}}))\n\
             Record(context, ScriptLib.SetPlatformPointArray(context, 3, {POINT_ARRAY}, {{ 1, 'x' }}, {{}}))\n\
             Record(context, ScriptLib.SetPlatformPointArray(context, 1, {POINT_ARRAY}, {{ 1 }}, {{}}))\n\
             Record(context, ScriptLib.SetPlatformPointArray(context, 2, {POINT_ARRAY}, {{ 1 }}, {{}}))\n\
             local many = {{}}\n\
             for i = 1, 1001 do many[i] = 1 end\n\
             Record(context, ScriptLib.SetPlatformPointArray(context, 3, {POINT_ARRAY}, many, {{}}))\n\
             Record(context, ScriptLib.SetPlatformPointArray(context, 3, {POINT_ARRAY}, {{}}, {{}}))\n\
             Record(context, ScriptLib.SetPlatformPointArray(context, 3, 901, {{}}))"
        ));
        assert_eq!(
            harness.log(),
            ["0", "-1", "-1", "-1", "-1", "-1", "-1", "-1", "-1"]
        );
        let held = platform(&harness, own, 3);
        assert_eq!(
            (held.kind, held.run),
            (PlatformKind::PointArray, PlatformRun::Running)
        );
        let array = held.point_array.unwrap();
        assert_eq!(array.point_array_id, POINT_ARRAY);
        assert_eq!(array.route.route_type, 2);
        let xs: Vec<f32> = array
            .route
            .route_points
            .iter()
            .map(|point| point.position.as_ref().unwrap().x)
            .collect();
        assert_eq!(xs, [170.0, 150.0]);
    }

    #[test]
    fn set_platform_point_array_on_a_monster_gives_it_a_route() {
        let (mut harness, own) = run(&format!(
            "Record(context, ScriptLib.SetPlatformPointArray(context, 4, {POINT_ARRAY}, {{ 1, 3 }}, \
               {{ route_type = RouteType.Loop, speed_level = 2, arrive_range = 1.5 }}))\n\
             Record(context, ScriptLib.SetPlatformPointArray(context, 4, {POINT_ARRAY}, {{ 1, 9 }}))"
        ));
        assert_eq!(harness.log(), ["0", "-1"]);
        let monster = harness.monster(own, 4).unwrap();
        let held = harness.world.get::<MonsterRoute>(monster).unwrap();
        assert_eq!(held.point_array_id, POINT_ARRAY);
        let route = &held.route;
        assert_eq!(
            (route.route_type, route.speed_level, route.arrive_range),
            (2, 2, 1.5)
        );
        let xs: Vec<f32> = route
            .route_points
            .iter()
            .map(|point| point.position.as_ref().unwrap().x)
            .collect();
        assert_eq!(xs, [150.0, 170.0]);
    }

    #[test]
    fn a_wrong_typed_speed_level_or_arrive_range_routes_the_monster_with_the_default() {
        let (mut harness, own) = run(&format!(
            "Record(context, ScriptLib.SetPlatformPointArray(context, 4, {POINT_ARRAY}, {{ 1, 3 }}, \
               {{ speed_level = 'x', arrive_range = {{}} }}))"
        ));
        assert_eq!(harness.log(), ["0"]);
        let monster = harness.monster(own, 4).unwrap();
        let route = &harness.world.get::<MonsterRoute>(monster).unwrap().route;
        assert_eq!((route.speed_level, route.arrive_range), (0, 0.0));
        assert_eq!(route.route_points.len(), 2);
    }

    #[test]
    fn a_point_array_route_defaults_to_one_way_without_turn_mode() {
        let (harness, own) = run(&format!(
            "ScriptLib.SetPlatformPointArray(context, 3, {POINT_ARRAY}, {{ 1, 2 }})"
        ));
        let route = platform(&harness, own, 3).point_array.unwrap().route;
        assert_eq!(route.route_type, 0);
        let last = route.route_points.last().unwrap();
        assert!(!last.has_reach_event);
        assert_eq!(last.position.as_ref().unwrap().x, 160.0);
    }

    #[test]
    fn set_platform_point_array_reads_record_mode_and_keeps_none_for_a_wrong_type() {
        let record_mode = |params: &str| {
            let (harness, own) = run(&format!(
                "ScriptLib.SetPlatformPointArray(context, 3, {POINT_ARRAY}, {{ 1, 2 }}, {params})"
            ));
            platform(&harness, own, 3).point_array.unwrap().record_mode
        };

        assert_eq!(
            record_mode("{ record_mode = RouteRecordMode.Prereach }"),
            RecordMode::Prereach
        );
        assert_eq!(record_mode("{ record_mode = 2 }"), RecordMode::Reach);
        assert_eq!(record_mode("{ record_mode = 'x' }"), RecordMode::None);
        assert_eq!(record_mode("{}"), RecordMode::None);
    }

    #[test]
    fn get_platform_array_info_by_point_id_returns_the_points_position_and_rotation() {
        let (mut harness, _) = run(&format!(
            "local ret, pos, rot = ScriptLib.GetPlatformArrayInfoByPointId(context, {POINT_ARRAY}, 2)\n\
             Record(context, ret .. ' ' .. pos.x .. ' ' .. pos.z .. ' ' .. rot.y)\n\
             ret, pos, rot = ScriptLib.GetPlatformArrayInfoByPointId(context, {POINT_ARRAY}, 9)\n\
             Record(context, ret .. ' ' .. pos.x .. ' ' .. rot.y)\n\
             ret, pos, rot = ScriptLib.GetPlatformArrayInfoByPointId(context, 901, 1)\n\
             Record(context, ret .. ' ' .. pos.x)"
        ));
        assert_eq!(
            harness.log(),
            ["0 160.0 150.0 90.0", "-1 0.0 0.0", "-1 0.0"]
        );
    }

    #[test]
    fn a_wrong_argument_type_returns_the_failure_triple_and_the_action_continues() {
        let (mut harness, _) = run(
            "local ret, pos = ScriptLib.GetPlatformArrayInfoByPointId(context, 'a', {})\n\
             Record(context, ret .. ' ' .. pos.x)\n\
             Record(context, ScriptLib.StartPlatform(context))",
        );
        assert_eq!(harness.log(), ["-1 0.0", "-1"]);
    }

    #[test]
    fn get_platform_point_array_names_a_point_array_platforms_array_and_point() {
        let (mut harness, _) = run(&format!(
            "local array = ScriptLib.GetPlatformPointArray(context, 3)\n\
             Record(context, #array .. ' ' .. array[1] .. ' ' .. array[2])\n\
             ScriptLib.SetPlatformPointArray(context, 3, {POINT_ARRAY}, {{ 2, 3 }})\n\
             array = ScriptLib.GetPlatformPointArray(context, 3)\n\
             Record(context, #array .. ' ' .. array[1] .. ' ' .. array[2])\n\
             Record(context, #ScriptLib.GetPlatformPointArray(context, 1))\n\
             Record(context, #ScriptLib.GetPlatformPointArray(context, 2))\n\
             Record(context, #ScriptLib.GetPlatformPointArray(context, 99))"
        ));
        let set = format!("2 {POINT_ARRAY} 0");
        assert_eq!(harness.log(), ["2 0 0", set.as_str(), "0", "0", "0"]);
    }

    #[test]
    fn set_platform_route_index_to_next_moves_only_a_stopped_platform_with_a_route() {
        let (mut harness, own) = run(
            "Record(context, ScriptLib.SetPlatformRouteIndexToNext(context, 1))\n\
             Record(context, ScriptLib.SetPlatformRouteIndexToNext(context, 2))\n\
             Record(context, ScriptLib.SetPlatformRouteIndexToNext(context, 3))\n\
             ScriptLib.StartPlatform(context, 1)\n\
             Record(context, ScriptLib.SetPlatformRouteIndexToNext(context, 1))",
        );
        assert_eq!(harness.log(), ["0", "-1", "-1", "-1"]);
        assert_eq!(platform(&harness, own, 1).start_index, 1);
    }
}
