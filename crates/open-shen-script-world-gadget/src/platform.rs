use open_shen_ecs::prelude::*;
use open_shen_lua::mlua::{self, IntoLuaMulti, Lua, MultiValue, Table};
use open_shen_script::{Ret, ScriptCx, ScriptError, bind};
use open_shen_types::{ConfigId, Vec3};
use open_shen_world_gadget::{
    GadgetError, PointArraySetup, RecordMode, RouteType, platform_point_array, point_array_point,
    set_point_array, set_route, set_route_index_to_next, start_platform, stop_platform,
};
use open_shen_world_group::group::MemberKind;
use open_shen_world_group::member;

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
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

/// A monster config id is -1: official gives it a monster route, which 049 has not built.
fn set_platform_point_array(
    cx: &mut ScriptCx,
    (config_id, point_array_id, point_ids, params): (u32, u32, Table, Option<Table>),
) -> Result<i64, ScriptError> {
    let gadget = own_gadget(cx, config_id)?;
    let point_ids: Vec<u32> = point_ids
        .sequence_values()
        .collect::<mlua::Result<_>>()
        .map_err(|error| bad("point_id_list", &error))?;
    let (route_type, turn_mode) = match &params {
        Some(params) => (
            params.get::<Option<i64>>("route_type"),
            params.get::<Option<bool>>("turn_mode"),
        ),
        None => (Ok(None), Ok(None)),
    };
    let route_type = route_type.map_err(|error| bad("route_type", &error))?;
    let route_type =
        RouteType::from_code(route_type.unwrap_or(0)).ok_or(ScriptError::BadArgument {
            name: "route_type",
            message: "not a `RouteType`".into(),
        })?;
    let turn_mode = turn_mode.map_err(|error| bad("turn_mode", &error))?;
    // Official ignores `getTableValue`'s result, so a wrong type keeps `None`.
    let record_mode = params
        .and_then(|params| params.get::<Option<i64>>("record_mode").ok().flatten())
        .map_or(RecordMode::None, RecordMode::from_code);

    let setup = PointArraySetup {
        point_array_id,
        point_ids,
        route_type,
        turn_mode: turn_mode.unwrap_or(false),
        record_mode,
    };
    set_point_array(cx.world, gadget, setup).map_err(refused)?;
    Ok(0)
}

/// Official `(retcode, pos, rot)`; the vectors are `{ x, y, z }` tables, zero on failure.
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

/// Official `{ point_array_id, point_id }`, empty for any platform not on a point array.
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
    ScriptError::BadArgument {
        name: "config_id",
        message: error.to_string(),
    }
}

fn bad(name: &'static str, error: &mlua::Error) -> ScriptError {
    ScriptError::BadArgument {
        name,
        message: error.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use open_shen_world_gadget::{Platform, PlatformKind, PlatformRun, RecordMode};

    use crate::testing::{Harness, PLAIN, PLATFORM, POINT_ARRAY};

    fn group(body: &str) -> String {
        format!(
            "gadgets = {{\n\
               {{ config_id = 1, gadget_id = {PLATFORM}, pos = {{ x = 150, y = 0, z = 150 }}, \
                  level = 1, route_id = 7, start_route = false }},\n\
               {{ config_id = 2, gadget_id = {PLAIN}, pos = {{ x = 151, y = 0, z = 150 }}, level = 1 }},\n\
               {{ config_id = 3, gadget_id = {PLAIN}, pos = {{ x = 152, y = 0, z = 150 }}, level = 1, \
                  is_use_point_array = true }},\n\
             }}\n\
             triggers = {{ {{ config_id = 100, name = \"call\", event = EventType.EVENT_LUA_NOTIFY, \
               source = \"\", action = \"action_call\", trigger_count = 0 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ 1, 2, 3 }}, triggers = {{ \"call\" }}, rand_weight = 100 }} }}\n\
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
