use open_shen_ecs::prelude::*;
use open_shen_feature_activity::push_tips::{self, PushTipsRefusal};
use open_shen_feature_activity::summer_time;
use open_shen_feature_activity::{ActivityCalendar, ActivityScheduleId, schedule_day_index};
use open_shen_lua::mlua::{self, Lua, Table};
use open_shen_script::{OrZero, ScriptCx, ScriptError, bind};
use open_shen_types::{ConfigId, GroupId, UnixMillis};
use tracing::debug;

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(
        lua,
        lib,
        "GetActivityOpenAndCloseTimeByScheduleId",
        open_and_close_time,
    )?;
    bind(lua, lib, "GetActivityDayIndexByScheduleId", day_index)?;
    bind(lua, lib, "TryRecordActivityPushTips", try_record_push_tips)?;
    bind(
        lua,
        lib,
        "GetTreasureSeelieDayByGroupId",
        treasure_seelie_day,
    )?;
    bind(lua, lib, "UnlockFloatSignal", unlock_float_signal)?;
    bind(
        lua,
        lib,
        "TreasureSeelieCollectOrbsNotify",
        collect_orbs_notify,
    )
}

/// `{begin, end}` in Unix seconds; `{0, 0}` without an entry, as scripts index both unchecked.
fn open_and_close_time(cx: &mut ScriptCx, schedule_id: u32) -> Result<Vec<u32>, ScriptError> {
    let calendar = cx.world.resource::<ActivityCalendar>();
    let Some(entry) = calendar.schedule(ActivityScheduleId(schedule_id)) else {
        return Ok(vec![0, 0]);
    };

    Ok(vec![secs(entry.begin), secs(entry.end)])
}

/// Official answers 0, never -1, for a missing schedule as for one not begun.
fn day_index(cx: &mut ScriptCx, schedule_id: u32) -> Result<OrZero, ScriptError> {
    let day = schedule_day_index(cx.world, ActivityScheduleId(schedule_id))
        .ok_or_else(|| no_schedule(schedule_id))?;
    Ok(OrZero(day.into()))
}

/// Official `Scene::getOwnPlayer`: the tip goes on the scene owner's activity.
fn try_record_push_tips(cx: &mut ScriptCx, push_tips_id: u32) -> Result<i64, ScriptError> {
    let uid = cx.frame.owner_uid;
    let owner = cx.world.resource::<PlayerIndex>().get(uid);
    let owner = owner.ok_or(ScriptError::NoPlayer(uid))?;
    push_tips::record(cx.world, owner, push_tips_id).map_err(refused)?;

    Ok(0)
}

/// Group 0 is the frame's; official walks an unordered map, the lowest row id wins here.
fn treasure_seelie_day(cx: &mut ScriptCx, group_id: u32) -> Result<i64, ScriptError> {
    let group = match group_id {
        0 => cx.frame.group_id,
        id => GroupId(id),
    };
    let data = cx.world.resource::<GameData>().0.clone();
    let mut regions = data.activity().treasure_seelie_regions.iter();
    let region = regions.find(|region| region.chest_group_id == group);
    let region = region.ok_or_else(|| ScriptError::BadArgument {
        name: "group_id",
        message: format!("no treasure seelie region has chest group {group}"),
    })?;

    Ok(region.open_day.into())
}

/// Official `Group::getOwnerPlayer`: the world owner's opening summer time answers.
fn unlock_float_signal(
    cx: &mut ScriptCx,
    (group_id, config_id): (u32, u32),
) -> Result<i64, ScriptError> {
    let uid = cx.frame.owner_uid;
    let owner = cx.world.resource::<PlayerIndex>().get(uid);
    let owner = owner.ok_or(ScriptError::NoPlayer(uid))?;
    let (group, config) = (GroupId(group_id), ConfigId(config_id));
    summer_time::unlock_float_signal(cx.world, owner, group, config).map_err(|refusal| {
        ScriptError::BadArgument {
            name: "group_id",
            message: format!("{refusal:?}"),
        }
    })?;

    Ok(0)
}

/// Official `Scene::getOwnPlayer`; the notify has no command in the base schema, so none goes.
fn collect_orbs_notify(cx: &mut ScriptCx, (current, total): (u32, u32)) -> Result<(), ScriptError> {
    let uid = cx.frame.owner_uid;
    if cx.world.resource::<PlayerIndex>().get(uid).is_none() {
        return Err(ScriptError::NoPlayer(uid));
    }
    debug!("treasure seelie orbs {current} of {total} for {uid}, not sent: no command");

    Ok(())
}

fn no_schedule(schedule_id: u32) -> ScriptError {
    ScriptError::BadArgument {
        name: "schedule_id",
        message: format!("no calendar entry for schedule {schedule_id}"),
    }
}

fn refused(refusal: PushTipsRefusal) -> ScriptError {
    ScriptError::BadArgument {
        name: "push_tips_id",
        message: format!("{refusal:?}"),
    }
}

