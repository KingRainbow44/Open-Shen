use open_shen_lua::mlua::{self, Lua, Table};
use open_shen_types::Uid;
use open_shen_world_scene::movement::route::{PointArrayMove, move_avatar_by_point_array};

use crate::bind::bind;
use crate::bind::cx::ScriptCx;
use crate::error::ScriptError;
use crate::fns::{bad, status};

pub(in crate::fns) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(lua, lib, "MoveAvatarByPointArray", move_avatar)?;
    bind(
        lua,
        lib,
        "MoveAvatarByPointArrayWithTemplate",
        move_avatar_with_template,
    )
}

fn move_avatar(
    cx: &mut ScriptCx,
    (uid, point_array_id, point_ids, params, client_params): (u32, u32, Table, Table, String),
) -> Result<i64, ScriptError> {
    let mv = PointArrayMove {
        uid: Uid(uid),
        point_array_id,
        points: point_list(&point_ids)?,
        speed: speed(&params),
        template_id: template_of(&client_params),
        client_params,
    };
    Ok(status(
        move_avatar_by_point_array(cx.world, cx.frame.scene, mv).is_ok(),
    ))
}

fn move_avatar_with_template(
    cx: &mut ScriptCx,
    (uid, point_array_id, point_ids, template_id, params): (u32, u32, Table, u32, Table),
) -> Result<i64, ScriptError> {
    let mv = PointArrayMove {
        uid: Uid(uid),
        point_array_id,
        points: point_list(&point_ids)?,
        speed: speed(&params),
        template_id,
        client_params: String::new(),
    };
    Ok(status(
        move_avatar_by_point_array(cx.world, cx.frame.scene, mv).is_ok(),
    ))
}

/// The client's route template for an old mark: `TeleportHighway` for 1, `Singularity` for 2.
///
/// The 7.3 client reads no mark any more, and a route without a template hides the avatar.
fn template_of(client_params: &str) -> u32 {
    if client_params.contains("\"MarkType\":1") {
        10
    } else if client_params.contains("\"MarkType\":2") {
        11
    } else {
        0
    }
}

fn point_list(point_ids: &Table) -> Result<Vec<u32>, ScriptError> {
    point_ids
        .sequence_values()
        .collect::<mlua::Result<_>>()
        .map_err(|error| bad("point_id_list", &error))
}

/// A table without a numeric `speed` reads 0.
fn speed(params: &Table) -> f32 {
    params
        .get::<Option<f32>>("speed")
        .ok()
        .flatten()
        .unwrap_or(0.0)
}

#[cfg(test)]
mod tests {
    use open_shen_ecs::prelude::*;
    use open_shen_proto::game::{AvatarFollowRouteNotify, route_point};
    use open_shen_resources::{
        PlatformPoint, PointArray, ScenePointArrays, SceneRow, SceneTables, Table as ResourceTable,
    };
    use open_shen_types::{SceneId, SceneType, Vec3};

    use super::template_of;
    use crate::testing::{Harness, OWNER};

    const ROUTE: &str = r#"
regions = {
    { config_id = 1, shape = RegionShape.SPHERE, radius = 10, pos = { x = 150, y = 0, z = 150 } },
}
triggers = {
    { config_id = 100, name = "enter", event = EventType.EVENT_ENTER_REGION, source = "", action = "action_enter", trigger_count = 0 },
}
init_config = { suite = 1 }
suites = { { regions = { 1 }, triggers = { "enter" }, rand_weight = 100 } }
"#;

