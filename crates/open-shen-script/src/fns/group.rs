use std::time::Duration;

use open_shen_lua::mlua::{self, Lua, Table};
use open_shen_types::GroupId;
use open_shen_world_group::records::GroupRecords;
use open_shen_world_group::suite::{ChestRecords, RefreshRequest, SuiteRef};
use open_shen_world_group::timer::AxisRepeat;
use open_shen_world_group::{
    add_extra_suite, cancel_timer, change_variable, continue_time_axis, create_timer,
    end_time_axis, go_to_suite, init_time_axis, kill_extra_suite, pause_time_axis, refresh,
    remove_extra_suite, set_variable, variable,
};
use tracing::debug;

use super::status;
use crate::bind::bind;
use crate::cx::ScriptCx;
use crate::error::ScriptError;

pub(super) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(lua, lib, "GetContextGroupId", get_context_group_id)?;
    bind(lua, lib, "GetGroupVariableValue", get_variable)?;
    bind(
        lua,
        lib,
        "GetGroupVariableValueByGroup",
        get_variable_by_group,
    )?;
    bind(lua, lib, "SetGroupVariableValue", set_own_variable)?;
    bind(
        lua,
        lib,
        "SetGroupVariableValueByGroup",
        set_variable_by_group,
    )?;
    bind(lua, lib, "ChangeGroupVariableValue", change_own_variable)?;
    bind(
        lua,
        lib,
        "ChangeGroupVariableValueByGroup",
        change_variable_by_group,
    )?;
    bind(lua, lib, "AddExtraGroupSuite", add_extra_group_suite)?;
    bind(lua, lib, "RemoveExtraGroupSuite", remove_extra_group_suite)?;
    bind(lua, lib, "KillExtraGroupSuite", kill_extra_group_suite)?;
    bind(lua, lib, "GoToGroupSuite", go_to_group_suite)?;
    bind(lua, lib, "RefreshGroup", refresh_group)?;
    bind(lua, lib, "CreateGroupTimerEvent", create_group_timer_event)?;
    bind(lua, lib, "CancelGroupTimerEvent", cancel_group_timer_event)?;
    bind(lua, lib, "InitTimeAxis", init_axis)?;
    bind(lua, lib, "EndTimeAxis", end_axis)?;
    bind(lua, lib, "PauseTimeAxis", pause_axis)?;
    bind(lua, lib, "ContinueTimeAxis", continue_axis)
}

fn get_context_group_id(cx: &mut ScriptCx, (): ()) -> Result<i64, ScriptError> {
    Ok(cx.frame.group_id.0.into())
}

fn get_variable(cx: &mut ScriptCx, name: String) -> Result<i64, ScriptError> {
    get_variable_by_group(cx, (name, 0))
}

/// Official: 0 when the group or the variable is missing, not -1.
fn get_variable_by_group(
    cx: &mut ScriptCx,
    (name, group_id): (String, u32),
) -> Result<i64, ScriptError> {
    let group = match cx.group_or_own(GroupId(group_id)) {
        Ok(group) => group,
        Err(error) => {
            debug!("GetGroupVariableValueByGroup {name}: {error}");
            return Ok(0);
        }
    };
    Ok(variable(cx.world, group, &name).unwrap_or_else(|| {
        debug!("GetGroupVariableValueByGroup: group {group_id} has no variable {name}");
        0
    }))
}

fn set_own_variable(cx: &mut ScriptCx, (name, value): (String, i64)) -> Result<i64, ScriptError> {
    set_variable_by_group(cx, (name, value, 0))
}

fn set_variable_by_group(
    cx: &mut ScriptCx,
    (name, value, group_id): (String, i64, u32),
) -> Result<i64, ScriptError> {
    let group = cx.group_or_own(GroupId(group_id))?;
    set_variable(cx.world, group, &name, value)?;
    Ok(0)
}

fn change_own_variable(
    cx: &mut ScriptCx,
    (name, delta): (String, i64),
) -> Result<i64, ScriptError> {
    change_variable_by_group(cx, (name, delta, 0))
}

