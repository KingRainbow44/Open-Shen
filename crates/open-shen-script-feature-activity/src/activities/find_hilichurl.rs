use open_shen_ecs::prelude::*;
use open_shen_feature_activity::activities::find_hilichurl::{
    finish_level, opening_find_hilichurl,
};
use open_shen_lua::mlua::{self, Lua, Table};
use open_shen_proto::game::CommonPlayerTipsNotify;
use open_shen_script::{ScriptCx, ScriptError, bind};
use open_shen_types::Uid;
use open_shen_world_scene::scene::players_in_scene;

const FINISH_TIP: &str = "UI_ACTIVITY_MIMITOMO_CHALLENGFINISH";

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(lua, lib, "FinishFindHilichurlLevel", finish_hilichurl_level)
}

/// Finishes the level for the frame's group.
///
/// The finish tip goes to the scene's players.
fn finish_hilichurl_level(cx: &mut ScriptCx, (): ()) -> Result<i64, ScriptError> {
    cx.group()?;

    let uid = cx.frame.owner_uid;
    let owner = cx.world.resource::<PlayerIndex>().get(uid);
    let owner = owner.ok_or(ScriptError::NoPlayer(uid))?;
    let activity = opening_find_hilichurl(cx.world, owner);
    let activity = activity.ok_or_else(|| refused("no opening find hilichurl activity"))?;

    let finished = finish_level(cx.world, owner, activity, cx.frame.group_id);
    finished.map_err(|refusal| refused(&format!("level not finished: {refusal:?}")))?;
    let notify = CommonPlayerTipsNotify {
        text_map_id_list: vec![FINISH_TIP.to_owned()],
        notify_type: 0,
        ..CommonPlayerTipsNotify::default()
    };

    let uids: Vec<Uid> = players_in_scene(cx.world, cx.frame.scene);
    send(cx.world, Recipient::Players(uids), notify);

    Ok(0)
}

fn refused(message: &str) -> ScriptError {
    ScriptError::BadArgument { name: "context", message: message.into() }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::CommonPlayerTipsNotify;

    use crate::testing::{HILICHURL, Harness};

    const FINISH: &str = "Record(context, ScriptLib.FinishFindHilichurlLevel(context))";

    #[test]
    fn a_level_finishes_only_from_its_own_group_in_day_order() {
        let mut harness = Harness::new(FINISH);
        harness.open(HILICHURL);
        harness.enter_scene();

        assert_eq!(harness.call(), ["0"]);

        let tips = harness.sent_of::<CommonPlayerTipsNotify>();
        assert_eq!(tips.len(), 1);
        assert_eq!(
            tips[0].text_map_id_list,
            ["UI_ACTIVITY_MIMITOMO_CHALLENGFINISH"]
        );
        assert_eq!(harness.call(), ["-1"]);
        assert!(harness.sent_of::<CommonPlayerTipsNotify>().is_empty());
    }

    #[test]
    fn a_level_is_minus_one_without_the_activity_or_the_frames_group() {
        let mut harness = Harness::new(FINISH);
        assert_eq!(harness.call(), ["-1"]);
        harness.open(HILICHURL);
        assert_eq!(harness.call_without_group(), ["-1"]);
    }
}
