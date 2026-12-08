use open_shen_lua::mlua::{self, IntoLua, Lua, Table, Value};
use open_shen_types::{GroupId, Uid};
use open_shen_world_group::challenge::cond::FatherProperty;
use open_shen_world_group::challenge::father::{
    ChildPoints, attach_child, create_father, modify_father, start_father,
};
use open_shen_world_group::challenge::{
    ChallengeId, ChallengeIndex, add_duration, add_progress, begin, finish_players_challenges,
    is_running, is_running_in_scene, pause, set_duration, set_event_mark, stop, transaction,
};

use super::{bad, status};
use crate::bind::cx::ScriptCx;
use crate::bind::{Ret, bind};
use crate::error::ScriptError;

pub(super) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(lua, lib, "ActiveChallenge", active_challenge)?;
    bind(lua, lib, "StartChallenge", start_challenge)?;
    bind(lua, lib, "StopChallenge", stop_challenge)?;
    bind(lua, lib, "PauseChallenge", pause_challenge)?;
    bind(lua, lib, "AddChallengeProgress", add_challenge_progress)?;
    bind(lua, lib, "AddChallengeDuration", add_challenge_duration)?;
    bind(lua, lib, "SetChallengeDuration", set_challenge_duration)?;
    bind(lua, lib, "SetChallengeEventMark", set_challenge_event_mark)?;
    bind(
        lua,
        lib,
        "GetChallengeTransaction",
        get_challenge_transaction,
    )?;
    bind(
        lua,
        lib,
        "IsChallengeStartedByChallengeIndex",
        is_started_by_index,
    )?;
    bind(
        lua,
        lib,
        "IsChallengeStartedByChallengeId",
        is_started_by_id,
    )?;
    bind(lua, lib, "CreateFatherChallenge", create_father_challenge)?;
    bind(lua, lib, "AttachChildChallenge", attach_child_challenge)?;
    bind(lua, lib, "StartFatherChallenge", start_father_challenge)?;
    bind(lua, lib, "EndFatherChallenge", end_father_challenge)?;
    bind(
        lua,
        lib,
        "ModifyFatherChallengeProperty",
        modify_father_challenge_property,
    )
}

/// `GetChallengeTransaction`'s string, empty when the call fails.
struct Transaction(String);

impl Ret for Transaction {
    fn failure() -> Self {
        Self(String::new())
    }
}

impl IntoLua for Transaction {
    fn into_lua(self, lua: &Lua) -> mlua::Result<Value> {
        self.0.into_lua(lua)
    }
}

/// Takes `(index, challenge_id, p1, p2, p3, p4)`.
///
/// What the group's viewers see fails first.
fn active_challenge(
    cx: &mut ScriptCx,
    (index, id, p1, p2, p3, p4): (u32, u32, u32, u32, u32, u32),
) -> Result<i64, ScriptError> {
    let group = cx.group()?;
    finish_players_challenges(cx.world, group, None);
    let begun = begin(
        cx.world,
        group,
        ChallengeIndex(index),
        ChallengeId(id),
        vec![p1, p2, p3, p4],
    );

    Ok(status(begun.is_ok()))
}

/// Takes `(index, challenge_id, {params})`.
///
/// What the group's viewers see fails first.
fn start_challenge(
    cx: &mut ScriptCx,
    (index, id, params): (u32, u32, Vec<u32>),
) -> Result<i64, ScriptError> {
    let group = cx.group()?;
    finish_players_challenges(cx.world, group, None);
    let begun = begin(
        cx.world,
        group,
        ChallengeIndex(index),
        ChallengeId(id),
        params,
    );

    Ok(status(begun.is_ok()))
}

fn stop_challenge(cx: &mut ScriptCx, (index, success): (u32, u32)) -> Result<i64, ScriptError> {
    let group = cx.group()?;
    let stopped = stop(cx.world, group, ChallengeIndex(index), success != 0);

    Ok(status(stopped.is_ok()))
}

