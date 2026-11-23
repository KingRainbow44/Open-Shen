use open_shen_ecs::prelude::*;
use open_shen_feature_activity::dungeon_context::opening_of_type;
use open_shen_lua::mlua::{self, Lua, Table};
use open_shen_resources::NewActivityType;
use open_shen_script::{ScriptCx, ScriptError, bind};
use tracing::debug;

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(
        lua,
        lib,
        "CrystalLinkDungeonTeamSetUp",
        dungeon_team_set_up,
    )
}

/// Official needs the owner's crystal link dungeon context, which only the unbuilt entry sets.
fn dungeon_team_set_up(
    cx: &mut ScriptCx,
    (team_id, params): (u32, Table),
) -> Result<i64, ScriptError> {
    let uid = cx.frame.owner_uid;
    let owner = cx.world.resource::<PlayerIndex>().get(uid);
    let owner = owner.ok_or(ScriptError::NoPlayer(uid))?;
    if opening_of_type(cx.world, owner, NewActivityType::CrystalLink).is_none() {
        return Err(refused("no opening crystal link activity"));
    }

    let progress: u32 = params.get("init_gallery_progress").unwrap_or(0);
    debug!("crystal link team {team_id} at progress {progress} not set up: no dungeon context");
    Err(refused(
        "no crystal link dungeon context: `CrystalLinkEnterDungeonReq` is not built",
    ))
}

fn refused(message: &str) -> ScriptError {
    ScriptError::BadArgument {
        name: "context",
        message: message.into(),
    }
}

#[cfg(test)]
mod tests {
    use crate::testing::{CRYSTAL_LINK, Harness, OTHER_DUNGEON};

    const SET_UP: &str = "Record(context, ScriptLib.CrystalLinkDungeonTeamSetUp(context, 1,
        { init_gallery_progress = 50 }))";

    #[test]
    fn team_set_up_answers_the_no_context_failure() {
        let mut harness = Harness::new(SET_UP);
        assert_eq!(harness.call(), ["-1"]);

        harness.open(CRYSTAL_LINK);
        assert_eq!(harness.call(), ["-1"]);
        harness.put_dungeon(OTHER_DUNGEON);
        assert_eq!(harness.call(), ["-1"]);
    }
}
