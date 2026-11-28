use open_shen_lua::mlua::{self, Lua, Table};
use open_shen_script::{ScriptCx, ScriptError, bind};
use open_shen_types::Uid;
use open_shen_world_home::records;

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(lua, lib, "UpdateStakeHomePlayRecord", update_stake_record)
}

/// Official `UpdateStakeHomePlayRecord`: a stake play on the frame's group, -1 when refused.
fn update_stake_record(cx: &mut ScriptCx, uid_list: Vec<u32>) -> Result<i64, ScriptError> {
    let uids: Vec<Uid> = uid_list.into_iter().map(Uid).collect();
    let (scene, group) = (cx.frame.scene, cx.frame.group_id);
    records::add_stake_play(cx.world, scene, group, &uids).map_err(|error| {
        ScriptError::BadArgument {
            name: "uid_list",
            message: error.to_string(),
        }
    })?;

    Ok(0)
}

#[cfg(test)]
mod tests {
    use open_shen_world_scene::kind::SceneKind;

    use crate::testing::Harness;

    #[test]
    fn update_stake_home_play_record_records_the_owner_standing_in_the_home() {
        let call = "Record(context, ScriptLib.UpdateStakeHomePlayRecord(context, { 1, 1 }))";
        let mut home = Harness::new(SceneKind::HomeWorld, call);
        home.stand_owner_in_scene();

        assert_eq!(home.call(), ["0"]);
        assert_eq!(home.stake_players(), [vec![1]]);
    }

    #[test]
    fn update_stake_home_play_record_is_minus_one_when_refused() {
        let call = "Record(context, ScriptLib.UpdateStakeHomePlayRecord(context, { 1 }))
                    Record(context, ScriptLib.UpdateStakeHomePlayRecord(context, {}))
                    Record(context, ScriptLib.UpdateStakeHomePlayRecord(context, 1))";
        let mut home = Harness::new(SceneKind::HomeWorld, call);
        let mut big_world = Harness::new(SceneKind::BigWorld, call);
        big_world.stand_owner_in_scene();

        assert_eq!(home.call(), ["-1", "-1", "-1"]);
        assert_eq!(big_world.call(), ["-1", "-1", "-1"]);
    }
}