fn pause_challenge(cx: &mut ScriptCx, index: u32) -> Result<i64, ScriptError> {
    let group = cx.group()?;
    Ok(status(
        pause(cx.world, group, ChallengeIndex(index)).is_ok(),
    ))
}

fn add_challenge_progress(
    cx: &mut ScriptCx,
    (index, count): (u32, u32),
) -> Result<i64, ScriptError> {
    let group = cx.group()?;
    let added = add_progress(cx.world, group, ChallengeIndex(index), count);

    Ok(status(added.is_ok()))
}

fn add_challenge_duration(
    cx: &mut ScriptCx,
    (index, delta, can_exceed): (u32, i32, bool),
) -> Result<i64, ScriptError> {
    let group = cx.group()?;
    let added = add_duration(cx.world, group, ChallengeIndex(index), delta, can_exceed);

    Ok(status(added.is_ok()))
}

fn set_challenge_duration(
    cx: &mut ScriptCx,
    (index, left_s): (u32, u32),
) -> Result<i64, ScriptError> {
    let group = cx.group()?;
    let set = set_duration(cx.world, group, ChallengeIndex(index), left_s);

    Ok(status(set.is_ok()))
}

fn set_challenge_event_mark(
    cx: &mut ScriptCx,
    (index, mark): (u32, u32),
) -> Result<i64, ScriptError> {
    let group = cx.group()?;
    let set = set_event_mark(cx.world, group, ChallengeIndex(index), mark);

    Ok(status(set.is_ok()))
}

fn get_challenge_transaction(cx: &mut ScriptCx, index: u32) -> Result<Transaction, ScriptError> {
    let group = cx.group()?;
    let trans_no = transaction(cx.world, group, ChallengeIndex(index)).unwrap_or_default();

    Ok(Transaction(trans_no))
}

/// Answers whether a challenge started, from `(group_id, index)`.
///
/// Only an active group answers, 0 is the own group.
fn is_started_by_index(
    cx: &mut ScriptCx,
    (group_id, index): (u32, u32),
) -> Result<bool, ScriptError> {
    let group = cx.active_group(GroupId(group_id))?;
    Ok(is_running(cx.world, group, ChallengeIndex(index)))
}

fn is_started_by_id(cx: &mut ScriptCx, id: u32) -> Result<bool, ScriptError> {
    Ok(is_running_in_scene(
        cx.world,
        cx.frame.scene,
        ChallengeId(id),
    ))
}

/// Takes `(father_index, challenge_id, duration, {success, fail, fail_on_wipe})`.
///
/// 0s are refused.
fn create_father_challenge(
    cx: &mut ScriptCx,
    (index, id, duration_s, table): (u32, u32, u32, Table),
) -> Result<i64, ScriptError> {
    let group = cx.group()?;
    let points = points(&table)?;
    let fail_on_wipe: Option<bool> = table
        .get("fail_on_wipe")
        .map_err(|error| bad("fail_on_wipe", &error))?;
    if duration_s == 0 || points.success == 0 || points.fail == 0 {
        return Ok(-1);
    }

    let created = create_father(
        cx.world,
        group,
        ChallengeIndex(index),
        ChallengeId(id),
        duration_s,
        points,
        fail_on_wipe.unwrap_or(false),
    );

    Ok(status(created.is_ok()))
}

/// Takes `(father, child, challenge_id, {params}, {uids}, {success, fail})`.
fn attach_child_challenge(
    cx: &mut ScriptCx,
    (father, child, id, params, uids, table): (u32, u32, u32, Vec<u32>, Vec<u32>, Table),
) -> Result<i64, ScriptError> {
    let group = cx.group()?;
    let points = points(&table)?;
    let attached = attach_child(
        cx.world,
        group,
        ChallengeIndex(father),
        ChallengeIndex(child),
        ChallengeId(id),
        params,
        uids.into_iter().map(Uid).collect(),
        points,
    );

    Ok(status(attached.is_ok()))
}

