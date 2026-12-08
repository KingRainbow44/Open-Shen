use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_lua::mlua::{self, Lua, MultiValue, Table, Value};
use open_shen_types::{ConfigId, GroupId};
use open_shen_world_group::consts::FlowSuitePolicy;
use open_shen_world_group::event::trigger::TriggerTable;
use open_shen_world_group::group::MemberKind;
use open_shen_world_group::load::set_group_replaceable;
use open_shen_world_group::records::GroupRecords;
use open_shen_world_group::scripts::timer::AxisRepeat;
use open_shen_world_group::suite::{ChestRecords, RefreshRequest, SuiteRef, SuiteState};
use open_shen_world_group::{
    add_default_trigger, add_extra_flow_suite, add_extra_suite, cancel_timer, change_temp_value,
    change_variable, continue_time_axis, create_timer, create_variable, end_all_time_axes,
    end_time_axis, go_back_suite, go_to_flow_suite, go_to_suite, init_time_axis, is_group_dead,
    is_group_registered, is_logic_state, kill_extra_flow_suite, kill_extra_suite, member,
    pause_time_axis, recover_dead_group, refresh, remove_extra_flow_suite, remove_extra_suite,
    set_flow_suite, set_group_dead, set_temp_value, set_variable, temp_value, variable,
};
use tracing::debug;

use super::{bad, status};
use crate::bind::cx::ScriptCx;
use crate::bind::{OrZero, bind};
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
    bind(lua, lib, "GoBackGroupSuite", go_back_group_suite)?;
    bind(lua, lib, "GoToFlowSuite", go_to_flow)?;
    bind(lua, lib, "SetFlowSuite", set_flow)?;
    bind(lua, lib, "AddExtraFlowSuite", add_extra_flow)?;
    bind(lua, lib, "RemoveExtraFlowSuite", remove_extra_flow)?;
    bind(lua, lib, "KillExtraFlowSuite", kill_extra_flow)?;
    bind(lua, lib, "GetGroupLogicStateValue", get_logic_state)?;
    bind(
        lua,
        lib,
        "GetGroupLogicStateValueByGroup",
        get_logic_state_by_group,
    )?;
    bind(lua, lib, "SetGroupLogicStateValue", set_logic_state)?;
    bind(
        lua,
        lib,
        "SetGroupLogicStateValueByGroup",
        set_logic_state_by_group,
    )?;
    bind(lua, lib, "RefreshGroup", refresh_group)?;
    bind(lua, lib, "CreateGroupTimerEvent", create_group_timer_event)?;
    bind(lua, lib, "CancelGroupTimerEvent", cancel_group_timer_event)?;
    bind(lua, lib, "InitTimeAxis", init_axis)?;
    bind(lua, lib, "EndTimeAxis", end_axis)?;
    bind(lua, lib, "PauseTimeAxis", pause_axis)?;
    bind(lua, lib, "ContinueTimeAxis", continue_axis)?;
    bind(lua, lib, "EndAllTimeAxis", end_all_axes)?;
    bind(lua, lib, "SetGroupDead", set_dead)?;
    bind(lua, lib, "IsGroupDead", is_dead)?;
    bind(lua, lib, "SetGroupReplaceable", set_replaceable)?;
    bind(lua, lib, "RecoverDeadGroup", recover_dead)?;
    bind(
        lua,
        lib,
        "IsGroupRegisteredInCurScene",
        is_registered_in_scene,
    )?;
    bind(lua, lib, "GetCurTriggerCount", cur_trigger_count)?;
    bind(lua, lib, "CheckIsInGroup", check_is_in_group)?;
    bind(lua, lib, "GetGroupSuite", get_group_suite)?;
    bind(lua, lib, "SetGroupTempValue", set_temp)?;
    bind(lua, lib, "GetGroupTempValue", get_temp)?;
    bind(lua, lib, "ChangeGroupTempValue", change_temp)?;
    bind(lua, lib, "CreateGroupVariable", create_group_variable)?;
    bind(lua, lib, "CreateGroupTrigger", create_group_trigger)?;
    bind(lua, lib, "CreateVariable", reference_only)?;
    bind(lua, lib, "GetVariableValue", reference_only)?;
    bind(lua, lib, "SetVariableValue", reference_only)
}

/// Stands in for ScriptLib functions 3.4 does not bind: each answers a bare 0 and does nothing.
fn reference_only(_: &mut ScriptCx, _: MultiValue) -> Result<OrZero, ScriptError> {
    Ok(OrZero(0))
}

fn get_context_group_id(cx: &mut ScriptCx, (): ()) -> Result<i64, ScriptError> {
    Ok(cx.frame.group_id.0.into())
}

fn get_variable(cx: &mut ScriptCx, name: String) -> Result<i64, ScriptError> {
    get_variable_by_group(cx, (name, 0))
}

