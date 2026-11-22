use open_shen_ecs::prelude::*;
use open_shen_lua::mlua::{self, Lua, Table};
use open_shen_player_core::basic::daily::DailyRules;
use open_shen_player_core::dungeon_records::{self, roster_dungeons};
use open_shen_script::{OrZero, ScriptCx, ScriptError, bind};
use open_shen_types::{DungeonId, PointId, Uid, Vec3};
use open_shen_world_dungeon::persistent::is_persistent;
use open_shen_world_dungeon::{
    DungeonError, DungeonOutcome, DungeonScene, EnterPlan, FailReason, activate_check_point,
    count_time, enter, set_up_team, settle,
};
use open_shen_world_scene::enter::{ScenePresence, is_entering};

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(lua, lib, "CauseDungeonSuccess", cause_dungeon_success)?;
    bind(lua, lib, "CauseDungeonFail", cause_dungeon_fail)?;
    bind(lua, lib, "GetDungeonId", get_dungeon_id)?;
    bind(
        lua,
        lib,
        "ActivateDungeonCheckPoint",
        activate_dungeon_check_point,
    )?;
    bind(lua, lib, "GetDungeonTransaction", get_dungeon_transaction)?;
    bind(
        lua,
        lib,
        "GetDungeonTeamPlayerNum",
        get_dungeon_team_player_num,
    )?;
    bind(lua, lib, "EnterPersistentDungeon", enter_persistent_dungeon)?;
    let roster = get_opening_dungeon_list_by_roster_id;
    bind(lua, lib, "GetOpeningDungeonListByRosterId", roster)?;
    bind(lua, lib, "TowerCountTimeStatus", tower_count_time_status)?;
    bind(lua, lib, "TowerMirrorTeamSetUp", tower_mirror_team_set_up)
}

fn cause_dungeon_success(cx: &mut ScriptCx, (): ()) -> Result<i64, ScriptError> {
    cause(cx, DungeonOutcome::Success)
}

fn cause_dungeon_fail(cx: &mut ScriptCx, (): ()) -> Result<i64, ScriptError> {
    cause(cx, DungeonOutcome::Fail(FailReason::Script))
}

/// 0 even when `settle` ignores the call on a settled instance, as official.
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

/// Official answers 0 off a dungeon scene, -1 for a point it cannot activate.
fn activate_dungeon_check_point(cx: &mut ScriptCx, point_id: u32) -> Result<i64, ScriptError> {
    if instance(cx).is_err() {
        return Ok(0);
    }
    activate_check_point(cx.world, cx.frame.scene, PointId(point_id)).map_err(refused)?;
    Ok(0)
}

fn get_dungeon_transaction(cx: &mut ScriptCx, (): ()) -> Result<String, ScriptError> {
    Ok(instance(cx)?.transaction.clone())
}

/// Official `team_uid_set_`: the entry team, a player who left included.
fn get_dungeon_team_player_num(cx: &mut ScriptCx, (): ()) -> Result<OrZero, ScriptError> {
    Ok(OrZero(instance(cx)?.team.len() as i64))
}

/// -1 before official's `enterDungeon`, then its retcode; the 7.2 caller passes dungeon 0.
fn enter_persistent_dungeon(
    cx: &mut ScriptCx,
    (uid, dungeon_id, params): (u32, u32, Table),
) -> Result<i64, ScriptError> {
    let uid = Uid(uid);
    let player = cx
        .world
        .resource::<PlayerIndex>()
        .get(uid)
        .filter(|player| {
            let presence = cx.world.get::<ScenePresence>(*player);
            presence.is_some_and(|presence| presence.scene == cx.frame.scene)
        })
        .ok_or(ScriptError::NoPlayer(uid))?;
    if is_entering(cx.world, player) {
        return Err(bad("uid", "in a transfer"));
    }
    let dungeon_id = DungeonId(dungeon_id);
    let scene_id = cx
        .world
        .resource::<GameData>()
        .0
        .dungeon()
        .dungeons
        .get(dungeon_id)
        .map(|row| row.scene_id)
        .ok_or_else(|| bad("dungeon_id", "no dungeon row"))?;
    if !is_persistent(cx.world, scene_id) {
        return Err(bad("dungeon_id", "not a persistent dungeon"));
    }
    let pos = vector(&params, "pos").ok_or_else(|| bad("pos", "missing"))?;
    let rot = vector(&params, "rot").unwrap_or_default();

    if let Err(code) = dungeon_records::check_enter(cx.world, player, dungeon_id) {
        return Ok(code.0.into());
    }
    let plan = EnterPlan {
        dungeon_id,
        entry_point: None,
        arrival: Some((pos, rot)),
        players: vec![player],
    };
    match enter(cx.world, plan) {
        Ok(_) => Ok(0),
        Err(error) => Ok(error.retcode().0.into()),
    }
}

