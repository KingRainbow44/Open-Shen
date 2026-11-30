//! Post-3.4 execs bound to a dungeon, built on an assumed reading: run there, else held for it.

use open_shen_ecs::prelude::*;
use open_shen_resources::{QuestExec, QuestExecType, TypeName};
use open_shen_types::{DungeonId, PointId, QuestId, SceneId};
use tracing::warn;

use super::world::{self, quest_state};
use super::{ExecCx, ExecError, ExecParams, count_failure};
use crate::exec_state::{ExecState, HeldExec, exec_state};
use crate::intent::{SetDungeonExitPoint, SetDungeonWeatherArea};
use crate::reads::WorldReads;
use crate::state::QuestState;
use crate::tables;

/// `["1345", "20374", "220374009,1"]`: the dungeon, then `REFRESH_GROUP_SUITE`'s params.
pub(super) fn deferred_dungeon_refresh_group_suite(
    cx: &mut ExecCx,
    exec: &QuestExec,
) -> Result<(), ExecError> {
    run_or_hold(cx, exec, QuestExecType::DeferredDungeonRefreshGroupSuite)
}

/// `["1345", "7226", "0", "1"]`: the dungeon, then an area of its scene and its state.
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

/// After an entry into `dungeon_id` in the player's own world: its held execs run, in hold order.
pub(crate) fn run_held(world: &mut World, player: Entity, dungeon_id: DungeonId) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };
    let any_due = world
        .get::<ExecState>(player)
        .is_some_and(|state| state.held.iter().any(|exec| exec.dungeon_id == dungeon_id));
    if !any_due || !(WorldReads::of(world).own_world)(world, uid) {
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
        if let Err(error) = run_in_dungeon(&mut cx, exec.kind, &exec.params, exec.quest_state) {
            warn!("quest {}: held {:?} failed: {error}", exec.quest, exec.kind);
            count_failure(world, exec.main, exec.kind);
        }
    }
}

/// A rolled back step's held execs go, so its next finish holds them afresh.
pub(crate) fn drop_held(world: &mut World, player: Entity, quest: QuestId) {
    let holds = world
        .get::<ExecState>(player)
        .is_some_and(|state| state.held.iter().any(|exec| exec.quest == quest));
    if holds {
        exec_state(world, player)
            .held
            .retain(|exec| exec.quest != quest);
    }
}

/// Only the dungeon is read here, the rest when the exec runs; a repeated step holds it once.
fn run_or_hold(cx: &mut ExecCx, exec: &QuestExec, kind: QuestExecType) -> Result<(), ExecError> {
    let params = ExecParams::of(exec);
    let dungeon_id = DungeonId(params.u32(0)?);
    let known = tables(cx.world)
        .try_dungeon()
        .is_none_or(|dungeons| dungeons.dungeons.contains(dungeon_id));
    if !known {
        return Err(params.bad(0, "a dungeon"));
    }
    let state = quest_state(cx);

    let here = (WorldReads::of(cx.world).cur_dungeon)(cx.world, cx.player);
    let own = (WorldReads::of(cx.world).own_world)(cx.world, cx.uid);
    if here == Some(dungeon_id) && own {
        return run_in_dungeon(cx, kind, &exec.params, state);
    }

    let held = HeldExec {
        dungeon_id,
        kind,
        quest: cx.quest,
        main: cx.main,
        quest_state: state,
        params: exec.params.clone(),
    };
    let mut execs = exec_state(cx.world, cx.player);
    if !execs.held.contains(&held) {
        execs.held.push(held);
    }

    Ok(())
}

/// The inner exec reads its params from `params[1]` on; its errors name the exec's own index.
fn run_in_dungeon(
    cx: &mut ExecCx,
    kind: QuestExecType,
    params: &[Box<str>],
    state: QuestState,
) -> Result<(), ExecError> {
    if kind == QuestExecType::ModifyDungeonExitPoint {
        return set_exit_point(cx, ExecParams::new(params));
    }
    let inner = QuestExec {
        kind: TypeName::Known(kind),
        params: params.get(1..).unwrap_or_default().to_vec(),
    };
    let ran = match kind {
        QuestExecType::DeferredDungeonRefreshGroupSuite => world::refresh_group_suite(cx, &inner),
        QuestExecType::DeferredDungeonModifyWeatherArea => dungeon_weather_area(cx, &inner),
        QuestExecType::DeferredDungeonNotifyGroupLua => {
            world::notify_group_lua_as(cx, &inner, state)
        }
        QuestExecType::DeferredDungeonAddSceneTag => world::add_scene_tag(cx, &inner),
        QuestExecType::DeferredDungeonDelSceneTag => world::del_scene_tag(cx, &inner),
        other => {
            warn!("{other:?} is no dungeon exec, dropped");
            return Ok(());
        }
    };

    ran.map_err(|error| shift(error, 1))
}