fn start_father_challenge(cx: &mut ScriptCx, father: u32) -> Result<i64, ScriptError> {
    let group = cx.group()?;
    Ok(status(
        start_father(cx.world, group, ChallengeIndex(father)).is_ok(),
    ))
}

/// A script fail of the father challenge.
fn end_father_challenge(cx: &mut ScriptCx, father: u32) -> Result<i64, ScriptError> {
    let group = cx.group()?;
    Ok(status(
        stop(cx.world, group, ChallengeIndex(father), false).is_ok(),
    ))
}

fn modify_father_challenge_property(
    cx: &mut ScriptCx,
    (father, property, value): (u32, i64, i32),
) -> Result<i64, ScriptError> {
    let group = cx.group()?;
    let property = FatherProperty::from_code(property)
        .ok_or(ScriptError::BadArgument { name: "property", message: property.to_string() })?;
    let modified = modify_father(cx.world, group, ChallengeIndex(father), property, value);

    Ok(status(modified.is_ok()))
}

/// The `success` and `fail` points of a father or child table.
///
/// Absent reads 0.
fn points(table: &Table) -> Result<ChildPoints, ScriptError> {
    let field = |name: &'static str| -> Result<u32, ScriptError> {
        let value: Option<u32> = table.get(name).map_err(|error| bad(name, &error))?;
        Ok(value.unwrap_or(0))
    };

    Ok(ChildPoints { success: field("success")?, fail: field("fail")? })
}

#[cfg(test)]
mod tests {
    use open_shen_ecs::prelude::*;
    use open_shen_types::Vec3;
    use open_shen_world_scene::aoi::activate_view;

    use crate::testing::{Harness, OWNER, group_script};

    fn run(call: &str) -> Vec<String> {
        let script = group_script(
            &[],
            &[("EVENT_LUA_NOTIFY", "action_call")],
            &format!("function action_call(context, evt)\n{call}\nend"),
        );
        let mut harness = Harness::new(&[(7, &script)]);
        let group = harness.load(7);
        harness.notify(group);

        harness.log()
    }

    #[test]
    fn active_challenge_starts_once_per_index() {
        let log = run(
            "Record(context, ScriptLib.ActiveChallenge(context, 1, 1, 60, 7, 2, 0))\n\
             Record(context, ScriptLib.ActiveChallenge(context, 1, 1, 60, 7, 2, 0))\n\
             Record(context, tostring(ScriptLib.IsChallengeStartedByChallengeIndex(context, 0, 1)))\n\
             Record(context, tostring(ScriptLib.IsChallengeStartedByChallengeId(context, 1)))\n\
             Record(context, tostring(ScriptLib.GetChallengeTransaction(context, 1) ~= ''))\n\
             Record(context, ScriptLib.GetChallengeTransaction(context, 2))",
        );
        assert_eq!(log, ["7 0", "7 -1", "7 true", "7 true", "7 true", "7 "]);
    }

    #[test]
    fn active_challenge_restarts_a_running_index_its_viewers_see() {
        let script = r#"
monsters = { { config_id = 1, monster_id = 1, pos = { x = 150, y = 0, z = 150 }, level = 1 } }
triggers = {
    { config_id = 100, name = "call", event = EventType.EVENT_LUA_NOTIFY, source = "",
      action = "action_call", trigger_count = 0 },
    { config_id = 101, name = "lost", event = EventType.EVENT_CHALLENGE_FAIL, source = "",
      action = "action_lost", trigger_count = 0 },
}
init_config = { suite = 1 }
suites = { { monsters = { 1 }, triggers = { "call", "lost" }, rand_weight = 100 } }
function action_call(context, evt)
    Record(context, ScriptLib.ActiveChallenge(context, 1, 1, 60, 7, 2, 0))
    Record(context, ScriptLib.ActiveChallenge(context, 1, 1, 60, 7, 2, 0))
end
function action_lost(context, evt) Record(context, "lost " .. evt.source_name) end
"#;
        let mut harness = Harness::new(&[(7, script)]);
        let group = harness.load(7);
        harness.enter_owner();
        let owner = harness.world.resource::<PlayerIndex>().get(OWNER).unwrap();
        activate_view(&mut harness.world, owner, None);
        harness.avatar(Vec3::new(150.0, 0.0, 150.0));
        harness.tick();

        harness.notify(group);

        assert_eq!(harness.log(), ["7 0", "7 0", "7 lost 1"]);
    }

