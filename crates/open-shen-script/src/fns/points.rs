use open_shen_ecs::prelude::*;
use open_shen_lua::mlua::{self, Lua, Table};
use open_shen_player_core::scene_progress::{
    PointVisibility, lock_point, set_point_hidden, unfreeze_group_limit, unlock_point,
};
use open_shen_resources::TransPointType;
use open_shen_types::{PointId, SceneId};

use super::owner_player;
use super::scene::frame_scene_id;
use crate::bind::bind;
use crate::cx::ScriptCx;
use crate::error::ScriptError;

pub(super) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(lua, lib, "HideScenePoint", hide_scene_point)?;
    bind(lua, lib, "UnhideScenePoint", unhide_scene_point)?;
    bind(lua, lib, "UnlockScenePoint", unlock_scene_point)?;
    bind(lua, lib, "LockCurScenePoint", lock_cur_scene_point)?;
    bind(lua, lib, "UnfreezeGroupLimit", unfreeze)
}

fn hide_scene_point(cx: &mut ScriptCx, point_id: u32) -> Result<i64, ScriptError> {
    set_hidden(cx, point_id, PointVisibility::Hidden)
}

fn unhide_scene_point(cx: &mut ScriptCx, point_id: u32) -> Result<i64, ScriptError> {
    set_hidden(cx, point_id, PointVisibility::Shown)
}

fn set_hidden(
    cx: &mut ScriptCx,
    point_id: u32,
    visibility: PointVisibility,
) -> Result<i64, ScriptError> {
    let (owner, scene) = owner_scene(cx)?;
    set_point_hidden(cx.world, owner, scene, PointId(point_id), visibility);
    Ok(0)
}

fn unlock_scene_point(cx: &mut ScriptCx, point_id: u32) -> Result<i64, ScriptError> {
    let (owner, scene) = owner_scene(cx)?;
    if !unlock_point(cx.world, owner, scene, PointId(point_id)) {
        return Err(refused("cannot be unlocked", scene, point_id));
    }
    Ok(0)
}

/// Official locks only a trans point of type `PORTAL`.
fn lock_cur_scene_point(cx: &mut ScriptCx, point_id: u32) -> Result<i64, ScriptError> {
    let (owner, scene) = owner_scene(cx)?;
    let point = PointId(point_id);
    let data = &cx.world.resource::<GameData>().0;
    let portal = data
        .scene()
        .points
        .get(&scene)
        .and_then(|points| points.get(point))
        .is_some_and(|config| {
            config.kind.is_trans_point() && config.trans_type == TransPointType::Portal
        });
    if !portal {
        return Err(refused("is no portal", scene, point_id));
    }

    lock_point(cx.world, owner, scene, point);

    Ok(0)
}

fn unfreeze(cx: &mut ScriptCx, point_id: u32) -> Result<i64, ScriptError> {
    let (owner, scene) = owner_scene(cx)?;
    if !unfreeze_group_limit(cx.world, owner, scene, PointId(point_id)) {
        return Err(refused("has no config", scene, point_id));
    }
    Ok(0)
}

/// The owner's points of the frame's scene, as official `Scene::getOwnPlayer` keeps them.
fn owner_scene(cx: &ScriptCx) -> Result<(Entity, SceneId), ScriptError> {
    Ok((owner_player(cx)?, frame_scene_id(cx)?))
}

fn refused(why: &str, scene: SceneId, point_id: u32) -> ScriptError {
    ScriptError::BadArgument {
        name: "point_id",
        message: format!("point {point_id} of scene {scene} {why}"),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, HashMap};

    use open_shen_ecs::prelude::*;
    use open_shen_player_core::scene_progress::{fill_scene_point_rsp, is_point_unlocked};
    use open_shen_proto::game::GetScenePointRsp;
    use open_shen_resources::{
        ScenePoint, ScenePointKind, ScenePoints, SceneRow, SceneTables, Table as ResourceTable,
        TransPointType,
    };
    use open_shen_types::{PointId, SceneId, SceneType};

    use crate::testing::{Harness, OWNER, group_script};

    const TEYVAT: SceneId = SceneId(3);
    const WAYPOINT: u32 = 10;
    const PORTAL: u32 = 11;

    /// Runs `calls` once over scene 3's waypoint and portal; the log and the owner's points.
    fn run(calls: &str) -> (Harness, Vec<String>, GetScenePointRsp) {
        let script = group_script(
            &[],
            &[("EVENT_LUA_NOTIFY", "action_call")],
            &format!("function action_call(context, evt)\n{calls}\nend"),
        );
        let mut harness = Harness::new(&[(7, &script)]);
        let group = harness.load(7);
        let point = |trans_type| ScenePoint {
            kind: ScenePointKind::SceneTransPoint,
            trans_type,
            ..ScenePoint::default()
        };
        let points = BTreeMap::from([
            (PointId(WAYPOINT), point(TransPointType::Normal)),
            (PointId(PORTAL), point(TransPointType::Portal)),
        ]);
        let scene = SceneRow {
            id: TEYVAT,
            scene_type: SceneType::World,
            ..SceneRow::default()
        };
        harness.set_scene_tables(SceneTables {
            scenes: ResourceTable::from_rows("SceneExcelConfigData.json", vec![scene]).unwrap(),
            points: HashMap::from([(TEYVAT, ScenePoints { points })]),
            ..SceneTables::default()
        });

        harness.notify(group);

        let owner = harness.world.resource::<PlayerIndex>().get(OWNER).unwrap();
        let mut rsp = GetScenePointRsp {
            scene_id: TEYVAT.0,
            ..GetScenePointRsp::default()
        };
        fill_scene_point_rsp(&harness.world, owner, &mut rsp);
        let log = harness.log();
        (harness, log, rsp)
    }

    #[test]
    fn point_calls_act_for_the_owner_on_the_frames_scene() {
        let (harness, log, rsp) = run("Record(context, ScriptLib.HideScenePoint(context, 10))\n\
             Record(context, ScriptLib.UnhideScenePoint(context, 11))\n\
             Record(context, ScriptLib.UnlockScenePoint(context, 10))\n\
             Record(context, ScriptLib.UnlockScenePoint(context, 404))\n\
             Record(context, ScriptLib.UnfreezeGroupLimit(context, 10))\n\
             Record(context, ScriptLib.UnfreezeGroupLimit(context, 404))");

        assert_eq!(log, ["7 0", "7 0", "7 0", "7 -1", "7 0", "7 -1"]);
        let owner = harness.world.resource::<PlayerIndex>().get(OWNER).unwrap();
        assert!(is_point_unlocked(
            &harness.world,
            owner,
            TEYVAT,
            PointId(10)
        ));
        assert_eq!(rsp.hide_point_list, [WAYPOINT]);
        assert_eq!(rsp.unhide_point_list, [PORTAL]);
        assert_eq!(rsp.group_unlimit_point_list, [WAYPOINT]);
    }

    #[test]
    fn lock_cur_scene_point_locks_only_a_portal() {
        let (harness, log, rsp) = run(
            "Record(context, ScriptLib.LockCurScenePoint(context, 11))\n\
             Record(context, ScriptLib.LockCurScenePoint(context, 10))\n\
             Record(context, ScriptLib.LockCurScenePoint(context, 404))",
        );

        assert_eq!(log, ["7 0", "7 -1", "7 -1"]);
        let owner = harness.world.resource::<PlayerIndex>().get(OWNER).unwrap();
        assert!(!is_point_unlocked(
            &harness.world,
            owner,
            TEYVAT,
            PointId(PORTAL)
        ));
        assert_eq!(rsp.locked_point_list, [PORTAL]);
    }
}
