use open_shen_lua::mlua::{self, Lua, Table};
use open_shen_script::{OrZero, ScriptCx, ScriptError, bind};
use open_shen_world_dungeon::{DungeonOutcome, DungeonScene, FailReason, settle};

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(lua, lib, "CauseDungeonSuccess", cause_dungeon_success)?;
    bind(lua, lib, "CauseDungeonFail", cause_dungeon_fail)?;
    bind(lua, lib, "GetDungeonId", get_dungeon_id)
}

fn cause_dungeon_success(cx: &mut ScriptCx, (): ()) -> Result<i64, ScriptError> {
    cause(cx, DungeonOutcome::Success)
}

fn cause_dungeon_fail(cx: &mut ScriptCx, (): ()) -> Result<i64, ScriptError> {
    cause(cx, DungeonOutcome::Fail(FailReason::Script))
}

/// 0 even when `settle` ignores the call (settled or `Created`); official settles `Created`.
fn cause(cx: &mut ScriptCx, outcome: DungeonOutcome) -> Result<i64, ScriptError> {
    instance(cx)?;
    settle(cx.world, cx.frame.scene, outcome);
    Ok(0)
}

/// AstaPS only; its 0 outside a dungeon.
fn get_dungeon_id(cx: &mut ScriptCx, (): ()) -> Result<OrZero, ScriptError> {
    let id = instance(cx)?.def.id;
    Ok(OrZero(id.0.into()))
}

/// Official `dynamic_pointer_cast<DungeonScene>` on the context's scene.
fn instance<'a>(cx: &'a ScriptCx) -> Result<&'a DungeonScene, ScriptError> {
    cx.world
        .get::<DungeonScene>(cx.frame.scene)
        .ok_or_else(|| ScriptError::BadArgument {
            name: "context",
            message: "not a dungeon scene".into(),
        })
}

#[cfg(test)]
mod tests {
    use open_shen_world_dungeon::{DungeonOutcome, DungeonPhase, FailReason};

    use crate::testing::{DUNGEON, Harness};

    const CAUSE_BOTH: &str = "\
Record(context, ScriptLib.CauseDungeonSuccess(context))
Record(context, ScriptLib.CauseDungeonFail(context))";

    #[test]
    fn cause_dungeon_success_and_fail_are_minus_one_outside_a_dungeon_scene() {
        let mut harness = Harness::new(CAUSE_BOTH);

        assert_eq!(harness.call(), ["-1", "-1"]);
        assert_eq!(harness.settled(), 0);
    }

    #[test]
    fn cause_dungeon_success_settles_a_running_instance_once() {
        let mut harness = Harness::new(
            "Record(context, ScriptLib.CauseDungeonSuccess(context))\n\
             Record(context, ScriptLib.CauseDungeonSuccess(context))\n\
             Record(context, ScriptLib.CauseDungeonFail(context))",
        );
        harness.put_instance(DungeonPhase::Running);

        assert_eq!(harness.call(), ["0", "0", "0"]);
        let success = DungeonPhase::Settled(DungeonOutcome::Success);
        assert_eq!(harness.phase(), success);
        assert_eq!(harness.settled(), 1);
    }

    #[test]
    fn cause_dungeon_fail_settles_a_running_instance_as_a_script_fail() {
        let mut harness = Harness::new("Record(context, ScriptLib.CauseDungeonFail(context))");
        harness.put_instance(DungeonPhase::Running);

        assert_eq!(harness.call(), ["0"]);
        let failed = DungeonPhase::Settled(DungeonOutcome::Fail(FailReason::Script));
        assert_eq!(harness.phase(), failed);
        assert_eq!(harness.settled(), 1);
    }

    #[test]
    fn cause_dungeon_success_and_fail_leave_a_created_instance_unsettled() {
        let mut harness = Harness::new(CAUSE_BOTH);
        harness.put_instance(DungeonPhase::Created);

        assert_eq!(harness.call(), ["0", "0"]);
        assert_eq!(harness.phase(), DungeonPhase::Created);
        assert_eq!(harness.settled(), 0);
    }

    #[test]
    fn get_dungeon_id_reads_the_scenes_instance_and_0_elsewhere() {
        let mut harness = Harness::new("Record(context, ScriptLib.GetDungeonId(context))");
        assert_eq!(harness.call(), ["0"]);

        harness.put_instance(DungeonPhase::Running);
        assert_eq!(harness.call(), [DUNGEON.0.to_string()]);
    }
}