/// Official returns 0, not the new value.
fn change_variable_by_group(
    cx: &mut ScriptCx,
    (name, delta, group_id): (String, i64, u32),
) -> Result<i64, ScriptError> {
    let group = cx.group_or_own(GroupId(group_id))?;
    change_variable(cx.world, group, &name, delta)?;
    Ok(0)
}

fn add_extra_group_suite(
    cx: &mut ScriptCx,
    (group_id, suite): (u32, u32),
) -> Result<i64, ScriptError> {
    let group = cx.group_or_own(GroupId(group_id))?;
    add_extra_suite(cx.world, group, suite)?;
    Ok(0)
}

fn remove_extra_group_suite(
    cx: &mut ScriptCx,
    (group_id, suite): (u32, u32),
) -> Result<i64, ScriptError> {
    let group = cx.group_or_own(GroupId(group_id))?;
    remove_extra_suite(cx.world, group, suite)?;
    Ok(0)
}

fn kill_extra_group_suite(
    cx: &mut ScriptCx,
    (group_id, suite): (u32, u32),
) -> Result<i64, ScriptError> {
    let group = cx.group_or_own(GroupId(group_id))?;
    kill_extra_suite(cx.world, group, suite)?;
    Ok(0)
}

fn go_to_group_suite(cx: &mut ScriptCx, (group_id, suite): (u32, u32)) -> Result<i64, ScriptError> {
    let group = cx.group_or_own(GroupId(group_id))?;
    go_to_suite(cx.world, group, suite)?;
    Ok(0)
}

/// `{group_id, suite, exclude_prev, is_force_random_suite, refresh_level_revise}`, all optional.
fn refresh_group(cx: &mut ScriptCx, params: Table) -> Result<i64, ScriptError> {
    let field = |name: &'static str| -> Result<u32, ScriptError> {
        let value: Option<u32> = params.get(name).map_err(|error| bad(name, &error))?;
        Ok(value.unwrap_or_default())
    };
    let flag = |name: &'static str| -> Result<bool, ScriptError> {
        params.get(name).map_err(|error| bad(name, &error))
    };
    let group = cx.group_or_own(GroupId(field("group_id")?))?;
    let revise = field("refresh_level_revise")?;
    if revise != 0
        && let Some(mut records) = cx.world.get_mut::<GroupRecords>(group)
    {
        records.revise_level = revise;
    }
    let suite = match (flag("is_force_random_suite")?, field("suite")?) {
        (true, _) => SuiteRef::Random,
        (false, 0) => SuiteRef::Next,
        (false, suite) => SuiteRef::Index(suite),
    };
    let request = RefreshRequest {
        suite,
        exclude_current: flag("exclude_prev")?,
        chest_records: ChestRecords::Clear,
    };
    let picked = refresh(cx.world, group, request)?;
    debug!(
        "RefreshGroup: group {} to suite {picked}",
        cx.frame.group_id
    );
    Ok(0)
}

fn bad(name: &'static str, error: &mlua::Error) -> ScriptError {
    ScriptError::BadArgument {
        name,
        message: error.to_string(),
    }
}

/// Official finds the group by id alone (0 is no group) and wants a positive delay.
fn create_group_timer_event(
    cx: &mut ScriptCx,
    (group_id, name, delay_s): (u32, String, f64),
) -> Result<i64, ScriptError> {
    let group = cx.group_in_scene(GroupId(group_id))?;
    let delay = Duration::try_from_secs_f64(delay_s)
        .ok()
        .filter(|delay| delay.as_millis() > 0)
        .ok_or_else(|| ScriptError::BadArgument {
            name: "delay",
            message: format!("{delay_s} is not a positive delay"),
        })?;
    create_timer(cx.world, group, &name, delay)?;
    Ok(0)
}

/// Official returns 0 for a name with no timer.
fn cancel_group_timer_event(
    cx: &mut ScriptCx,
    (group_id, name): (u32, String),
) -> Result<i64, ScriptError> {
    let group = cx.group_in_scene(GroupId(group_id))?;
    cancel_timer(cx.world, group, &name);
    Ok(0)
}