/// `MODIFY_WEATHER_AREA`'s params; a third number is unread.
fn dungeon_weather_area(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    for (area_id, state) in world::weather_areas(exec)? {
        let area = SetDungeonWeatherArea {
            uid: cx.uid,
            area_id,
            state,
        };
        request(cx.world, area);
    }
    Ok(())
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
    use open_shen_types::GroupId;

    use super::*;
    use crate::exec::QuestExecFailures;
    use crate::intent::{
        AreaState, NotifyGroupLua, QuestLuaEvent, RefreshGroupSuite, SetSceneTag, TagOp,
    };
    use crate::testing::{Harness, MAIN, QUEST, SCENE_POINT, UID, run_exec};
    use crate::trigger::{QuestTrigger, trigger};

    const DUNGEON: DungeonId = DungeonId(1345);
    const OTHER_DUNGEON: DungeonId = DungeonId(1349);

    fn in_dungeon(harness: &mut Harness) {
        harness.world.insert_resource(WorldReads {
            cur_dungeon: |_, _| Some(DUNGEON),
            ..WorldReads::default()
        });
    }

    fn as_guest(harness: &mut Harness) {
        let reads = WorldReads {
            own_world: |_, _| false,
            ..WorldReads::of(&harness.world)
        };
        harness.world.insert_resource(reads);
    }

    fn held(harness: &Harness) -> Vec<HeldExec> {
        harness
            .world
            .get::<ExecState>(harness.player)
            .map(|state| state.held.clone())
            .unwrap_or_default()
    }

    fn hold(harness: &mut Harness, exec: HeldExec) {
        exec_state(&mut harness.world, harness.player)
            .held
            .push(exec);
    }

    fn enter(harness: &mut Harness, dungeon_id: DungeonId) {
        let entered = QuestTrigger::EnterDungeon { dungeon_id };
        trigger(&mut harness.world, harness.player, entered);
        harness.settle();
    }

    fn held_exec(kind: QuestExecType, params: &[&str]) -> HeldExec {
        HeldExec {
            dungeon_id: DUNGEON,
            kind,
            quest: QUEST,
            main: MAIN,
            quest_state: QuestState::Finished,
            params: params.iter().map(|param| (*param).into()).collect(),
        }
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
        enter(&mut harness, DUNGEON);

        assert!(waiting.is_empty());
        assert_eq!(
            harness.intents(),
            [tag(2237, TagOp::Del), refresh(220374009, 1)]
        );
        let left: Vec<DungeonId> = held(&harness).iter().map(|exec| exec.dungeon_id).collect();
        assert_eq!(left, [OTHER_DUNGEON]);
    }

    #[test]
    fn a_dungeon_entry_with_nothing_due_leaves_the_exec_state_alone() {
        let mut harness = Harness::new();
        let other = HeldExec {
            dungeon_id: OTHER_DUNGEON,
            ..held_exec(
                QuestExecType::DeferredDungeonAddSceneTag,
                &["1349", "20374", "1"],
            )
        };
        hold(&mut harness, other);
        let changed = |harness: &Harness| {
            let state = harness.world.entity(harness.player).get_ref::<ExecState>();
            state.map(|state| state.last_changed())
        };
        let before = changed(&harness);
        harness.world.increment_change_tick();

        run_held(&mut harness.world, harness.player, DUNGEON);

        assert_eq!(changed(&harness), before);
        assert_eq!(held(&harness).len(), 1);
    }

    #[test]
    fn a_held_exec_keeps_its_quest_and_the_state_the_quest_had() {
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
            quest,
            quest_state: QuestState::None,
            ..held_exec(
                QuestExecType::DeferredDungeonNotifyGroupLua,
                &["1345", "20374", "220374074"],
            )
        };
        assert_eq!(held(&harness), [wanted]);
    }

    #[test]
    fn a_held_group_notify_tells_the_state_its_quest_had_when_held() {
        let mut harness = Harness::new();
        let exec = held_exec(
            QuestExecType::DeferredDungeonNotifyGroupLua,
            &["1345", "20374", "220374074"],
        );
        hold(&mut harness, exec);

        enter(&mut harness, DUNGEON);

        let notify = NotifyGroupLua {
            uid: UID,
            scene_id: SceneId(20374),
            group_id: GroupId(220374074),
            quest: QUEST,
            event: QuestLuaEvent::Finished,
        };
        assert_eq!(harness.intents(), [format!("{notify:?}")]);
    }

    #[test]
    fn the_same_exec_of_the_same_quest_is_held_once() {
        let mut harness = Harness::new();
        let params = ["1345", "20374", "2236"];

        run_exec(
            &mut harness,
            QUEST,
            MAIN,
            deferred_dungeon_add_scene_tag,
            &params,
        )
        .unwrap();
        run_exec(
            &mut harness,
            QUEST,
            MAIN,
            deferred_dungeon_add_scene_tag,
            &params,
        )
        .unwrap();
        run_exec(
            &mut harness,
            QuestId(702912),
            MAIN,
            deferred_dungeon_add_scene_tag,
            &params,
        )
        .unwrap();

        let quests: Vec<QuestId> = held(&harness).iter().map(|exec| exec.quest).collect();
        assert_eq!(quests, [QUEST, QuestId(702912)]);
    }

    #[test]
    fn dropping_a_quests_held_execs_keeps_the_other_quests() {
        let mut harness = Harness::new();
        let tag_exec = |quest| HeldExec {
            quest,
            ..held_exec(
                QuestExecType::DeferredDungeonAddSceneTag,
                &["1345", "20374", "1"],
            )
        };
        hold(&mut harness, tag_exec(QUEST));
        hold(&mut harness, tag_exec(QuestId(702912)));

        drop_held(&mut harness.world, harness.player, QUEST);

        let quests: Vec<QuestId> = held(&harness).iter().map(|exec| exec.quest).collect();
        assert_eq!(quests, [QuestId(702912)]);
    }

    #[test]
    fn held_execs_wait_while_the_player_is_a_guest() {
        let mut harness = Harness::new();
        in_dungeon(&mut harness);
        as_guest(&mut harness);

        run_exec(
            &mut harness,
            QUEST,
            MAIN,
            deferred_dungeon_add_scene_tag,
            &["1345", "20374", "2236"],
        )
        .unwrap();
        enter(&mut harness, DUNGEON);

        assert!(harness.intents().is_empty());
        assert_eq!(held(&harness).len(), 1);
    }

    #[test]
    fn a_held_exec_saved_without_params_fails_and_is_counted() {
        let mut harness = Harness::new();
        let failures = QuestExecFailures::default();
        harness.world.insert_resource(failures.clone());
        hold(
            &mut harness,
            held_exec(QuestExecType::DeferredDungeonAddSceneTag, &[]),
        );

        enter(&mut harness, DUNGEON);

        assert!(harness.intents().is_empty());
        assert!(held(&harness).is_empty());
        let kind = QuestExecType::DeferredDungeonAddSceneTag;
        assert_eq!(failures.snapshot().get(&(MAIN, kind)), Some(&1));
    }

    #[test]
    fn a_held_exit_point_is_asked_for_on_entry() {
        let mut harness = Harness::new();
        let point = SCENE_POINT.0.to_string();

        run_exec(
            &mut harness,
            QUEST,
            MAIN,
            modify_dungeon_exit_point,
            &["1345", "3", point.as_str()],
        )
        .unwrap();
        let waiting = harness.intents();
        enter(&mut harness, DUNGEON);

        let exit = SetDungeonExitPoint {
            uid: UID,
            dungeon_id: DUNGEON,
            scene_id: SceneId(3),
            point_id: SCENE_POINT,
        };
        assert!(waiting.is_empty());
        assert_eq!(harness.intents(), [format!("{exit:?}")]);
    }

    #[test]
    fn a_dungeon_weather_exec_asks_for_an_area_of_the_dungeon_it_is_in() {
        let mut harness = Harness::new();
        in_dungeon(&mut harness);

        run_exec(
            &mut harness,
            QUEST,
            MAIN,
            deferred_dungeon_modify_weather_area,
            &["1345", "7226", "0", "1"],
        )
        .unwrap();

        let area = SetDungeonWeatherArea {
            uid: UID,
            area_id: 7226,
            state: AreaState::Closed,
        };
        assert_eq!(harness.intents(), [format!("{area:?}")]);
    }

    #[test]
    fn a_dungeon_exec_naming_no_dungeon_or_an_unknown_one_is_not_held() {
        let mut harness = Harness::new();

        let no_dungeon = run_exec(
            &mut harness,
            QUEST,
            MAIN,
            deferred_dungeon_add_scene_tag,
            &["dungeon", "20374", "2236"],
        );
        let unknown = run_exec(
            &mut harness,
            QUEST,
            MAIN,
            deferred_dungeon_add_scene_tag,
            &["99999", "20374", "2236"],
        );

        assert!(matches!(
            no_dungeon,
            Err(ExecError::BadParam { index: 0, .. })
        ));
        assert!(matches!(unknown, Err(ExecError::BadParam { index: 0, .. })));
        assert!(held(&harness).is_empty());
    }

    #[test]
    fn a_bad_dungeon_exec_fails_in_its_dungeon_naming_its_own_param() {
        let mut harness = Harness::new();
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
