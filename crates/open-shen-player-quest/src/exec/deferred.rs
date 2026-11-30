//! Post-3.4 execs bound to a dungeon, built on an assumed reading: run there, else held for it.

use open_shen_ecs::prelude::*;
use open_shen_resources::{QuestExec, QuestExecType, TypeName};
use open_shen_types::{DungeonId, PointId, SceneId};
use tracing::warn;

use super::{ExecCx, ExecError, ExecParams, world};
use crate::exec_state::{ExecState, HeldExec, exec_state};
use crate::intent::SetDungeonExitPoint;
use crate::reads::WorldReads;
use crate::tables;

/// `["1345", "20374", "220374009,1"]`: the dungeon, then `REFRESH_GROUP_SUITE`'s params.
pub(super) fn deferred_dungeon_refresh_group_suite(
    cx: &mut ExecCx,
    exec: &QuestExec,
) -> Result<(), ExecError> {
    run_or_hold(cx, exec, QuestExecType::DeferredDungeonRefreshGroupSuite)
}

/// `["1345", "7226", "0", "1"]`: the dungeon, an area and its state; the last number is unread.
pub(super) fn deferred_dungeon_modify_weather_area(
    cx: &mut ExecCx,
    exec: &QuestExec,
) -> Result<(), ExecError> {
    run_or_hold(cx, exec, QuestExecType::DeferredDungeonModifyWeatherArea)
}

pub(super) fn deferred_dungeon_notify_group_lua(
    cx: &mut ExecCx,
    exec: &QuestExec,
) -> Result<(), ExecError> {
    run_or_hold(cx, exec, QuestExecType::DeferredDungeonNotifyGroupLua)
}

pub(super) fn deferred_dungeon_add_scene_tag(
    cx: &mut ExecCx,
    exec: &QuestExec,
) -> Result<(), ExecError> {
    run_or_hold(cx, exec, QuestExecType::DeferredDungeonAddSceneTag)
}

pub(super) fn deferred_dungeon_del_scene_tag(
    cx: &mut ExecCx,
    exec: &QuestExec,
) -> Result<(), ExecError> {
    run_or_hold(cx, exec, QuestExecType::DeferredDungeonDelSceneTag)
}

/// `["1314", "3", "2061"]`: the dungeon, then the scene point its exit leads to.
pub(super) fn modify_dungeon_exit_point(
    cx: &mut ExecCx,
    exec: &QuestExec,
) -> Result<(), ExecError> {
    run_or_hold(cx, exec, QuestExecType::ModifyDungeonExitPoint)
}

/// After an entry into `dungeon_id`: its held execs run in hold order and are dropped.
pub(crate) fn run_held(world: &mut World, player: Entity, dungeon_id: DungeonId) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };
    let any_due = world
        .get::<ExecState>(player)
        .is_some_and(|state| state.held.iter().any(|exec| exec.dungeon_id == dungeon_id));
    if !any_due {
        return;
    }

    let held = {
        let mut state = exec_state(world, player);
        let (due, kept) = state
            .held
            .drain(..)
            .partition(|exec| exec.dungeon_id == dungeon_id);
        state.held = kept;
        due
    };

    for exec in held {
        let mut cx = ExecCx {
            world,
            player,
            uid,
            quest: exec.quest,
            main: exec.main,
        };
        if let Err(error) = run_in_dungeon(&mut cx, exec.kind, &exec.params) {
            warn!("quest {}: held {:?} failed: {error}", exec.quest, exec.kind);
        }
    }
}

/// Only the dungeon is read here; the rest is read when the exec runs.
fn run_or_hold(cx: &mut ExecCx, exec: &QuestExec, kind: QuestExecType) -> Result<(), ExecError> {
    let dungeon_id = DungeonId(ExecParams::of(exec).u32(0)?);

    let here = (WorldReads::of(cx.world).cur_dungeon)(cx.world, cx.player);
    if here == Some(dungeon_id) {
        return run_in_dungeon(cx, kind, &exec.params);
    }

    let held = HeldExec {
        dungeon_id,
        kind,
        quest: cx.quest,
        main: cx.main,
        params: exec.params.clone(),
    };
    exec_state(cx.world, cx.player).held.push(held);
    Ok(())
}

