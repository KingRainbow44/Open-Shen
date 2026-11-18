use open_shen_ecs::prelude::*;
use open_shen_lua::mlua::{self, Lua, Table};
use open_shen_world_scene::scene::players_in_scene;

use crate::bind::bind;
use crate::cx::ScriptCx;
use crate::error::ScriptError;

pub(super) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(lua, lib, "GetSceneUidList", get_scene_uid_list)?;
    bind(lua, lib, "GetServerTime", get_server_time)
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
    use crate::testing::{Harness, OWNER, group_script};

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