fn secs(at: UnixMillis) -> u32 {
    u32::try_from(at.as_secs()).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ActivityInfoNotify;
    use open_shen_types::UnixMillis;

    use crate::testing::{
        BEGIN, HOUR_MS, Harness, PUSH_TIP, SCHEDULE, SEELIE_DAY, SUMMER, SUMMER_TIME,
    };

    const DAY_MS: u64 = 24 * HOUR_MS;

    fn after(hours: u64) -> UnixMillis {
        UnixMillis(BEGIN.0 + hours * HOUR_MS)
    }

    #[test]
    fn open_and_close_time_answers_the_window_in_seconds_and_0_0_without_the_schedule() {
        let mut harness = Harness::new(&format!(
            "for _, id in ipairs({{{SCHEDULE}, 1}}) do
                 local window = ScriptLib.GetActivityOpenAndCloseTimeByScheduleId(context, id)
                 Record(context, #window)
                 for _, at in ipairs(window) do Record(context, at) end
             end"
        ));
        assert_eq!(harness.call(), ["2", "0", "0", "2", "0", "0"]);

        harness.schedule(BEGIN, UnixMillis(BEGIN.0 + 7 * DAY_MS));

        let (begin, end) = (BEGIN.0 / 1000, BEGIN.0 / 1000 + 7 * 86_400);
        assert_eq!(
            harness.call(),
            ["2", &begin.to_string(), &end.to_string(), "2", "0", "0"]
        );
    }

    #[test]
    fn day_index_counts_reset_days_from_the_begin_and_0_before_it_or_without_the_schedule() {
        let mut harness = Harness::new(&format!(
            "Record(context, ScriptLib.GetActivityDayIndexByScheduleId(context, {SCHEDULE}))
             Record(context, ScriptLib.GetActivityDayIndexByScheduleId(context, 1))"
        ));
        harness.schedule(after(2), after(24 * 7));

        let mut at = |hours| {
            harness.set_now(after(hours));
            harness.call()
        };

        assert_eq!(at(1), ["0", "0"]);
        assert_eq!(at(2), ["1", "0"]);
        assert_eq!(at(26), ["2", "0"]);
        assert_eq!(at(49), ["3", "0"]);
    }

    #[test]
    fn try_record_activity_push_tips_answers_0_once_and_minus_one_after() {
        let mut harness = Harness::new(&format!(
            "Record(context, ScriptLib.TryRecordActivityPushTips(context, {PUSH_TIP}))"
        ));
        harness.schedule(BEGIN, after(24 * 7));

        assert_eq!(harness.call(), ["0"]);
        let sent = harness.sent_of::<ActivityInfoNotify>();
        let info = sent[0].activity_info.as_ref().unwrap();
        assert_eq!(info.activity_id, SUMMER);
        assert_eq!(
            info.activity_push_tips_data_list[0].activity_push_tips_id,
            PUSH_TIP
        );

        assert_eq!(harness.call(), ["-1"]);
        assert!(harness.sent_of::<ActivityInfoNotify>().is_empty());
    }

    #[test]
    fn try_record_activity_push_tips_is_minus_one_for_an_unknown_tip_or_a_closed_activity() {
        let mut harness = Harness::new(&format!(
            "Record(context, ScriptLib.TryRecordActivityPushTips(context, {PUSH_TIP}))
             Record(context, ScriptLib.TryRecordActivityPushTips(context, 1))"
        ));
        assert_eq!(harness.call(), ["-1", "-1"]);

        harness.schedule(after(24), after(48));

        assert_eq!(harness.call(), ["-1", "-1"]);
    }

    #[test]
    fn unlock_float_signal_answers_through_the_owner_s_summer_time() {
        let mut harness = Harness::new(
            "Record(context, ScriptLib.UnlockFloatSignal(context, 7, 71001))
             Record(context, ScriptLib.UnlockFloatSignal(context, 7, 1))",
        );
        assert_eq!(harness.call(), ["-1", "-1"]);

        harness.open(SUMMER_TIME);

        assert_eq!(harness.call(), ["0", "-1"]);
    }

    #[test]
    fn treasure_seelie_collect_orbs_notify_returns_nothing() {
        let mut harness = Harness::new(
            "local count = select('#', ScriptLib.TreasureSeelieCollectOrbsNotify(context, 1, 3))
             Record(context, count)",
        );

        assert_eq!(harness.call(), ["0"]);
    }

    #[test]
    fn treasure_seelie_day_reads_the_row_of_the_group_and_minus_one_for_another() {
        let mut harness = Harness::new(
            "Record(context, ScriptLib.GetTreasureSeelieDayByGroupId(context, 0))
             Record(context, ScriptLib.GetTreasureSeelieDayByGroupId(context, 7))
             Record(context, ScriptLib.GetTreasureSeelieDayByGroupId(context, 99))
             Record(context, ScriptLib.GetTreasureSeelieDayByGroupId(context, 8))",
        );

        let day = SEELIE_DAY.to_string();
        assert_eq!(harness.call(), [day.as_str(), &day, "5", "-1"]);
    }
}