    #[test]
    fn stop_and_pause_answer_minus_one_once_the_challenge_is_gone() {
        let log = run("ScriptLib.ActiveChallenge(context, 1, 3, 7, 2, 0, 0)\n\
             ScriptLib.ActiveChallenge(context, 2, 3, 7, 2, 0, 0)\n\
             Record(context, ScriptLib.StopChallenge(context, 1, 1))\n\
             Record(context, ScriptLib.StopChallenge(context, 1, 1))\n\
             Record(context, ScriptLib.PauseChallenge(context, 2))\n\
             Record(context, tostring(ScriptLib.IsChallengeStartedByChallengeIndex(context, 0, 2)))");
        assert_eq!(log, ["7 0", "7 -1", "7 0", "7 false"]);
    }

    #[test]
    fn start_challenge_reads_its_params_and_lua_progress_finishes_it() {
        let log = run(
            "Record(context, ScriptLib.StartChallenge(context, 2, 2, { 3 }))\n\
             Record(context, ScriptLib.AddChallengeProgress(context, 2, 3))\n\
             Record(context, tostring(ScriptLib.IsChallengeStartedByChallengeIndex(context, 0, 2)))\n\
             Record(context, ScriptLib.AddChallengeProgress(context, 2, 1))",
        );
        assert_eq!(log, ["7 0", "7 0", "7 false", "7 -1"]);
    }

    #[test]
    fn durations_and_marks_need_a_running_challenge() {
        let log = run("ScriptLib.ActiveChallenge(context, 1, 1, 60, 7, 2, 0)\n\
             Record(context, ScriptLib.AddChallengeDuration(context, 1, -10, false))\n\
             Record(context, ScriptLib.SetChallengeDuration(context, 1, 30))\n\
             Record(context, ScriptLib.SetChallengeEventMark(context, 1, ChallengeEventMarkType.FLIGHT_TIME))\n\
             Record(context, ScriptLib.AddChallengeDuration(context, 9, 10, true))\n\
             Record(context, ScriptLib.SetChallengeDuration(context, 9, 30))");
        assert_eq!(log, ["7 0", "7 0", "7 0", "7 -1", "7 -1"]);
    }

    #[test]
    fn a_father_completes_through_cur_succ() {
        let log = run(
            "Record(context, ScriptLib.CreateFatherChallenge(context, 100, 4, 0, { success = 1, fail = 1 }))\n\
             Record(context, ScriptLib.CreateFatherChallenge(context, 100, 4, 60, { success = 1, fail = 1 }))\n\
             Record(context, ScriptLib.AttachChildChallenge(context, 100, 101, 3, { 7, 1 }, {}, { success = 1, fail = 1 }))\n\
             Record(context, ScriptLib.StartFatherChallenge(context, 100))\n\
             Record(context, tostring(ScriptLib.IsChallengeStartedByChallengeIndex(context, 0, 101)))\n\
             Record(context, ScriptLib.ModifyFatherChallengeProperty(context, 100, FatherChallengeProperty.CUR_SUCC, 100))\n\
             Record(context, tostring(ScriptLib.IsChallengeStartedByChallengeIndex(context, 0, 100)))\n\
             Record(context, ScriptLib.EndFatherChallenge(context, 100))",
        );
        assert_eq!(
            log,
            [
                "7 -1", "7 0", "7 0", "7 0", "7 true", "7 0", "7 false", "7 -1"
            ]
        );
    }
}