/// Points are seconds; official refuses an empty list and a point not above 0.
fn init_axis(
    cx: &mut ScriptCx,
    (name, points, is_loop): (String, Vec<f64>, bool),
) -> Result<i64, ScriptError> {
    let group = cx.group()?;
    if points.is_empty() || !points.iter().all(|point| *point > 0.0) {
        return Err(ScriptError::BadArgument {
            name: "points",
            message: format!("{points:?} is not a list of positive seconds"),
        });
    }
    // Official keeps milliseconds; 046 takes whole seconds, so a fraction is refused, not cut.
    if points.iter().any(|point| point.fract() != 0.0) {
        return Err(ScriptError::BadArgument {
            name: "points",
            message: format!("{points:?} has a fractional second"),
        });
    }
    let points_s: Vec<u32> = points.iter().map(|point| *point as u32).collect();
    let repeat = if is_loop {
        AxisRepeat::Loop
    } else {
        AxisRepeat::Once
    };
    init_time_axis(cx.world, group, &name, &points_s, repeat)?;
    Ok(0)
}

fn end_axis(cx: &mut ScriptCx, name: String) -> Result<i64, ScriptError> {
    let group = cx.group()?;
    Ok(status(end_time_axis(cx.world, group, &name)))
}

fn pause_axis(cx: &mut ScriptCx, name: String) -> Result<i64, ScriptError> {
    let group = cx.group()?;
    Ok(status(pause_time_axis(cx.world, group, &name)))
}

fn continue_axis(cx: &mut ScriptCx, name: String) -> Result<i64, ScriptError> {
    let group = cx.group()?;
    Ok(status(continue_time_axis(cx.world, group, &name)))
}

#[cfg(test)]
mod tests {
    use open_shen_world_group::records::GroupRecords;
    use open_shen_world_group::suite::SuiteState;
    use open_shen_world_group::variable;

    use crate::testing::{Harness, group_script};

    fn run(variables: &[(&str, i64)], call: &str, other: &str) -> (Harness, Vec<String>) {
        let script = group_script(
            variables,
            &[("EVENT_LUA_NOTIFY", "action_call")],
            &format!("function action_call(context, evt)\n{call}\nend"),
        );
        let other = group_script(&[("y", 3)], &[], other);
        let mut harness = Harness::new(&[(7, &script), (8, &other)]);
        harness.load(8);
        let group = harness.load(7);
        harness.notify(group);
        let log = harness.log();
        (harness, log)
    }

    #[test]
    fn a_missing_group_or_variable_reads_as_zero() {
        let (_, log) = run(
            &[("x", 6)],
            "Record(context, ScriptLib.GetGroupVariableValue(context, 'x'))\n\
             Record(context, ScriptLib.GetGroupVariableValue(context, 'nope'))\n\
             Record(context, ScriptLib.GetGroupVariableValueByGroup(context, 'y', 8))\n\
             Record(context, ScriptLib.GetGroupVariableValueByGroup(context, 'y', 9))\n\
             Record(context, ScriptLib.GetGroupVariableValueByGroup(context, 'x', 0))",
            "",
        );
        assert_eq!(log, ["7 6", "7 0", "7 3", "7 0", "7 6"]);
    }

    #[test]
    fn by_group_writes_reach_the_named_group_and_zero_is_the_own_group() {
        let (harness, log) = run(
            &[("x", 0)],
            "Record(context, ScriptLib.SetGroupVariableValueByGroup(context, 'y', 5, 8))\n\
             Record(context, ScriptLib.ChangeGroupVariableValueByGroup(context, 'x', 2, 0))\n\
             Record(context, ScriptLib.SetGroupVariableValueByGroup(context, 'y', 5, 9))",
            "",
        );
        assert_eq!(log, ["7 0", "7 0", "7 -1"]);
        let seven = harness.group(7);
        let eight = harness.group(8);
        assert_eq!(variable(&harness.world, seven, "x"), Some(2));
        assert_eq!(variable(&harness.world, eight, "y"), Some(5));
    }