/// The world owner's roster read, official `getDungeonSetByRosterID`.
fn get_opening_dungeon_list_by_roster_id(
    cx: &mut ScriptCx,
    roster_id: u32,
) -> Result<Vec<u32>, ScriptError> {
    let owner = cx.frame.owner_uid;
    if cx.world.resource::<PlayerIndex>().get(owner).is_none() {
        return Err(ScriptError::NoPlayer(owner));
    }

    let now = cx.world.resource::<WallClock>().now();
    let rules = cx
        .world
        .get_resource::<DailyRules>()
        .copied()
        .unwrap_or_default();
    let data = &cx.world.resource::<GameData>().0;
    let open = roster_dungeons(data, roster_id, now, rules);
    Ok(open.into_iter().map(|dungeon| dungeon.0).collect())
}

/// Official answers 0 off a dungeon scene.
fn tower_count_time_status(cx: &mut ScriptCx, is_stop: u32) -> Result<i64, ScriptError> {
    if instance(cx).is_err() {
        return Ok(0);
    }
    count_time(cx.world, cx.frame.scene, is_stop != 0).map_err(refused)?;
    Ok(0)
}

fn tower_mirror_team_set_up(cx: &mut ScriptCx, tower_team_id: u32) -> Result<i64, ScriptError> {
    set_up_team(cx.world, cx.frame.scene, tower_team_id).map_err(refused)?;
    Ok(0)
}

fn vector(params: &Table, key: &str) -> Option<Vec3> {
    let xyz: Table = params.get::<Option<Table>>(key).ok().flatten()?;
    let axis = |name: &str| xyz.get::<Option<f32>>(name).ok().flatten();
    Some(Vec3::new(axis("x")?, axis("y")?, axis("z")?))
}

fn bad(name: &'static str, message: &str) -> ScriptError {
    ScriptError::BadArgument {
        name,
        message: message.to_owned(),
    }
}

fn refused(error: DungeonError) -> ScriptError {
    bad("context", &error.to_string())
}

