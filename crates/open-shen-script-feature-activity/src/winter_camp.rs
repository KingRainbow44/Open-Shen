use open_shen_ecs::prelude::*;
use open_shen_feature_activity::ActivityId;
use open_shen_feature_activity::winter_camp::{
    battle_bundle, explore_bundle, opening_winter_camp, snow_drift,
};
use open_shen_lua::mlua::{self, Lua, Table};
use open_shen_script::{ScriptCx, ScriptError, bind};
use open_shen_world_group::group::Group;

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(
        lua,
        lib,
        "WinterCampGetBattleGroupBundleId",
        battle_bundle_id,
    )?;
    bind(
        lua,
        lib,
        "WinterCampGetExploreGroupBundleId",
        explore_bundle_id,
    )?;
    bind(lua, lib, "WinterCampSnowDriftInteract", snow_drift_interact)
}

fn explore_bundle_id(cx: &mut ScriptCx, (): ()) -> Result<i64, ScriptError> {
    let (owner, activity) = opening(cx)?;
    Ok(explore_bundle(cx.world, owner, activity).into())
}

fn battle_bundle_id(cx: &mut ScriptCx, (): ()) -> Result<i64, ScriptError> {
    let (owner, activity) = opening(cx)?;
    Ok(battle_bundle(cx.world, owner, activity).into())
}

/// 1 when the drift drops nothing, so its script makes a monster instead; 0 when it drops.
fn snow_drift_interact(cx: &mut ScriptCx, config_id: u32) -> Result<i64, ScriptError> {
    let group = cx.group()?;
    let (owner, activity) = opening(cx)?;
    let script = cx.world.get::<Group>(group);
    let script = script
        .ok_or(ScriptError::NoGroup(cx.frame.group_id))?
        .script
        .clone();
    let drift_count = u32::try_from(script.gadgets.len()).unwrap_or(u32::MAX);

    let group_id = cx.frame.group_id;
    let dropped = snow_drift(cx.world, owner, activity, group_id, config_id, drift_count);
    let dropped =
        dropped.map_err(|refusal| refused(&format!("snow drift refused: {refusal:?}")))?;

    Ok(if dropped.is_some() { 0 } else { 1 })
}

/// Official `Scene::getOwnPlayer` (`Group::getOwnerPlayer` for the drift), then its winter camp.
fn opening(cx: &ScriptCx) -> Result<(Entity, ActivityId), ScriptError> {
    let uid = cx.frame.owner_uid;
    let owner = cx.world.resource::<PlayerIndex>().get(uid);
    let owner = owner.ok_or(ScriptError::NoPlayer(uid))?;
    let activity = opening_winter_camp(cx.world, owner);
    let activity = activity.ok_or_else(|| refused("no opening winter camp activity"))?;

    Ok((owner, activity))
}

fn refused(message: &str) -> ScriptError {
    ScriptError::BadArgument {
        name: "context",
        message: message.into(),
    }
}

#[cfg(test)]
mod tests {
    use crate::testing::{
        Harness, WINTER_BATTLE_BUNDLE, WINTER_CAMP, WINTER_DRIFTS, WINTER_EXPLORE_BUNDLES,
    };

    const BUNDLES: &str = "Record(context, ScriptLib.WinterCampGetExploreGroupBundleId(context))
         Record(context, ScriptLib.WinterCampGetBattleGroupBundleId(context))";

    #[test]
    fn the_bundle_ids_follow_the_started_stages() {
        let mut harness = Harness::new(BUNDLES);
        harness.open(WINTER_CAMP);

        let expected = [WINTER_EXPLORE_BUNDLES[0], WINTER_BATTLE_BUNDLE].map(|id| id.to_string());
        assert_eq!(harness.call(), expected);
        assert_eq!(harness.call_without_group(), expected);
    }

    #[test]
    fn the_bundle_ids_are_minus_one_without_the_activity() {
        let mut harness = Harness::new(BUNDLES);

        assert_eq!(harness.call(), ["-1", "-1"]);
    }

    #[test]
    fn a_snow_drift_records_once_and_the_last_one_finishes_the_stage() {
        let [first, second] = WINTER_DRIFTS;
        let call = format!(
            "Record(context, ScriptLib.WinterCampSnowDriftInteract(context, {first}))
             Record(context, ScriptLib.WinterCampSnowDriftInteract(context, {first}))
             Record(context, ScriptLib.WinterCampSnowDriftInteract(context, {second}))
             Record(context, ScriptLib.WinterCampGetExploreGroupBundleId(context))"
        );
        let mut harness = Harness::new(&call);
        harness.open(WINTER_CAMP);

        let recorded = harness.call();
        assert!(["0", "1"].contains(&recorded[0].as_str()));
        assert_eq!(recorded[1], "-1");
        assert!(["0", "1"].contains(&recorded[2].as_str()));
        assert_eq!(recorded[3], WINTER_EXPLORE_BUNDLES[1].to_string());
    }

    #[test]
    fn a_snow_drift_is_refused_without_the_activity_or_the_frames_group() {
        let call = "Record(context, ScriptLib.WinterCampSnowDriftInteract(context, 60))";
        let mut harness = Harness::new(call);
        assert_eq!(harness.call(), ["-1"]);

        harness.open(WINTER_CAMP);
        assert_eq!(harness.call_without_group(), ["-1"]);
    }
}
