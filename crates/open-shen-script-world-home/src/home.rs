use open_shen_lua::mlua::{self, Lua, Table};
use open_shen_script::{ScriptCx, ScriptError, bind};
use open_shen_types::Uid;
use open_shen_world_home::records;
use open_shen_world_play::gallery::{self, GalleryId};
use open_shen_world_scene::scene::players_in_scene;

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(lua, lib, "StartHomeGallery", start_home_gallery)?;
    bind(lua, lib, "UpdateStakeHomePlayRecord", update_stake_record)
}

/// Official `StartHomeGallery`: every player of the frame's scene joins, `owner_uid` owns it.
fn start_home_gallery(
    cx: &mut ScriptCx,
    (gallery_id, owner_uid): (u32, u32),
) -> Result<i64, ScriptError> {
    let scene = cx.frame.scene;
    let players = players_in_scene(cx.world, scene);
    let (id, owner) = (GalleryId(gallery_id), Uid(owner_uid));
    gallery::start_home(cx.world, scene, id, players, owner).map_err(|error| {
        ScriptError::BadArgument {
            name: "gallery_id",
            message: error.to_string(),
        }
    })?;

    Ok(0)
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
    use open_shen_types::GroupId;
    use open_shen_world_scene::kind::SceneKind;

    use crate::testing::Harness;

    #[test]
    fn start_home_gallery_starts_one_gallery_on_the_group_its_piece_names() {
        let call = "Record(context, ScriptLib.StartHomeGallery(context, 410002, 1))
                    Record(context, ScriptLib.StartHomeGallery(context, 410002, 1))";
        let mut home = Harness::new(SceneKind::HomeWorld, call);
        home.stand_owner_in_scene();

        assert_eq!(home.call(), ["0", "-1"]);
        assert_eq!(home.home_gallery_group(), Some(GroupId(7)));
    }

    #[test]
    fn start_home_gallery_is_minus_one_outside_a_home_or_for_an_absent_owner() {
        let call = "Record(context, ScriptLib.StartHomeGallery(context, 410002, 1))";
        let mut home = Harness::new(SceneKind::HomeWorld, call);
        let mut big_world = Harness::new(SceneKind::BigWorld, call);
        big_world.stand_owner_in_scene();

        assert_eq!(home.call(), ["-1"]);
        assert_eq!(big_world.call(), ["-1"]);
    }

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
