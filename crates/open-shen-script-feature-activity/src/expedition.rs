use open_shen_ecs::prelude::*;
use open_shen_feature_activity::ActivityId;
use open_shen_feature_activity::expedition::{self, FinishRefusal};
use open_shen_lua::mlua::{self, Lua, Table};
use open_shen_script::{ScriptCx, ScriptError, bind};

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(lua, lib, "ExpeditionChallengeEnterRegion", enter_region)?;
    bind(lua, lib, "FinishExpeditionChallenge", finish)
}

/// Official only logs a finished challenge or a group no row names, and answers 0.
fn enter_region(cx: &mut ScriptCx, is_puzzle_finished: bool) -> Result<i64, ScriptError> {
    let (owner, activity) = opening(cx)?;
    let group = cx.frame.group_id;
    expedition::enter_region(cx.world, owner, activity, group, is_puzzle_finished);

    Ok(0)
}

fn finish(cx: &mut ScriptCx, (): ()) -> Result<i64, ScriptError> {
    let (owner, activity) = opening(cx)?;
    let group = cx.frame.group_id;
    expedition::finish_challenge(cx.world, owner, activity, group).map_err(refused)?;

    Ok(0)
}

/// The frame's group, its owner (official `Group::getOwnerPlayer`), then the owner's expedition.
fn opening(cx: &mut ScriptCx) -> Result<(Entity, ActivityId), ScriptError> {
    cx.group()?;
    let uid = cx.frame.owner_uid;
    let owner = cx.world.resource::<PlayerIndex>().get(uid);
    let owner = owner.ok_or(ScriptError::NoPlayer(uid))?;
    let activity = expedition::opening_expedition(cx.world, owner);
    let activity = activity.ok_or_else(|| ScriptError::BadArgument {
        name: "context",
        message: format!("no expedition is opening for {uid}"),
    })?;

    Ok((owner, activity))
}

fn refused(refusal: FinishRefusal) -> ScriptError {
    ScriptError::BadArgument {
        name: "context",
        message: format!("{refusal:?}"),
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ExpeditionChallengeEnterRegionNotify;
    use open_shen_types::UnixMillis;

    use crate::testing::{BEGIN, EXPEDITION, HOUR_MS, Harness};

    fn opened(call: &str) -> Harness {
        let mut harness = Harness::new(call);
        harness.schedule_activity(EXPEDITION, BEGIN, UnixMillis(BEGIN.0 + 168 * HOUR_MS));
        harness
    }

    #[test]
    fn enter_region_is_0_and_notifies_the_owner_while_the_expedition_opens() {
        let mut harness =
            opened("Record(context, ScriptLib.ExpeditionChallengeEnterRegion(context, true))");

        assert_eq!(harness.call(), ["0"]);

        let sent = harness.sent_of::<ExpeditionChallengeEnterRegionNotify>();
        let sent: Vec<(u32, bool)> = sent
            .iter()
            .map(|notify| (notify.id, notify.is_puzzle_finished))
            .collect();
        assert_eq!(sent, [(1, true)]);
    }

    #[test]
    fn enter_region_and_finish_are_minus_one_without_an_opening_expedition() {
        let mut harness = Harness::new(
            "Record(context, ScriptLib.ExpeditionChallengeEnterRegion(context, false))
             Record(context, ScriptLib.FinishExpeditionChallenge(context))",
        );

        assert_eq!(harness.call(), ["-1", "-1"]);
    }

    #[test]
    fn finish_expedition_challenge_is_0_once_and_minus_one_after() {
        let mut harness = opened("Record(context, ScriptLib.FinishExpeditionChallenge(context))");

        assert_eq!(harness.call(), ["0"]);
        assert_eq!(harness.call(), ["-1"]);
    }

    #[test]
    fn enter_region_stays_0_once_the_challenge_is_finished() {
        let mut harness = opened(
            "Record(context, ScriptLib.FinishExpeditionChallenge(context))
             Record(context, ScriptLib.ExpeditionChallengeEnterRegion(context, false))",
        );

        assert_eq!(harness.call(), ["0", "0"]);
        assert!(
            harness
                .sent_of::<ExpeditionChallengeEnterRegionNotify>()
                .is_empty()
        );
    }
}