    /// Scene 3's point array 7: point 1 at x 150, z 160, then point 2 at x 160, z 160.
    fn route_tables() -> SceneTables {
        let point = |point_id, x| PlatformPoint {
            point_id,
            position: Vec3::new(x, 0.0, 160.0),
            velocity: 3.0,
            ..PlatformPoint::default()
        };

        let array = PointArray {
            point_array_id: 7,
            platform_point_list: vec![point(1, 150.0), point(2, 160.0)],
            ..PointArray::default()
        };

        let mut point_arrays = ScenePointArrays::default();
        point_arrays
            .insert("scene3_point_array.json", SceneId(3), vec![array])
            .unwrap();
        let scene = SceneRow {
            id: SceneId(3),
            scene_type: SceneType::World,
            ..SceneRow::default()
        };

        SceneTables {
            scenes: ResourceTable::from_rows("SceneExcelConfigData.json", vec![scene]).unwrap(),
            point_arrays,
            ..SceneTables::default()
        }
    }

    /// The owner's avatar walks into region 1.
    ///
    /// `body` runs in its enter action.
    fn entered(body: &str) -> Harness {
        let script = format!("{ROUTE}\nfunction action_enter(context, evt)\n{body}\nend");
        let mut harness = Harness::new(&[(7, &script)]);
        harness.set_scene_tables(route_tables());
        harness.load(7);
        harness.enter_owner();
        let avatar = harness.avatar(Vec3::new(600.0, 0.0, 600.0));
        harness.tick();
        harness.log();
        harness.world.resource_mut::<Outbox>().take();
        harness.walk(avatar, Vec3::new(152.0, 0.0, 150.0));

        harness
    }

    fn follow_routes(harness: &mut Harness) -> Vec<AvatarFollowRouteNotify> {
        harness
            .world
            .resource_mut::<Outbox>()
            .take()
            .into_iter()
            .filter_map(|sent| AvatarFollowRouteNotify::try_from(sent.packet).ok())
            .collect()
    }

    #[test]
    fn an_old_mark_picks_its_template() {
        let marks = [
            r#"{"MarkType":1}"#,
            r#"{"MarkType":2,"IgnoreCollisionWhenEnter":true}"#,
            "{}",
        ];
        assert_eq!(marks.map(template_of), [10, 11, 0]);
    }

    #[test]
    fn both_variants_send_the_route_with_their_template_and_params() {
        let mut harness = entered(&format!(
            "Record(context, ScriptLib.MoveAvatarByPointArray(context, {owner}, 7, {{1, 2}}, {{speed = 10}}, \"{{}}\"))\n\
             Record(context, ScriptLib.MoveAvatarByPointArrayWithTemplate(context, {owner}, 7, {{2}}, 300, {{4, 60}}))",
            owner = OWNER.0
        ));

        assert_eq!(harness.log(), ["7 0", "7 0"]);
        let sent = follow_routes(&mut harness);
        let picked: Vec<(u32, &str, usize)> = sent
            .iter()
            .map(|notify| {
                let points = notify.route.as_ref().unwrap().route_points.len();
                (notify.template_id, notify.client_params.as_str(), points)
            })
            .collect();
        assert_eq!(picked, [(0, "{}", 4), (300, "", 2)]);
        let velocity = |notify: &AvatarFollowRouteNotify| {
            notify.route.as_ref().unwrap().route_points[1]
                .move_params
                .clone()
        };

        assert_eq!(
            velocity(&sent[0]),
            Some(route_point::MoveParams::Velocity(10.0))
        );
        assert_eq!(
            velocity(&sent[1]),
            Some(route_point::MoveParams::Velocity(3.0))
        );
    }

    #[test]
    fn an_unknown_point_or_another_uid_answers_minus_one() {
        let mut harness = entered(&format!(
            "Record(context, ScriptLib.MoveAvatarByPointArray(context, {owner}, 7, {{9}}, {{}}, \"\"))\n\
             Record(context, ScriptLib.MoveAvatarByPointArray(context, 99, 7, {{1}}, {{}}, \"\"))\n\
             Record(context, ScriptLib.MoveAvatarByPointArray(context, {owner}, 7, {{}}, {{}}, \"\"))",
            owner = OWNER.0
        ));
        assert_eq!(harness.log(), ["7 -1", "7 -1", "7 -1"]);
        assert!(follow_routes(&mut harness).is_empty());
    }
}