/// The inner exec reads its params from `params[1]` on; its errors name the exec's own index.
fn run_in_dungeon(
    cx: &mut ExecCx,
    kind: QuestExecType,
    params: &[Box<str>],
) -> Result<(), ExecError> {
    let run = match kind {
        QuestExecType::ModifyDungeonExitPoint => {
            return set_exit_point(cx, ExecParams::new(params));
        }
        QuestExecType::DeferredDungeonRefreshGroupSuite => world::refresh_group_suite,
        QuestExecType::DeferredDungeonModifyWeatherArea => world::modify_weather_area,
        QuestExecType::DeferredDungeonNotifyGroupLua => world::notify_group_lua,
        QuestExecType::DeferredDungeonAddSceneTag => world::add_scene_tag,
        QuestExecType::DeferredDungeonDelSceneTag => world::del_scene_tag,
        other => {
            warn!("{other:?} is no dungeon exec, dropped");
            return Ok(());
        }
    };
    let inner = QuestExec {
        kind: TypeName::Known(kind),
        params: params[1..].to_vec(),
    };
    run(cx, &inner).map_err(|error| shift(error, 1))
}

fn set_exit_point(cx: &mut ExecCx, params: ExecParams) -> Result<(), ExecError> {
    let (dungeon_id, scene_id, point_id) = exit_point(cx.world, params)?;
    let exit = SetDungeonExitPoint {
        uid: cx.uid,
        dungeon_id,
        scene_id,
        point_id,
    };

    request(cx.world, exit);
    Ok(())
}

fn exit_point(
    world: &World,
    params: ExecParams,
) -> Result<(DungeonId, SceneId, PointId), ExecError> {
    let dungeon_id = DungeonId(params.u32(0)?);
    let scene_id = SceneId(params.u32(1)?);
    let point_id = PointId(params.u32(2)?);

    let known = tables(world)
        .scene()
        .points
        .get(&scene_id)
        .is_some_and(|points| points.get(point_id).is_some());
    if !known {
        return Err(params.bad(2, "a point of the scene"));
    }
    Ok((dungeon_id, scene_id, point_id))
}

fn shift(error: ExecError, by: usize) -> ExecError {
    match error {
        ExecError::BadParam { index, raw, want } => ExecError::BadParam {
            index: index + by,
            raw,
            want,
        },
        ExecError::MissingParam { index } => ExecError::MissingParam { index: index + by },
        refused => refused,
    }
}

#[cfg(test)]
mod tests {
    use open_shen_types::{GroupId, QuestId};

    use super::*;
    use crate::intent::{RefreshGroupSuite, SetSceneTag, TagOp};
    use crate::testing::{Harness, MAIN, QUEST, SCENE_POINT, UID, run_exec};
    use crate::trigger::{QuestTrigger, trigger};

    const DUNGEON: DungeonId = DungeonId(1345);

    fn in_dungeon(harness: &mut Harness) {
        harness.world.insert_resource(WorldReads {
            cur_dungeon: |_, _| Some(DUNGEON),
            ..WorldReads::default()
        });
    }

    fn held(harness: &Harness) -> Vec<HeldExec> {
        harness
            .world
            .get::<ExecState>(harness.player)
            .map(|state| state.held.clone())
            .unwrap_or_default()
    }

    fn refresh(group: u32, suite: u32) -> String {
        let refresh = RefreshGroupSuite {
            uid: UID,
            scene_id: SceneId(20374),
            group_id: GroupId(group),
            suite,
        };
        format!("{refresh:?}")
    }

    fn tag(tag: u32, op: TagOp) -> String {
        let set = SetSceneTag {
            uid: UID,
            scene_id: SceneId(20374),
            tag,
            op,
        };
        format!("{set:?}")
    }

    #[test]
    fn a_dungeon_exec_runs_at_once_while_the_player_is_in_its_dungeon() {
        let mut harness = Harness::new();
        in_dungeon(&mut harness);

        run_exec(
            &mut harness,
            QUEST,
            MAIN,
            deferred_dungeon_refresh_group_suite,
            &["1345", "20374", "220374002,1;220374004,2"],
        )
        .unwrap();
        run_exec(
            &mut harness,
            QUEST,
            MAIN,
            deferred_dungeon_add_scene_tag,
            &["1345", "20374", "2236"],
        )
        .unwrap();

        let wanted = [
            refresh(220374002, 1),
            refresh(220374004, 2),
            tag(2236, TagOp::Add),
        ];
        assert_eq!(harness.intents(), wanted);
        assert!(held(&harness).is_empty());
    }

