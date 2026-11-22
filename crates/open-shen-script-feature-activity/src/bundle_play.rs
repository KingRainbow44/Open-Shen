use open_shen_ecs::prelude::*;
use open_shen_feature_activity::ActivityId;
use open_shen_feature_activity::lantern_rite::{self, opening_lantern_rite};
use open_shen_feature_activity::luminance::{self, opening_luminance};
use open_shen_feature_activity::vintage::{self, PresentRefusal, opening_vintage};
use open_shen_feature_exploration::group_link::bundle_of_group;
use open_shen_lua::mlua::{self, Lua, Table};
use open_shen_script::{OrZero, ScriptCx, ScriptError, bind};
use open_shen_types::GroupId;

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(lua, lib, "GetLanternRiteValue", lantern_rite_value)?;
    bind(lua, lib, "GetLunaRiteSacrificeNum", luna_rite_sacrifice_num)?;
    bind(lua, lib, "SetLanternRiteValue", set_lantern_rite_value)?;
    bind(
        lua,
        lib,
        "TryFinishLuminanceStoneChallengeStage",
        try_finish_luminance_stage,
    )?;
    bind(
        lua,
        lib,
        "VintageFinishGroupByPresentId",
        vintage_finish_group,
    )
}

fn lantern_rite_value(cx: &mut ScriptCx, (): ()) -> Result<OrZero, ScriptError> {
    let (owner, activity) = opening(cx, opening_lantern_rite)?;
    let value = lantern_rite::lua_use_value(cx.world, owner, activity);

    Ok(OrZero(i64::from(value)))
}

fn set_lantern_rite_value(cx: &mut ScriptCx, value: u32) -> Result<i64, ScriptError> {
    let (owner, activity) = opening(cx, opening_lantern_rite)?;
    lantern_rite::set_lua_use_value(cx.world, owner, activity, value);

    Ok(0)
}

/// Official checks the group first and answers -5 without it; a refused grant is its retcode.
fn vintage_finish_group(cx: &mut ScriptCx, present_id: u32) -> Result<i64, ScriptError> {
    if cx.group().is_err() {
        return Ok(-5);
    }
    let (owner, activity) = opening(cx, opening_vintage)?;
    match vintage::finish_present(cx.world, owner, activity, present_id) {
        Ok(()) => Ok(0),
        Err(PresentRefusal::Grant(code)) => Ok(i64::from(code.0)),
        Err(refusal) => Err(refused(refusal)),
    }
}

/// Official needs only the frame's group; `group_id` is a bundle lookup id, loaded or not.
fn try_finish_luminance_stage(cx: &mut ScriptCx, group_id: u32) -> Result<i64, ScriptError> {
    cx.group()?;
    let group = if group_id == 0 {
        cx.frame.group_id
    } else {
        GroupId(group_id)
    };
    let (owner, activity) = opening(cx, opening_luminance)?;
    let data = cx.world.resource::<GameData>().0.clone();
    let bundle = bundle_of_group(data.exploration(), group);
    let bundle = bundle.ok_or_else(|| ScriptError::BadArgument {
        name: "group_id",
        message: format!("group {} is in no bundle", group.0),
    })?;
    luminance::finish_stage(cx.world, owner, activity, bundle).map_err(refused)?;

    Ok(0)
}

/// Official counts `LunaRiteSacrificeReq` sacrifices, which a 7.2 client cannot send (079).
fn luna_rite_sacrifice_num(_: &mut ScriptCx, _area_id: u32) -> Result<OrZero, ScriptError> {
    Ok(OrZero(0))
}

/// The world owner (official `Scene::getOwnPlayer`) and its opening activity of one kind.
fn opening(
    cx: &mut ScriptCx,
    find: fn(&World, Entity) -> Option<ActivityId>,
) -> Result<(Entity, ActivityId), ScriptError> {
    let uid = cx.frame.owner_uid;
    let owner = cx.world.resource::<PlayerIndex>().get(uid);
    let owner = owner.ok_or(ScriptError::NoPlayer(uid))?;
    let activity = find(cx.world, owner).ok_or_else(|| ScriptError::BadArgument {
        name: "context",
        message: format!("no such activity is opening for {uid}"),
    })?;

    Ok((owner, activity))
}

fn refused(refusal: impl std::fmt::Debug) -> ScriptError {
    ScriptError::BadArgument {
        name: "context",
        message: format!("{refusal:?}"),
    }
}

#[cfg(test)]
mod tests {
    use open_shen_types::Retcode;

    use crate::testing::{
        FULL_PRESENT, Harness, LANTERN, LATE_PRESENT, LUMINANCE, PRESENT, UNLOADED_GROUP, VINTAGE,
    };

    fn opened(activity: u32, call: &str) -> Harness {
        let mut harness = Harness::new(call);
        harness.open(activity);
        harness
    }

