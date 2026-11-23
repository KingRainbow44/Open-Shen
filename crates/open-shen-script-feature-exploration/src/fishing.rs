use open_shen_ecs::prelude::*;
use open_shen_lua::mlua::{self, Lua, Table};
use open_shen_script::{ScriptCx, ScriptError, bind};
use open_shen_types::Uid;
use open_shen_world_gadget::fish_pool::{self, Notify};
use open_shen_world_scene::enter::ScenePresence;

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(lua, lib, "StopFishing", stop_fishing)
}

/// Official `exitCurFishPool` on the uid's player: 048's fish pool exit, notified.
fn stop_fishing(cx: &mut ScriptCx, uid: u32) -> Result<i64, ScriptError> {
    let uid = Uid(uid);
    let player = cx.world.resource::<PlayerIndex>().get(uid);
    let in_frame = player.filter(|player| {
        cx.world
            .get::<ScenePresence>(*player)
            .is_some_and(|presence| presence.scene == cx.frame.scene)
    });
    let Some(player) = in_frame else {
        return Err(ScriptError::NoPlayer(uid));
    };

    fish_pool::exit(cx.world, player, Notify::Send);
    Ok(0)
}

#[cfg(test)]
mod tests {
    use crate::testing::Harness;

    #[test]
    fn stop_fishing_needs_the_player_in_the_frames_scene() {
        let mut harness = Harness::new(
            "Record(context, ScriptLib.StopFishing(context, 1))
             Record(context, ScriptLib.StopFishing(context, 99))",
        );

        assert_eq!(harness.call(), ["0", "-1"]);
    }
}