/// Answers 0 when the group or the variable is missing, not -1.
fn get_variable_by_group(
    cx: &mut ScriptCx,
    (name, group_id): (String, u32),
) -> Result<i64, ScriptError> {
    let group = match cx.load_group_or_own(GroupId(group_id)) {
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
    let group = cx.load_group_or_own(GroupId(group_id))?;
    set_variable(cx.world, group, &name, value)?;

    Ok(0)
}

fn change_own_variable(
    cx: &mut ScriptCx,
    (name, delta): (String, i64),
) -> Result<i64, ScriptError> {
    change_variable_by_group(cx, (name, delta, 0))
}

/// Returns 0, not the new value.
fn change_variable_by_group(
    cx: &mut ScriptCx,
    (name, delta, group_id): (String, i64, u32),
) -> Result<i64, ScriptError> {
    let group = cx.load_group_or_own(GroupId(group_id))?;
    change_variable(cx.world, group, &name, delta)?;

    Ok(0)
}

fn add_extra_group_suite(
    cx: &mut ScriptCx,
    (group_id, suite): (u32, u32),
) -> Result<i64, ScriptError> {
    let group = cx.load_group_or_own(GroupId(group_id))?;
    add_extra_suite(cx.world, group, suite)?;

    Ok(0)
}

fn remove_extra_group_suite(
    cx: &mut ScriptCx,
    (group_id, suite): (u32, u32),
) -> Result<i64, ScriptError> {
    let group = cx.load_group_or_own(GroupId(group_id))?;
    remove_extra_suite(cx.world, group, suite)?;

    Ok(0)
}

fn kill_extra_group_suite(
    cx: &mut ScriptCx,
    (group_id, suite): (u32, u32),
) -> Result<i64, ScriptError> {
    let group = cx.load_group_or_own(GroupId(group_id))?;
    kill_extra_suite(cx.world, group, suite)?;

    Ok(0)
}

fn go_to_group_suite(cx: &mut ScriptCx, (group_id, suite): (u32, u32)) -> Result<i64, ScriptError> {
    let group = cx.load_group_or_own(GroupId(group_id))?;
    go_to_suite(cx.world, group, suite)?;

    Ok(0)
}

fn go_back_group_suite(cx: &mut ScriptCx, group_id: u32) -> Result<i64, ScriptError> {
    let group = cx.load_group_or_own(GroupId(group_id))?;
    go_back_suite(cx.world, group)?;

    Ok(0)
}

fn go_to_flow(cx: &mut ScriptCx, (group_id, suite): (u32, u32)) -> Result<i64, ScriptError> {
    let group = cx.load_group_or_own(GroupId(group_id))?;
    go_to_flow_suite(cx.world, group, suite)?;

    Ok(0)
}

/// Finds the group by id alone, so 0 is no group.
fn set_flow(cx: &mut ScriptCx, (group_id, suite): (u32, u32)) -> Result<i64, ScriptError> {
    let group = cx.load_group_in_scene(GroupId(group_id))?;
    set_flow_suite(cx.world, group, suite)?;

    Ok(0)
}

type FlowArgs = (u32, u32, i64);

fn add_extra_flow(
    cx: &mut ScriptCx,
    (group_id, suite, policy): FlowArgs,
) -> Result<i64, ScriptError> {
    let group = cx.load_group_or_own(GroupId(group_id))?;
    add_extra_flow_suite(cx.world, group, suite, flow_policy(policy)?)?;

    Ok(0)
}

fn remove_extra_flow(
    cx: &mut ScriptCx,
    (group_id, suite, policy): FlowArgs,
) -> Result<i64, ScriptError> {
    let group = cx.load_group_or_own(GroupId(group_id))?;
    remove_extra_flow_suite(cx.world, group, suite, flow_policy(policy)?)?;

    Ok(0)
}

fn kill_extra_flow(
    cx: &mut ScriptCx,
    (group_id, suite, policy): FlowArgs,
) -> Result<i64, ScriptError> {
    let group = cx.load_group_or_own(GroupId(group_id))?;
    kill_extra_flow_suite(cx.world, group, suite, flow_policy(policy)?)?;

    Ok(0)
}

/// Pack scripts pass only `DEFAULT` and `COMPLETE`.
///
/// Anything else is refused.
fn flow_policy(code: i64) -> Result<FlowSuitePolicy, ScriptError> {
    FlowSuitePolicy::from_code(code).ok_or_else(|| ScriptError::BadArgument {
        name: "policy",
        message: format!("{code} is no FlowSuiteOperatePolicy"),
    })
}

fn get_logic_state(cx: &mut ScriptCx, name: String) -> Result<i64, ScriptError> {
    get_logic_state_by_group(cx, (name, 0))
}

/// Answers 0 with no group, -1 for a name that is not a declared logic state variable.
fn get_logic_state_by_group(
    cx: &mut ScriptCx,
    (name, group_id): (String, u32),
) -> Result<i64, ScriptError> {
    let Ok(group) = cx.load_group_or_own(GroupId(group_id)) else {
        return Ok(0);
    };
    if is_logic_state(cx.world, group, &name) != Some(true) {
        return Ok(-1);
    }

    Ok(variable(cx.world, group, &name).unwrap_or(0))
}

fn set_logic_state(cx: &mut ScriptCx, (name, value): (String, i64)) -> Result<i64, ScriptError> {
    set_logic_state_by_group(cx, (name, value, 0))
}

fn set_logic_state_by_group(
    cx: &mut ScriptCx,
    (name, value, group_id): (String, i64, u32),
) -> Result<i64, ScriptError> {
    let group = cx.load_group_or_own(GroupId(group_id))?;
    if is_logic_state(cx.world, group, &name) != Some(true) {
        return Err(ScriptError::BadArgument {
            name: "name",
            message: format!("{name} is not a logic state variable"),
        });
    }
    set_variable(cx.world, group, &name, value)?;

    Ok(0)
}

/// `{group_id, suite, exclude_prev, is_force_random_suite, refresh_level_revise}`, all optional.
pub fn refresh_group(cx: &mut ScriptCx, params: Table) -> Result<i64, ScriptError> {
    let field = |name: &'static str| -> Result<u32, ScriptError> {
        let value: Option<u32> = params.get(name).map_err(|error| bad(name, &error))?;
        Ok(value.unwrap_or_default())
    };

    let flag = |name: &'static str| -> Result<bool, ScriptError> {
        params.get(name).map_err(|error| bad(name, &error))
    };

    let group = cx.load_group_or_own(GroupId(field("group_id")?))?;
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
    let target = cx
        .world
        .get::<SuiteState>(group)
        .map_or(0, |state| state.target);
    debug!(
        "RefreshGroup: group {} to suite {picked}, target {target}",
        cx.frame.group_id
    );

    Ok(0)
}