    #[test]
    fn a_dungeon_exec_elsewhere_is_held_until_its_dungeon_is_entered() {
        let mut harness = Harness::new();

        run_exec(
            &mut harness,
            QUEST,
            MAIN,
            deferred_dungeon_del_scene_tag,
            &["1345", "20374", "2237"],
        )
        .unwrap();
        run_exec(
            &mut harness,
            QUEST,
            MAIN,
            deferred_dungeon_refresh_group_suite,
            &["1345", "20374", "220374009,1"],
        )
        .unwrap();
        run_exec(
            &mut harness,
            QUEST,
            MAIN,
            deferred_dungeon_add_scene_tag,
            &["1349", "20374", "2236"],
        )
        .unwrap();
        let waiting = harness.intents();
        let entered = QuestTrigger::EnterDungeon {
            dungeon_id: DUNGEON,
        };
        trigger(&mut harness.world, harness.player, entered);
        harness.settle();

        assert!(waiting.is_empty());
        assert_eq!(
            harness.intents(),
            [tag(2237, TagOp::Del), refresh(220374009, 1)]
        );
        let left: Vec<DungeonId> = held(&harness).iter().map(|exec| exec.dungeon_id).collect();
        assert_eq!(left, [DungeonId(1349)]);
    }

    #[test]
    fn a_dungeon_entry_with_nothing_held_leaves_the_exec_state_alone() {
        let mut harness = Harness::new();
        let changed = |harness: &Harness| {
            let state = harness.world.entity(harness.player).get_ref::<ExecState>();
            state.map(|state| state.last_changed())
        };
        let before = changed(&harness);
        harness.world.increment_change_tick();

        run_held(&mut harness.world, harness.player, DUNGEON);

        assert_eq!(changed(&harness), before);
    }

    #[test]
    fn a_held_exec_runs_as_the_quest_that_held_it() {
        let mut harness = Harness::new();
        let quest = QuestId(702911);

        run_exec(
            &mut harness,
            quest,
            MAIN,
            deferred_dungeon_notify_group_lua,
            &["1345", "20374", "220374074"],
        )
        .unwrap();

        let wanted = HeldExec {
            dungeon_id: DUNGEON,
            kind: QuestExecType::DeferredDungeonNotifyGroupLua,
            quest,
            main: MAIN,
            params: vec!["1345".into(), "20374".into(), "220374074".into()],
        };
        assert_eq!(held(&harness), [wanted]);
    }

    #[test]
    fn a_dungeon_exec_without_its_dungeon_is_not_held_and_a_bad_one_fails_in_it() {
        let mut harness = Harness::new();
        let no_dungeon = run_exec(
            &mut harness,
            QUEST,
            MAIN,
            deferred_dungeon_add_scene_tag,
            &["dungeon", "20374", "2236"],
        );
        in_dungeon(&mut harness);

        let bad = run_exec(
            &mut harness,
            QUEST,
            MAIN,
            deferred_dungeon_refresh_group_suite,
            &["1345", "20374", "x"],
        );
        let short = run_exec(
            &mut harness,
            QUEST,
            MAIN,
            deferred_dungeon_modify_weather_area,
            &["1345", "7226"],
        );

        assert!(matches!(
            no_dungeon,
            Err(ExecError::BadParam { index: 0, .. })
        ));
        assert!(matches!(bad, Err(ExecError::BadParam { index: 2, .. })));
        assert!(matches!(short, Err(ExecError::MissingParam { index: 2 })));
        assert!(held(&harness).is_empty());
        assert!(harness.intents().is_empty());
    }

    #[test]
    fn the_exit_point_moves_to_a_known_scene_point_of_its_dungeon() {
        let mut harness = Harness::new();
        let point = SCENE_POINT.0.to_string();
        let point = point.as_str();
        in_dungeon(&mut harness);

        run_exec(
            &mut harness,
            QUEST,
            MAIN,
            modify_dungeon_exit_point,
            &["1345", "3", point],
        )
        .unwrap();
        let unknown = run_exec(
            &mut harness,
            QUEST,
            MAIN,
            modify_dungeon_exit_point,
            &["1345", "3", "99999"],
        );

        let exit = SetDungeonExitPoint {
            uid: UID,
            dungeon_id: DUNGEON,
            scene_id: SceneId(3),
            point_id: SCENE_POINT,
        };
        assert_eq!(harness.intents(), [format!("{exit:?}")]);
        assert!(matches!(unknown, Err(ExecError::BadParam { index: 2, .. })));
    }
}
