use open_shen_lua::mlua::{self, Lua, Table, Value};
use open_shen_script::{ScriptCx, ScriptError, bind};

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(lua, lib, "UpdateStakeHomePlayRecord", update_stake_record)
}

/// Official adds to the group's record, made from its furniture's type; nothing links the two.
fn update_stake_record(_cx: &mut ScriptCx, _uid_list: Value) -> Result<i64, ScriptError> {
    Err(ScriptError::BadArgument {
        name: "context",
        message: "no home group record: home furniture group configs are server-only".to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use open_shen_world_scene::kind::SceneKind;

    use crate::testing::Harness;

    #[test]
    fn update_stake_home_play_record_is_minus_one() {
        let call = "Record(context, ScriptLib.UpdateStakeHomePlayRecord(context, { 1 }))
                    Record(context, ScriptLib.UpdateStakeHomePlayRecord(context, {}))";
        let mut home = Harness::new(SceneKind::HomeWorld, call);
        let mut big_world = Harness::new(SceneKind::BigWorld, call);

        assert_eq!(home.call(), ["-1", "-1"]);
        assert_eq!(big_world.call(), ["-1", "-1"]);
    }
}