/// Finds the group by id alone (0 is no group) and wants a positive delay.
fn create_group_timer_event(
    cx: &mut ScriptCx,
    (group_id, name, delay_s): (u32, String, f64),
) -> Result<i64, ScriptError> {
    let group = cx.load_group_in_scene(GroupId(group_id))?;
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

/// Returns 0 for a name with no timer.
fn cancel_group_timer_event(
    cx: &mut ScriptCx,
    (group_id, name): (u32, String),
) -> Result<i64, ScriptError> {
    let group = cx.load_group_in_scene(GroupId(group_id))?;
    cancel_timer(cx.world, group, &name);

    Ok(0)
}

/// Stores `(int)(float)(1000 * t)` per point, positive and never decreasing.
fn init_axis(
    cx: &mut ScriptCx,
    (name, points, is_loop): (String, Vec<f32>, bool),
) -> Result<i64, ScriptError> {
    let group = cx.group()?;
    if points.is_empty() || !points.iter().all(|point| *point > 0.0) {
        return Err(ScriptError::BadArgument {
            name: "points",
            message: format!("{points:?} is not a list of positive seconds"),
        });
    }

    let points_ms: Vec<u32> = points
        .iter()
        .map(|point| (1000.0 * f64::from(*point)) as f32 as u32)
        .collect();
    let repeat = if is_loop {
        AxisRepeat::Loop
    } else {
        AxisRepeat::Once
    };

    init_time_axis(cx.world, group, &name, &points_ms, repeat)?;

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

fn end_all_axes(cx: &mut ScriptCx, (): ()) -> Result<i64, ScriptError> {
    let group = cx.group()?;
    end_all_time_axes(cx.world, group);

    Ok(0)
}

/// Answers -1 for no such group or one already dead.
///
/// A loaded group unloads.
fn set_dead(cx: &mut ScriptCx, group_id: u32) -> Result<i64, ScriptError> {
    let group_id = own_id_if_zero(cx, group_id);
    Ok(status(set_group_dead(cx.world, cx.frame.scene, group_id)))
}

/// Answers false for a group it cannot find.
///
/// 0 is the own group.
fn set_replaceable(cx: &mut ScriptCx, (group_id, value): (u32, bool)) -> Result<bool, ScriptError> {
    match cx.load_group_or_own(GroupId(group_id)) {
        Ok(group) => {
            set_group_replaceable(cx.world, group, value);
            Ok(true)
        }
        Err(error) => {
            debug!("SetGroupReplaceable: {error}");
            Ok(false)
        }
    }
}

fn is_dead(cx: &mut ScriptCx, group_id: u32) -> Result<bool, ScriptError> {
    let group_id = own_id_if_zero(cx, group_id);
    Ok(is_group_dead(cx.world, cx.frame.scene, group_id))
}

/// Passes `group_id` straight on, unlike `SetGroupDead`, so 0 is never the own group.
fn recover_dead(cx: &mut ScriptCx, group_id: u32) -> Result<i64, ScriptError> {
    Ok(status(recover_dead_group(
        cx.world,
        cx.frame.scene,
        GroupId(group_id),
    )))
}

fn own_id_if_zero(cx: &ScriptCx, group_id: u32) -> GroupId {
    if group_id == 0 {
        cx.frame.group_id
    } else {
        GroupId(group_id)
    }
}

fn is_registered_in_scene(cx: &mut ScriptCx, group_id: u32) -> Result<bool, ScriptError> {
    Ok(is_group_registered(
        cx.world,
        cx.frame.scene,
        GroupId(group_id),
    ))
}

/// Fires before this one.
///
/// Reads 0 outside a trigger, so a nested call reads 0.
fn cur_trigger_count(cx: &mut ScriptCx, (): ()) -> Result<OrZero, ScriptError> {
    let group = cx.group()?;
    let count = cx
        .frame
        .trigger
        .as_deref()
        .and_then(|name| cx.world.get::<TriggerTable>(group)?.slot(name))
        .map_or(0, |slot| slot.count);

    Ok(OrZero(count.into()))
}

/// Answers whether a member is in a group.
///
/// Only an active group counts, so an unloaded group is never loaded for this.
fn check_is_in_group(
    cx: &mut ScriptCx,
    (group_id, config_id): (u32, u32),
) -> Result<bool, ScriptError> {
    let group = cx.active_group(GroupId(group_id))?;
    let kinds = [
        MemberKind::Monster,
        MemberKind::Gadget,
        MemberKind::Npc,
        MemberKind::Region,
    ];

    Ok(kinds
        .into_iter()
        .any(|kind| member(cx.world, group, kind, ConfigId(config_id)).is_some()))
}

fn get_group_suite(cx: &mut ScriptCx, group_id: u32) -> Result<i64, ScriptError> {
    let group = cx.load_group_or_own(GroupId(group_id))?;
    let suites = cx
        .world
        .get::<SuiteState>(group)
        .ok_or(ScriptError::NoGroup(GroupId(group_id)))?;

    Ok(suites.main.into())
}

/// Finds the temp group named by `params`.
///
/// No readable `group_id` is the own group, 0 is refused, an unknown group answers 0.
fn temp_group(cx: &mut ScriptCx, params: &Value) -> Result<Option<Entity>, ScriptError> {
    let group_id = match params {
        Value::Table(table) => table.get::<Option<u32>>("group_id").ok().flatten(),
        _ => None,
    };
    match group_id {
        None => cx.group().map(Some),
        Some(0) => Err(ScriptError::BadArgument {
            name: "group_id",
            message: "0 names no group".into(),
        }),
        Some(id) => Ok(cx.load_group_in_scene(GroupId(id)).ok()),
    }
}

fn set_temp(
    cx: &mut ScriptCx,
    (name, value, params): (String, i32, Value),
) -> Result<i64, ScriptError> {
    if let Some(group) = temp_group(cx, &params)? {
        set_temp_value(cx.world, group, &name, value)?;
    }

    Ok(0)
}

fn get_temp(cx: &mut ScriptCx, (name, params): (String, Value)) -> Result<OrZero, ScriptError> {
    let Some(group) = temp_group(cx, &params)? else {
        return Ok(OrZero(0));
    };

    Ok(OrZero(
        temp_value(cx.world, group, &name).unwrap_or(0).into(),
    ))
}

fn change_temp(
    cx: &mut ScriptCx,
    (name, delta, params): (String, i32, Value),
) -> Result<i64, ScriptError> {
    if let Some(group) = temp_group(cx, &params)? {
        change_temp_value(cx.world, group, &name, delta)?;
    }

    Ok(0)
}

fn create_group_variable(
    cx: &mut ScriptCx,
    (name, value): (String, i64),
) -> Result<i64, ScriptError> {
    let group = cx.group()?;
    create_variable(cx.world, group, &name, value)?;

    Ok(0)
}

/// Adds a script trigger no suite holds, once.
fn create_group_trigger(cx: &mut ScriptCx, name: String) -> Result<i64, ScriptError> {
    let group = cx.group()?;
    add_default_trigger(cx.world, group, &name)?;

    Ok(0)
}

#[cfg(test)]
mod tests {
    use open_shen_types::{GroupId, SceneId};
    use open_shen_world_group::consts::EventType;
    use open_shen_world_group::records::GroupRecords;
    use open_shen_world_group::scripts::SceneScripts;
    use open_shen_world_group::suite::SuiteState;
    use open_shen_world_group::{register_dynamic_group, variable};

    use crate::testing::{Harness, OWNER, group_script};

    fn run(variables: &[(&str, i64)], call: &str, other: &str) -> (Harness, Vec<String>) {
        let script = group_script(
            variables,
            &[("EVENT_LUA_NOTIFY", "action_call")],
            &format!("function action_call(context, evt)\n{call}\nend"),
        );
        let other = group_script(&[("y", 3)], &[], other);
        let unloaded = group_script(&[("z", 0)], &[], "");
        let mut harness = Harness::new(&[(7, &script), (8, &other), (9, &unloaded)]);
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

    const FLOW: &str = r#"
triggers = { { config_id = 1, name = "t", event = EventType.EVENT_LUA_NOTIFY, source = "" } }
variables = { { config_id = 1, name = "stage", value = 0 } }
init_config = { io_type = 1, suite = 1, end_suite = 3 }
suite_disk = {
    [1] = { triggers = { "t" }, variables = { { config_id = 1, name = "stage", value = 1 } } },
    [2] = { triggers = { }, variables = { { config_id = 1, name = "stage", value = 2 } } },
    [3] = { triggers = { "t" }, variables = { } },
}
"#;

    #[test]
    fn flow_calls_drive_a_flow_group_and_refuse_a_plain_one() {
        let (harness, log) = run(
            &[],
            "Record(context, ScriptLib.GoToFlowSuite(context, 8, 2))\n\
             Record(context, ScriptLib.GoToFlowSuite(context, 8, 2))\n\
             Record(context, ScriptLib.SetFlowSuite(context, 0, 1))\n\
             Record(context, ScriptLib.AddExtraFlowSuite(context, 8, 3, FlowSuiteOperatePolicy.COMPLETE))\n\
             Record(context, ScriptLib.RemoveExtraFlowSuite(context, 8, 3, FlowSuiteOperatePolicy.DEFAULT))\n\
             Record(context, ScriptLib.KillExtraFlowSuite(context, 8, 3, 7))\n\
             Record(context, ScriptLib.AddExtraFlowSuite(context, 0, 1, FlowSuiteOperatePolicy.DEFAULT))\n\
             Record(context, ScriptLib.SetFlowSuite(context, 8, 3))",
            FLOW,
        );
        assert_eq!(
            log,
            ["7 0", "7 -1", "7 -1", "7 0", "7 0", "7 -1", "7 -1", "7 0"]
        );
        let eight = harness.group(8);
        assert_eq!(harness.world.get::<SuiteState>(eight).unwrap().main, 3);
        assert_eq!(variable(&harness.world, eight, "stage"), Some(2));
    }

    const LOGIC: &str = r#"
variables = {
    { config_id = 1, name = "SGV_Stone", value = 4, variable_type = 1 },
    { config_id = 2, name = "plain", value = 5 },
}
"#;

    #[test]
    fn logic_state_calls_read_and_write_only_logic_state_variables() {
        let (harness, log) = run(
            &[],
            "Record(context, ScriptLib.GetGroupLogicStateValueByGroup(context, 'SGV_Stone', 8))\n\
             Record(context, ScriptLib.GetGroupLogicStateValueByGroup(context, 'plain', 8))\n\
             Record(context, ScriptLib.GetGroupLogicStateValue(context, 'nope'))\n\
             Record(context, ScriptLib.SetGroupLogicStateValueByGroup(context, 'SGV_Stone', 6, 8))\n\
             Record(context, ScriptLib.SetGroupLogicStateValueByGroup(context, 'plain', 6, 8))\n\
             Record(context, ScriptLib.GetGroupLogicStateValueByGroup(context, 'SGV_Stone', 99))",
            LOGIC,
        );
        assert_eq!(log, ["7 4", "7 -1", "7 -1", "7 0", "7 -1", "7 0"]);
        let eight = harness.group(8);
        assert_eq!(variable(&harness.world, eight, "SGV_Stone"), Some(6));
        assert_eq!(variable(&harness.world, eight, "plain"), Some(5));
    }

    #[test]
    fn go_back_group_suite_returns_to_the_init_suite_only_with_an_end_suite() {
        let (_, log) = refreshed("Record(context, ScriptLib.GoBackGroupSuite(context, 0))");
        assert_eq!(log, ["7 -1"]);
        let ended = "init_config = { suite = 1, end_suite = 3 }\n\
                     suites = { { rand_weight = 100 }, { rand_weight = 100 }, { rand_weight = 100 } }";
        let (harness, log) = run(
            &[],
            "ScriptLib.GoToGroupSuite(context, 8, 2)\n\
             Record(context, ScriptLib.GoBackGroupSuite(context, 8))",
            ended,
        );
        assert_eq!(log, ["7 0"]);
        let eight = harness.group(8);
        assert_eq!(harness.world.get::<SuiteState>(eight).unwrap().main, 1);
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

    /// Stores `(int)(1000 * t)` and accepts equal points (`std::is_sorted`).
    #[test]
    fn a_time_axis_takes_fractional_seconds_and_equal_points() {
        let (_, log) = run(
            &[],
            "Record(context, ScriptLib.InitTimeAxis(context, 'a', { 0.2 }, false))\n\
             Record(context, ScriptLib.InitTimeAxis(context, 'b', { 0.5, 0.5 }, false))\n\
             Record(context, ScriptLib.InitTimeAxis(context, 'c', { 1, 3.5, 6 }, true))\n\
             Record(context, ScriptLib.InitTimeAxis(context, 'd', { 2, 1 }, false))\n\
             Record(context, ScriptLib.InitTimeAxis(context, 'e', { 0.0001 }, false))\n\
             Record(context, ScriptLib.PauseTimeAxis(context, 'a'))",
            "",
        );
        assert_eq!(log, ["7 0", "7 0", "7 0", "7 -1", "7 -1", "7 0"]);
    }

    #[test]
    fn end_all_time_axis_ends_every_axis_of_the_own_group() {
        let (_, log) = run(
            &[],
            "ScriptLib.InitTimeAxis(context, 'a', { 1 }, true)\n\
             ScriptLib.InitTimeAxis(context, 'b', { 2 }, false)\n\
             Record(context, ScriptLib.EndAllTimeAxis(context))\n\
             Record(context, ScriptLib.EndTimeAxis(context, 'a'))\n\
             Record(context, ScriptLib.EndAllTimeAxis(context))",
            "",
        );
        assert_eq!(log, ["7 0", "7 -1", "7 0"]);
    }

    #[test]
    fn set_group_replaceable_flags_the_group_and_is_false_for_a_missing_one() {
        let (harness, log) = run(
            &[],
            "Record(context, ScriptLib.SetGroupReplaceable(context, 8, true))\n\
             Record(context, ScriptLib.SetGroupReplaceable(context, 0, true))\n\
             Record(context, ScriptLib.SetGroupReplaceable(context, 0, false))\n\
             Record(context, ScriptLib.SetGroupReplaceable(context, 99, true))",
            "",
        );
        assert_eq!(log, ["7 true", "7 true", "7 true", "7 false"]);
        let replaceable = |id| {
            let records = harness.world.get::<GroupRecords>(harness.group(id));
            records.unwrap().is_replaceable
        };

        assert_eq!((replaceable(8), replaceable(7)), (true, false));
    }

    #[test]
    fn a_group_set_dead_once_stays_dead_until_recovered() {
        let (harness, log) = run(
            &[],
            "Record(context, ScriptLib.SetGroupDead(context, 8))\n\
             Record(context, ScriptLib.SetGroupDead(context, 8))\n\
             Record(context, ScriptLib.IsGroupDead(context, 8))\n\
             Record(context, ScriptLib.IsGroupDead(context, 0))\n\
             Record(context, ScriptLib.SetGroupDead(context, 99))\n\
             Record(context, ScriptLib.RecoverDeadGroup(context, 8))\n\
             Record(context, ScriptLib.RecoverDeadGroup(context, 8))\n\
             Record(context, ScriptLib.IsGroupDead(context, 8))\n\
             Record(context, ScriptLib.SetGroupDead(context, 0))\n\
             Record(context, ScriptLib.RecoverDeadGroup(context, 0))\n\
             Record(context, ScriptLib.IsGroupDead(context, 0))",
            "",
        );
        assert_eq!(
            log,
            [
                "7 0", "7 -1", "7 true", "7 false", "7 -1", "7 0", "7 -1", "7 false", "7 0",
                "7 -1", "7 true"
            ]
        );
        let scene = harness.scene;
        assert!(open_shen_world_group::find_group(&harness.world, scene, GroupId(8)).is_none());
    }

    /// The harness block has no entry keys, and only a `dynamic_load` group registers.
    fn make_dynamic(harness: &mut Harness, group: GroupId) {
        let mut scripts = harness.world.resource_mut::<SceneScripts>();
        let scenes = std::sync::Arc::get_mut(&mut scripts.0).unwrap();
        let groups = std::sync::Arc::get_mut(scenes.get_mut(&SceneId(3)).unwrap()).unwrap();
        groups.entries.get_mut(&group).unwrap().1.dynamic_load = true;
    }

    #[test]
    fn is_group_registered_reads_the_dynamic_registration() {
        let script = group_script(
            &[],
            &[("EVENT_LUA_NOTIFY", "action_call")],
            "function action_call(context, evt)\n\
                 Record(context, ScriptLib.IsGroupRegisteredInCurScene(context, 8))\n\
             end",
        );
        let other = group_script(&[], &[], "");
        let mut harness = Harness::new(&[(7, &script), (8, &other)]);
        make_dynamic(&mut harness, GroupId(8));
        let group = harness.load(7);
        harness.notify(group);
        register_dynamic_group(&mut harness.world, OWNER, SceneId(3), GroupId(8), 0).unwrap();
        harness.settle();
        harness.notify(group);
        assert_eq!(harness.log(), ["7 false", "7 true"]);
    }

    #[test]
    fn cur_trigger_count_counts_earlier_fires_and_reads_zero_in_a_nested_call() {
        let script = group_script(
            &[],
            &[("EVENT_LUA_NOTIFY", "action_call")],
            "function action_call(context, evt)\n\
                 Record(context, ScriptLib.GetCurTriggerCount(context))\n\
                 Record(context, ScriptLib.ExecuteGroupLua(context, 7, 'Count', {}))\n\
             end\n\
             function Count(context, prev_context) return ScriptLib.GetCurTriggerCount(context) end",
        );
        let mut harness = Harness::new(&[(7, &script)]);
        let group = harness.load(7);
        for _ in 0..3 {
            harness.notify(group);
        }

        assert_eq!(harness.log(), ["7 0", "7 0", "7 1", "7 0", "7 2", "7 0"]);
    }

    const MEMBERS: &str = "\
gadgets = { { config_id = 3, gadget_id = 3, pos = { x = 150, y = 0, z = 150 }, level = 1 } }
init_config = { suite = 1 }
suites = { { gadgets = { 3 }, rand_weight = 100 } }
";

    #[test]
    fn check_is_in_group_looks_in_an_active_group_and_never_loads_one() {
        let script = group_script(
            &[],
            &[("EVENT_LUA_NOTIFY", "action_call")],
            "function action_call(context, evt)\n\
                 Record(context, ScriptLib.CheckIsInGroup(context, 8, 3))\n\
                 Record(context, ScriptLib.CheckIsInGroup(context, 8, 4))\n\
                 Record(context, ScriptLib.CheckIsInGroup(context, 0, 3))\n\
                 Record(context, ScriptLib.CheckIsInGroup(context, 9, 3))\n\
             end",
        );
        let mut harness = Harness::new(&[(7, &script), (8, MEMBERS), (9, MEMBERS)]);
        harness.load(8);
        let group = harness.load(7);
        harness.notify(group);
        assert_eq!(harness.log(), ["7 true", "7 false", "7 false", "7 false"]);
        let scene = harness.scene;
        assert!(open_shen_world_group::find_group(&harness.world, scene, GroupId(9)).is_none());
    }

    #[test]
    fn get_group_suite_reads_the_main_suite_and_loads_a_registered_group() {
        let script = format!(
            "{}\n{SUITES}",
            group_script(
                &[],
                &[("EVENT_LUA_NOTIFY", "action_call")],
                "function action_call(context, evt)\n\
                     ScriptLib.GoToGroupSuite(context, 0, 2)\n\
                     Record(context, ScriptLib.GetGroupSuite(context, 0))\n\
                     Record(context, ScriptLib.GetGroupSuite(context, 8))\n\
                     Record(context, ScriptLib.GetGroupSuite(context, 99))\n\
                 end",
            )
        );
        let mut harness = Harness::new(&[(7, &script), (8, MEMBERS)]);
        let group = harness.load(7);
        harness.notify(group);
        assert_eq!(harness.log(), ["7 2", "spawn gadget 3", "7 1", "7 -1"]);
        let scene = harness.scene;
        assert!(open_shen_world_group::find_group(&harness.world, scene, GroupId(8)).is_some());
    }

    #[test]
    fn by_group_calls_load_a_registered_group_first() {
        let (harness, log) = run(
            &[],
            "Record(context, ScriptLib.SetGroupVariableValueByGroup(context, 'z', 5, 9))\n\
             Record(context, ScriptLib.GetGroupVariableValueByGroup(context, 'z', 9))",
            "",
        );
        assert_eq!(log, ["7 0", "7 5"]);
        let nine = harness.group(9);
        assert_eq!(variable(&harness.world, nine, "z"), Some(5));
    }

    #[test]
    fn temp_values_follow_the_official_group_rules() {
        let (_, log) = run(
            &[("x", 0)],
            "Record(context, ScriptLib.SetGroupTempValue(context, 't', 3, {}))\n\
             Record(context, ScriptLib.ChangeGroupTempValue(context, 't', 2, {}))\n\
             Record(context, ScriptLib.GetGroupTempValue(context, 't', {}))\n\
             Record(context, ScriptLib.GetGroupTempValue(context, 'none', {}))\n\
             Record(context, ScriptLib.ChangeGroupTempValue(context, 'none', 1, {}))\n\
             Record(context, ScriptLib.SetGroupTempValue(context, 'x', 1, {}))\n\
             Record(context, ScriptLib.SetGroupTempValue(context, 't', 1, { group_id = 0 }))\n\
             Record(context, ScriptLib.SetGroupTempValue(context, 't', 1, { group_id = 99 }))\n\
             Record(context, ScriptLib.SetGroupTempValue(context, 'u', 4, { group_id = 8 }))\n\
             Record(context, ScriptLib.GetGroupTempValue(context, 'u', { group_id = 8 }))\n\
             Record(context, ScriptLib.GetGroupTempValue(context, 'u', {}))\n\
             Record(context, ScriptLib.SetGroupTempValue(context, 'w', 6))\n\
             Record(context, ScriptLib.GetGroupTempValue(context, 'w'))",
            "",
        );
        assert_eq!(
            log,
            [
                "7 0", "7 0", "7 5", "7 0", "7 -1", "7 -1", "7 -1", "7 0", "7 0", "7 4", "7 0",
                "7 0", "7 6"
            ]
        );
    }

    #[test]
    fn create_group_variable_declares_a_name_once() {
        let (_, log) = run(
            &[("x", 1)],
            "Record(context, ScriptLib.CreateGroupVariable(context, 'made', 3))\n\
             Record(context, ScriptLib.CreateGroupVariable(context, 'made', 4))\n\
             Record(context, ScriptLib.CreateGroupVariable(context, 'x', 4))\n\
             Record(context, ScriptLib.GetGroupVariableValue(context, 'made'))",
            "",
        );
        assert_eq!(log, ["7 0", "7 -1", "7 -1", "7 3"]);
    }

    #[test]
    fn create_group_trigger_adds_a_script_trigger_once() {
        let script = "\
triggers = {
    { config_id = 100, name = \"call\", event = EventType.EVENT_LUA_NOTIFY, source = \"\", action = \"action_call\", trigger_count = 0 },
    { config_id = 101, name = \"extra\", event = EventType.EVENT_TIMER_EVENT, source = \"\", action = \"action_extra\", trigger_count = 0 },
}
init_config = { suite = 1 }
suites = { { triggers = { \"call\" }, rand_weight = 100 } }
function action_call(context, evt)
    Record(context, ScriptLib.CreateGroupTrigger(context, 'extra'))
    Record(context, ScriptLib.CreateGroupTrigger(context, 'extra'))
    Record(context, ScriptLib.CreateGroupTrigger(context, 'nope'))
end
function action_extra(context, evt) Record(context, 'extra') end
";
        let mut harness = Harness::new(&[(7, script)]);
        let group = harness.load(7);
        harness.notify(group);
        harness.raise(group, EventType::TimerEvent, Default::default());
        assert_eq!(harness.log(), ["7 0", "7 -1", "7 -1", "7 extra"]);
    }

    fn call_reference_only(call: &str) -> (Vec<String>, Option<i64>) {
        let (harness, log) = run(&[("x", 6)], call, "");
        let seven = harness.group(7);

        (log, variable(&harness.world, seven, "x"))
    }

    /// A stub answers 0 too, so only the core's own table tells a binding apart.
    fn bound(name: &str) -> bool {
        let vm = crate::testing::bare_vm();
        let lib = crate::script_lib(vm.lua()).unwrap();

        lib.raw_get::<open_shen_lua::mlua::Value>(name)
            .unwrap()
            .is_function()
    }

    #[test]
    fn create_variable_is_bound_and_answers_zero_without_creating_anything() {
        let (log, x) = call_reference_only(
            "Record(context, ScriptLib.CreateVariable(context, 'int', 5))\n\
             Record(context, ScriptLib.GetGroupVariableValue(context, 'int'))",
        );
        assert!(bound("CreateVariable"));
        assert_eq!(log, ["7 0", "7 0"]);
        assert_eq!(x, Some(6));
    }

    #[test]
    fn get_variable_value_is_bound_and_answers_zero() {
        let (log, x) =
            call_reference_only("Record(context, ScriptLib.GetVariableValue(context, 1))");
        assert!(bound("GetVariableValue"));
        assert_eq!(log, ["7 0"]);
        assert_eq!(x, Some(6));
    }

    #[test]
    fn set_variable_value_is_bound_and_answers_zero_without_writing_anything() {
        let (log, x) =
            call_reference_only("Record(context, ScriptLib.SetVariableValue(context, 1))");
        assert!(bound("SetVariableValue"));
        assert_eq!(log, ["7 0"]);
        assert_eq!(x, Some(6));
    }
}
