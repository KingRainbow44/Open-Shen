use open_shen_ecs::prelude::*;
use open_shen_lua::mlua::{self, Lua, Table};
use open_shen_script::{OrZero, ScriptCx, ScriptError, bind};
use open_shen_types::Retcode;
use open_shen_world_scene::kind::SceneKind;
use open_shen_world_scene::scene::SceneRoot;

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(
        lua,
        lib,
        "EnterCustomDungeonOfficialEdit",
        enter_official_edit,
    )?;
    bind(lua, lib, "GetCurrentCustomDungeonForbidSkill", forbid_skill)?;
    bind(lua, lib, "GetCurrentCustomDungeonParamVec", param_vec)?;
    bind(lua, lib, "GetCustomDungeonCoinNum", coin_num)?;

    bind(lua, lib, "GetCustomDungeonOpenRoomVec", open_room_vec)
}

/// 11057 is the expected answer, not a failure: the owner is never in a custom dungeon.
fn enter_official_edit(cx: &mut ScriptCx, _room_id: u32) -> Result<i64, ScriptError> {
    let kind = cx
        .world
        .get::<SceneRoot>(cx.frame.scene)
        .map(|root| root.kind);
    if kind != Some(SceneKind::Dungeon) {
        return Err(ScriptError::BadArgument {
            name: "context",
            message: format!("{kind:?} is not a dungeon scene"),
        });
    }

    let uid = cx.frame.owner_uid;
    if cx.world.resource::<PlayerIndex>().get(uid).is_none() {
        return Err(ScriptError::NoPlayer(uid));
    }

    Ok(Retcode::NOT_IN_CUSTOM_DUNGEON.0.into())
}

fn param_vec(_cx: &mut ScriptCx, (): ()) -> Result<Vec<u32>, ScriptError> {
    Err(no_custom_dungeon())
}

fn forbid_skill(_cx: &mut ScriptCx, (): ()) -> Result<bool, ScriptError> {
    Err(no_custom_dungeon())
}

fn open_room_vec(_cx: &mut ScriptCx, (): ()) -> Result<Vec<u32>, ScriptError> {
    Err(no_custom_dungeon())
}

fn coin_num(_cx: &mut ScriptCx, (): ()) -> Result<OrZero, ScriptError> {
    Err(no_custom_dungeon())
}

/// Nothing enters a custom dungeon: its tables and stages are server-only.
fn no_custom_dungeon() -> ScriptError {
    ScriptError::BadArgument {
        name: "context",
        message: "no current custom dungeon: its tables and stages are server-only".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use open_shen_ecs::prelude::{PlayerIndex, PlayerUid};
    use open_shen_world_scene::kind::SceneKind;

    use crate::testing::{Harness, OWNER};

    #[test]
    fn enter_official_edit_is_not_in_custom_dungeon_in_a_dungeon_scene() {
        let mut harness = Harness::new(
            SceneKind::Dungeon,
            "Record(context, ScriptLib.EnterCustomDungeonOfficialEdit(context, 1))",
        );

        assert_eq!(harness.call(), ["11057"]);
    }

    #[test]
    fn enter_official_edit_is_minus_one_outside_a_dungeon_or_without_the_owner() {
        let call = "Record(context, ScriptLib.EnterCustomDungeonOfficialEdit(context, 1))";
        let mut big_world = Harness::new(SceneKind::BigWorld, call);
        let mut dungeon = Harness::new(SceneKind::Dungeon, call);
        let owner = dungeon.world.resource::<PlayerIndex>().get(OWNER).unwrap();
        dungeon.world.entity_mut(owner).remove::<PlayerUid>();

        assert_eq!(big_world.call(), ["-1"]);
        assert_eq!(dungeon.call(), ["-1"]);
    }

    #[test]
    fn the_custom_dungeon_reads_answer_no_current_custom_dungeon() {
        let mut harness = Harness::new(
            SceneKind::Dungeon,
            "Record(context, #ScriptLib.GetCurrentCustomDungeonParamVec(context))
             Record(context, ScriptLib.GetCurrentCustomDungeonForbidSkill(context))
             Record(context, #ScriptLib.GetCustomDungeonOpenRoomVec(context))
             Record(context, ScriptLib.GetCustomDungeonCoinNum(context))",
        );

        assert_eq!(harness.call(), ["0", "false", "0", "0"]);
    }
}