    #[test]
    fn lantern_rite_value_is_0_until_set_and_needs_the_activity() {
        let mut harness = opened(
            LANTERN,
            "Record(context, ScriptLib.GetLanternRiteValue(context))
             Record(context, ScriptLib.SetLanternRiteValue(context, 1))
             Record(context, ScriptLib.GetLanternRiteValue(context))",
        );
        assert_eq!(harness.call(), ["0", "0", "1"]);

        let mut closed = Harness::new("Record(context, ScriptLib.GetLanternRiteValue(context))");
        assert_eq!(closed.call(), ["0"]);
    }

    #[test]
    fn set_lantern_rite_value_is_minus_one_without_the_activity() {
        let mut harness =
            Harness::new("Record(context, ScriptLib.SetLanternRiteValue(context, 1))");

        assert_eq!(harness.call(), ["-1"]);
    }

    #[test]
    fn vintage_finish_group_by_present_id_pays_once_then_is_minus_one() {
        let call =
            format!("Record(context, ScriptLib.VintageFinishGroupByPresentId(context, {PRESENT}))");
        let mut harness = opened(VINTAGE, &call);

        assert_eq!(harness.call(), ["0"]);
        assert_eq!(harness.call(), ["-1"]);
    }

    #[test]
    fn vintage_finish_group_by_present_id_is_minus_one_without_the_activity_or_for_a_closed_stage()
    {
        let call = format!(
            "Record(context, ScriptLib.VintageFinishGroupByPresentId(context, {LATE_PRESENT}))
             Record(context, ScriptLib.VintageFinishGroupByPresentId(context, 99))"
        );
        let mut harness = opened(VINTAGE, &call);
        assert_eq!(harness.call(), ["-1", "-1"]);

        let call =
            format!("Record(context, ScriptLib.VintageFinishGroupByPresentId(context, {PRESENT}))");
        let mut closed = Harness::new(&call);
        assert_eq!(closed.call(), ["-1"]);
    }

    #[test]
    fn vintage_finish_group_by_present_id_is_minus_five_without_the_frames_group() {
        let call =
            format!("Record(context, ScriptLib.VintageFinishGroupByPresentId(context, {PRESENT}))");
        let mut harness = opened(VINTAGE, &call);

        assert_eq!(harness.call_without_group(), ["-5"]);
    }

    #[test]
    fn vintage_finish_group_by_present_id_answers_a_refused_grants_retcode() {
        let call = format!(
            "Record(context, ScriptLib.VintageFinishGroupByPresentId(context, {FULL_PRESENT}))"
        );
        let mut harness = opened(VINTAGE, &call);

        assert_eq!(harness.call(), [Retcode::ITEM_EXCEED_LIMIT.0.to_string()]);
    }

    #[test]
    fn try_finish_luminance_stage_takes_an_unloaded_group_of_the_stage_by_id() {
        let call = format!(
            "Record(context, ScriptLib.TryFinishLuminanceStoneChallengeStage(context, {UNLOADED_GROUP}))"
        );

        assert_eq!(opened(LUMINANCE, &call).call(), ["0"]);
    }

    #[test]
    fn try_finish_luminance_stage_is_minus_one_without_the_frames_group() {
        let call = "Record(context, ScriptLib.TryFinishLuminanceStoneChallengeStage(context, 7))";

        assert_eq!(opened(LUMINANCE, call).call_without_group(), ["-1"]);
    }

    #[test]
    fn try_finish_luminance_stage_moves_the_stage_for_the_frames_group() {
        let call = "Record(context, ScriptLib.TryFinishLuminanceStoneChallengeStage(context, 0))";
        assert_eq!(opened(LUMINANCE, call).call(), ["0"]);

        let call = "Record(context, ScriptLib.TryFinishLuminanceStoneChallengeStage(context, 7))";
        assert_eq!(opened(LUMINANCE, call).call(), ["0"]);
    }

    #[test]
    fn try_finish_luminance_stage_is_minus_one_for_another_stage_or_no_bundle() {
        let mut harness = opened(
            LUMINANCE,
            "Record(context, ScriptLib.TryFinishLuminanceStoneChallengeStage(context, 0))
             Record(context, ScriptLib.TryFinishLuminanceStoneChallengeStage(context, 0))
             Record(context, ScriptLib.TryFinishLuminanceStoneChallengeStage(context, 8))
             Record(context, ScriptLib.TryFinishLuminanceStoneChallengeStage(context, 9))",
        );
        harness.load_group_8();
        assert_eq!(harness.call(), ["0", "-1", "-1", "-1"]);

        let call = "Record(context, ScriptLib.TryFinishLuminanceStoneChallengeStage(context, 0))";
        assert_eq!(Harness::new(call).call(), ["-1"]);
    }

    #[test]
    fn luna_rite_sacrifice_num_is_0() {
        let mut harness =
            Harness::new("Record(context, ScriptLib.GetLunaRiteSacrificeNum(context, 1))");

        assert_eq!(harness.call(), ["0"]);
    }
}