    const SUITES: &str = "\
init_config = { suite = 1 }
suites = {
    { triggers = { \"action_call\" }, rand_weight = 100 },
    { rand_weight = 100 },
    { rand_weight = 100 },
}
";

    fn refreshed(call: &str) -> (Harness, Vec<String>) {
        let script = format!(
            "{}\n{SUITES}",
            group_script(
                &[],
                &[("EVENT_LUA_NOTIFY", "action_call")],
                &format!("function action_call(context, evt)\n{call}\nend"),
            )
        );
        let mut harness = Harness::new(&[(7, &script)]);
        let group = harness.load(7);
        harness.notify(group);
        let log = harness.log();
        (harness, log)
    }

    #[test]
    fn refresh_group_takes_the_suite_from_its_table() {
        let (harness, log) = refreshed(
            "Record(context, ScriptLib.RefreshGroup(context, { group_id = 0, suite = 3 }))",
        );
        assert_eq!(log, ["7 0"]);
        let group = harness.group(7);
        assert_eq!(harness.world.get::<SuiteState>(group).unwrap().main, 3);
    }

    #[test]
    fn refresh_group_without_a_suite_refreshes_to_the_init_suite() {
        let (harness, log) = refreshed(
            "ScriptLib.GoToGroupSuite(context, 0, 2)\n\
             Record(context, ScriptLib.RefreshGroup(context, { group_id = 7 }))",
        );
        assert_eq!(log, ["7 0"]);
        let group = harness.group(7);
        assert_eq!(harness.world.get::<SuiteState>(group).unwrap().main, 1);
    }

    #[test]
    fn refresh_group_sets_the_revise_level_and_refuses_a_missing_group() {
        let (harness, log) = refreshed(
            "Record(context, ScriptLib.RefreshGroup(context, { group_id = 7, refresh_level_revise = 4 }))\n\
             Record(context, ScriptLib.RefreshGroup(context, { group_id = 9, suite = 1 }))\n\
             Record(context, ScriptLib.RefreshGroup(context, { group_id = 7, suite = 9 }))",
        );
        assert_eq!(log, ["7 0", "7 -1", "7 -1"]);
        let group = harness.group(7);
        let records = harness.world.get::<GroupRecords>(group).unwrap();
        assert_eq!(records.revise_level, 4);
    }

    #[test]
    fn a_group_timer_needs_a_group_id_and_a_positive_delay() {
        let (_, log) = run(
            &[],
            "Record(context, ScriptLib.CreateGroupTimerEvent(context, 7, 't', 1.5))\n\
             Record(context, ScriptLib.CreateGroupTimerEvent(context, 0, 't', 1.5))\n\
             Record(context, ScriptLib.CreateGroupTimerEvent(context, 7, 't', 0))\n\
             Record(context, ScriptLib.CancelGroupTimerEvent(context, 7, 'never'))",
            "",
        );
        assert_eq!(log, ["7 0", "7 -1", "7 -1", "7 0"]);
    }

    #[test]
    fn a_time_axis_needs_positive_points() {
        let (_, log) = run(
            &[],
            "Record(context, ScriptLib.InitTimeAxis(context, 'a', { 1, 2, 4 }, false))\n\
             Record(context, ScriptLib.InitTimeAxis(context, 'b', {}, false))\n\
             Record(context, ScriptLib.InitTimeAxis(context, 'c', { 0, 2 }, true))\n\
             Record(context, ScriptLib.PauseTimeAxis(context, 'a'))\n\
             Record(context, ScriptLib.EndTimeAxis(context, 'never'))",
            "",
        );
        assert_eq!(log, ["7 0", "7 -1", "7 -1", "7 0", "7 -1"]);
    }

    /// Official keeps milliseconds and returns 0 for all three; 046 takes whole seconds.
    #[test]
    fn a_time_axis_refuses_fractional_points_instead_of_truncating_them() {
        let (_, log) = run(
            &[],
            "Record(context, ScriptLib.InitTimeAxis(context, 'a', { 0.2 }, false))\n\
             Record(context, ScriptLib.InitTimeAxis(context, 'b', { 0.2, 0.4 }, false))\n\
             Record(context, ScriptLib.InitTimeAxis(context, 'c', { 1, 3.5, 6 }, false))\n\
             Record(context, ScriptLib.PauseTimeAxis(context, 'a'))",
            "",
        );
        assert_eq!(log, ["7 -1", "7 -1", "7 -1", "7 -1"]);
    }
}