/// Official `dynamic_pointer_cast<DungeonScene>` on the context's scene.
fn instance<'a>(cx: &'a ScriptCx) -> Result<&'a DungeonScene, ScriptError> {
    cx.world
        .get::<DungeonScene>(cx.frame.scene)
        .ok_or_else(|| bad("context", "not a dungeon scene"))
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::Retcode;
    use open_shen_types::{Guid, Uid, Vec3};
    use open_shen_world_dungeon::{DungeonOutcome, DungeonPhase, FailReason};

    use crate::testing::{DUNGEON, Harness, OPEN_PERSISTENT, OWNER, SLIP_POINT, WAY_POINT};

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
    fn cause_dungeon_success_settles_a_created_instance_once() {
        let mut harness = Harness::new(CAUSE_BOTH);
        harness.put_instance(DungeonPhase::Created);

        assert_eq!(harness.call(), ["0", "0"]);
        let success = DungeonPhase::Settled(DungeonOutcome::Success);
        assert_eq!(harness.phase(), success);
        assert_eq!(harness.settled(), 1);
    }

    #[test]
    fn activate_dungeon_check_point_answers_0_off_a_dungeon_and_minus_1_for_a_bad_point() {
        let mut harness = Harness::new(
            "Record(context, ScriptLib.ActivateDungeonCheckPoint(context, 4))\n\
             Record(context, ScriptLib.ActivateDungeonCheckPoint(context, 99))",
        );
        assert_eq!(harness.call(), ["0", "0"]);

        harness.put_instance(DungeonPhase::Running);
        assert_eq!(harness.call(), ["0", "-1"]);
    }

    #[test]
    fn activate_dungeon_check_point_activates_a_way_point_once_and_a_slip_point() {
        let mut harness = Harness::new(
            "Record(context, ScriptLib.ActivateDungeonCheckPoint(context, 4))\n\
             Record(context, ScriptLib.ActivateDungeonCheckPoint(context, 4))\n\
             Record(context, ScriptLib.ActivateDungeonCheckPoint(context, 5))",
        );
        harness.put_instance(DungeonPhase::Running);

        assert_eq!(harness.call(), ["0", "0", "0"]);
        assert_eq!(harness.instance().way_points, [WAY_POINT]);
        assert_eq!(harness.instance().slip_points, [SLIP_POINT]);
    }

    #[test]
    fn get_dungeon_transaction_and_team_player_num_read_the_instance() {
        let mut harness = Harness::new(
            "Record(context, ScriptLib.GetDungeonTransaction(context))\n\
             Record(context, ScriptLib.GetDungeonTeamPlayerNum(context))",
        );
        assert_eq!(harness.call(), ["", "0"]);

        harness.put_instance(DungeonPhase::Running);
        let mut instance = harness.instance();
        instance.transaction = "6-1-1700000000-3".to_owned();
        instance.team = [OWNER, Uid(2)].into();
        assert_eq!(harness.call(), ["6-1-1700000000-3", "2"]);
    }

    const ENTER: &str = "\
local at = { pos = { x = 1, y = 2, z = 3 }, rot = { x = 0, y = 90, z = 0 } }
Record(context, ScriptLib.EnterPersistentDungeon(context, 1, 7, at))";

    #[test]
    fn enter_persistent_dungeon_refuses_with_minus_1_before_entering() {
        let away = Harness::new(ENTER).call();
        let mut harness = Harness::new(
            "local at = { pos = { x = 0, y = 0, z = 0 }, rot = { x = 0, y = 0, z = 0 } }\n\
             Record(context, ScriptLib.EnterPersistentDungeon(context, 4005, 7, at))\n\
             Record(context, ScriptLib.EnterPersistentDungeon(context, 1, 0, at))\n\
             Record(context, ScriptLib.EnterPersistentDungeon(context, 1, 6, at))\n\
             Record(context, ScriptLib.EnterPersistentDungeon(context, 1, 7, { rot = at.rot }))\n\
             Record(context, ScriptLib.EnterPersistentDungeon(context, 1, 7))",
        );
        harness.enter_owner();

        assert_eq!(away, ["-1"]);
        assert_eq!(harness.call(), ["-1", "-1", "-1", "-1", "-1"]);
    }

    #[test]
    fn enter_persistent_dungeon_answers_the_entry_retcode() {
        let mut harness = Harness::new(ENTER);
        harness.enter_owner();

        let limit = Retcode::DUNGEON_ENTER_LEVEL_LIMIT.0;
        assert_eq!(harness.call(), [limit.to_string()]);
    }

    #[test]
    fn enter_persistent_dungeon_answers_0_and_lands_at_the_given_place() {
        let mut harness = Harness::new(
            "local at = { pos = { x = 1, y = 2, z = 3 }, rot = { x = 0, y = 90, z = 0 } }\n\
             Record(context, ScriptLib.EnterPersistentDungeon(context, 1, 8, at))",
        );
        harness.enter_owner();

        assert_eq!(harness.call(), ["0"]);
        let dest = harness.owner_entering().unwrap().dest;
        assert_eq!(dest.dungeon, Some(OPEN_PERSISTENT));
        assert_eq!(dest.pos, Vec3::new(1.0, 2.0, 3.0));
        assert_eq!(dest.rot, Vec3::new(0.0, 90.0, 0.0));
    }

    #[test]
    fn get_opening_dungeon_list_by_roster_id_reads_the_week_pool() {
        let mut harness = Harness::new(
            "local open = ScriptLib.GetOpeningDungeonListByRosterId(context, 1)\n\
             Record(context, #open .. ':' .. open[1] .. ':' .. open[2])\n\
             Record(context, #ScriptLib.GetOpeningDungeonListByRosterId(context, 2))",
        );

        assert_eq!(harness.call(), ["2:114:115", "0"]);
    }

    const COUNT: &str = "\
Record(context, ScriptLib.TowerCountTimeStatus(context, 0))
Record(context, ScriptLib.TowerCountTimeStatus(context, 0))
Record(context, ScriptLib.TowerCountTimeStatus(context, 1))
Record(context, ScriptLib.TowerCountTimeStatus(context, 1))";

    #[test]
    fn tower_count_time_status_answers_official_codes() {
        let mut harness = Harness::new(COUNT);
        assert_eq!(harness.call(), ["0", "0", "0", "0"]);

        harness.put_instance(DungeonPhase::Running);
        harness.set_scene_ms(5_000);
        assert_eq!(harness.call(), ["0", "-1", "0", "-1"]);
    }

    #[test]
    fn tower_mirror_team_set_up_is_minus_1_off_a_tower_level() {
        let mut harness =
            Harness::new("Record(context, ScriptLib.TowerMirrorTeamSetUp(context, 2))");
        assert_eq!(harness.call(), ["-1"]);

        harness.put_instance(DungeonPhase::Running);
        assert_eq!(harness.call(), ["-1"]);
    }

    #[test]
    fn tower_mirror_team_set_up_answers_0_for_a_chosen_team() {
        let mut harness =
            Harness::new("Record(context, ScriptLib.TowerMirrorTeamSetUp(context, 2))");
        harness.put_instance(DungeonPhase::Running);
        harness.put_tower_run(vec![vec![Guid::new(OWNER, 1)], vec![Guid::new(OWNER, 2)]]);
        harness.field_owner();

        assert_eq!(harness.call(), ["0"]);
        assert_eq!(harness.tower_run().team, 2);
    }

    #[test]
    fn get_dungeon_id_reads_the_scenes_instance_and_0_elsewhere() {
        let mut harness = Harness::new("Record(context, ScriptLib.GetDungeonId(context))");
        assert_eq!(harness.call(), ["0"]);

        harness.put_instance(DungeonPhase::Running);
        assert_eq!(harness.call(), [DUNGEON.0.to_string()]);
    }
}
