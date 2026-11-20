//! Execs on the world: group suites and Lua events, scene and level tags, weather, game time.

use open_shen_ecs::prelude::*;
use open_shen_resources::QuestExec;
use open_shen_types::{GroupId, Retcode, SceneId, Uid};

use super::{ExecCx, ExecError, ExecParams};
use crate::intent::{
    AreaState, ChangeLevelTag, FillCurAvatarEnergy, NotifyGroupLua, QuestLuaEvent,
    RefreshGroupMonster, RefreshGroupSuite, SetGameTime, SetSceneTag, SetWeatherArea, TagOp,
};
use crate::state::{QuestBook, QuestState};

/// `params[1]` is `group,suite;group,suite`; an odd trailing group is dropped, as official.
pub(super) fn refresh_group_suite(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    let params = ExecParams::of(exec);
    let scene_id = SceneId(params.u32(0)?);
    let list = params.trimmed_list(1, &[',', ';'])?;
    let (pairs, _) = list.as_chunks::<2>();
    if pairs.is_empty() {
        return Err(params.bad(1, "group,suite pairs"));
    }

    for &[group, suite] in pairs {
        let refresh = RefreshGroupSuite {
            uid: cx.uid,
            scene_id,
            group_id: GroupId(group),
            suite,
        };
        request(cx.world, refresh);
    }
    Ok(())
}

/// `params[1]` is the group, then the suites one is drawn from evenly.
pub(super) fn refresh_group_suite_random(
    cx: &mut ExecCx,
    exec: &QuestExec,
) -> Result<(), ExecError> {
    let params = ExecParams::of(exec);
    let scene_id = SceneId(params.u32(0)?);
    let list = params.trimmed_list(1, &[','])?;
    let [group, suites @ ..] = list.as_slice() else {
        return Err(params.bad(1, "a group and its suites"));
    };
    if suites.is_empty() {
        return Err(params.bad(1, "a group and its suites"));
    }

    let pick = cx
        .world
        .resource_mut::<WorldRng>()
        .below(suites.len() as u32);
    let refresh = RefreshGroupSuite {
        uid: cx.uid,
        scene_id,
        group_id: GroupId(*group),
        suite: suites[pick as usize],
    };
    request(cx.world, refresh);
    Ok(())
}

/// `params[0]` is the group alone; the world looks for it in the player's current scene.
pub(super) fn refresh_group_monster(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    let group_id = GroupId(ExecParams::of(exec).u32(0)?);

    request(
        cx.world,
        RefreshGroupMonster {
            uid: cx.uid,
            group_id,
        },
    );
    Ok(())
}

/// Official picks the event from the exec's own quest state: started, else finished or failed.
pub(super) fn notify_group_lua(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    let params = ExecParams::of(exec);
    let scene_id = SceneId(params.u32(0)?);
    let groups = params.trimmed_list(1, &[','])?;

    let state = cx
        .world
        .get::<QuestBook>(cx.player)
        .and_then(|book| book.quest(cx.quest))
        .map(|quest| quest.state);
    let event = match state {
        Some(QuestState::Unfinished) => QuestLuaEvent::Started,
        Some(QuestState::Finished) => QuestLuaEvent::Finished,
        Some(QuestState::Failed) => QuestLuaEvent::Failed,
        _ => return Err(ExecError::Refused(Retcode::FAIL)),
    };

    for group in groups {
        let notify = NotifyGroupLua {
            uid: cx.uid,
            scene_id,
            group_id: GroupId(group),
            quest: cx.quest,
            event,
        };
        request(cx.world, notify);
    }
    Ok(())
}

pub(super) fn add_scene_tag(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    scene_tag(cx, exec, TagOp::Add)
}

pub(super) fn del_scene_tag(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    scene_tag(cx, exec, TagOp::Del)
}

pub(super) fn change_scene_level_tag(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    let level_tag = ExecParams::of(exec).u32(0)?;

    request(
        cx.world,
        ChangeLevelTag {
            uid: cx.uid,
            level_tag,
        },
    );
    Ok(())
}

/// A weather row's `areaID`, then its state: any non-zero opens it, as official.
pub(super) fn set_weather_gadget(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    let params = ExecParams::of(exec);
    let area_id = params.u32(0)?;
    let state = params.u32(1)?;

    weather_area(cx, area_id, state);

    Ok(())
}

/// `a;b` areas paired with `1;0` states, untrimmed; the shorter list ends it.
pub(super) fn modify_weather_area(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    let params = ExecParams::of(exec);
    let areas = params.list(0, &[';'])?;
    let states = params.list(1, &[';'])?;

    for (area_id, state) in areas.into_iter().zip(states) {
        weather_area(cx, area_id, state);
    }

    Ok(())
}

pub(super) fn add_cur_avatar_energy(cx: &mut ExecCx, _: &QuestExec) -> Result<(), ExecError> {
    request(cx.world, FillCurAvatarEnergy { uid: cx.uid });
    Ok(())
}

pub(super) fn set_game_time(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    request_game_time(cx.world, cx.uid, ExecParams::of(exec))
}

/// Hours in `params[0]`, the quest and talk execs alike; a bad number is midnight, as official.
pub(crate) fn request_game_time(
    world: &mut World,
    uid: Uid,
    params: ExecParams,
) -> Result<(), ExecError> {
    // Official's unseen `strToNum<float>` may keep a prefix like "7.5x"; this reads it as 0.
    let hour = match params.f32(0) {
        Err(ExecError::BadParam { .. }) => 0.0,
        hour => hour?,
    };
    let minute_of_day = (60.0 * hour) as u32;

    request(world, SetGameTime { uid, minute_of_day });
    Ok(())
}

fn scene_tag(cx: &mut ExecCx, exec: &QuestExec, op: TagOp) -> Result<(), ExecError> {
    let params = ExecParams::of(exec);
    let scene_id = SceneId(params.u32(0)?);
    let tag = params.u32(1)?;

    request(
        cx.world,
        SetSceneTag {
            uid: cx.uid,
            scene_id,
            tag,
            op,
        },
    );
    Ok(())
}

fn weather_area(cx: &mut ExecCx, area_id: u32, state: u32) {
    let state = match state {
        0 => AreaState::Closed,
        _ => AreaState::Open,
    };
    request(
        cx.world,
        SetWeatherArea {
            uid: cx.uid,
            area_id,
            state,
        },
    );
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use open_shen_types::QuestId;

    use super::*;
    use crate::gate::Gate;
    use crate::ops::{AcceptSource, QuestOp};
    use crate::testing::{Harness, MAIN, QUEST, UID, run_exec};

    fn refresh(group: u32, suite: u32) -> String {
        let refresh = RefreshGroupSuite {
            uid: UID,
            scene_id: SceneId(3),
            group_id: GroupId(group),
            suite,
        };
        format!("{refresh:?}")
    }

    #[test]
    fn add_cur_avatar_energy_asks_the_world_to_fill_the_current_avatar() {
        let mut harness = Harness::new();

        run_exec(&mut harness, QUEST, MAIN, add_cur_avatar_energy, &[]).unwrap();

        let fill = FillCurAvatarEnergy { uid: UID };
        assert_eq!(harness.intents(), [format!("{fill:?}")]);
    }

    #[test]
    fn refresh_group_suite_pushes_one_intent_per_pair() {
        let mut harness = Harness::new();
        let pairs = "133004058,2;133004059,3;133004060";

        run_exec(
            &mut harness,
            QUEST,
            MAIN,
            refresh_group_suite,
            &["3", pairs],
        )
        .unwrap();
        let lone = run_exec(
            &mut harness,
            QUEST,
            MAIN,
            refresh_group_suite,
            &["3", "133004058"],
        );

        assert_eq!(
            harness.intents(),
            [refresh(133004058, 2), refresh(133004059, 3)]
        );
        assert!(matches!(lone, Err(ExecError::BadParam { index: 1, .. })));
    }

    #[test]
    fn refresh_group_suite_random_draws_only_from_the_listed_suites() {
        let mut harness = Harness::new();
        let random = refresh_group_suite_random;

        for _ in 0..60 {
            run_exec(&mut harness, QUEST, MAIN, random, &["3", "133002285,2,3,4"]).unwrap();
        }

        let drawn: BTreeSet<String> = harness.intents().into_iter().collect();
        let listed = BTreeSet::from([
            refresh(133002285, 2),
            refresh(133002285, 3),
            refresh(133002285, 4),
        ]);
        assert_eq!(drawn, listed);
    }

    #[test]
    fn refresh_group_monster_asks_for_the_group_in_params_0() {
        let mut harness = Harness::new();

        run_exec(
            &mut harness,
            QUEST,
            MAIN,
            refresh_group_monster,
            &["133004015"],
        )
        .unwrap();
        let padded = run_exec(
            &mut harness,
            QUEST,
            MAIN,
            refresh_group_monster,
            &[" 133004015"],
        );
        let missing = run_exec(&mut harness, QUEST, MAIN, refresh_group_monster, &[]);

        let refresh = RefreshGroupMonster {
            uid: UID,
            group_id: GroupId(133004015),
        };
        assert_eq!(harness.intents(), [format!("{refresh:?}")]);
        assert!(matches!(padded, Err(ExecError::BadParam { index: 0, .. })));
        assert!(matches!(missing, Err(ExecError::MissingParam { index: 0 })));
    }

    #[test]
    fn notify_group_lua_carries_the_quest_state_to_each_group() {
        let mut harness = Harness::with_live_quest();
        let groups = &["3", "133103908,133103913"];

        let mut book = harness.world.get_mut::<QuestBook>(harness.player).unwrap();
        book.quests.get_mut(&QUEST).unwrap().state = QuestState::Failed;

        run_exec(&mut harness, QUEST, MAIN, notify_group_lua, groups).unwrap();
        let gone = run_exec(&mut harness, QuestId(1), MAIN, notify_group_lua, groups);

        let notify = |group, event| {
            let notify = NotifyGroupLua {
                uid: UID,
                scene_id: SceneId(3),
                group_id: GroupId(group),
                quest: QUEST,
                event,
            };
            format!("{notify:?}")
        };
        assert_eq!(
            harness.intents(),
            [
                notify(133103908, QuestLuaEvent::Failed),
                notify(133103913, QuestLuaEvent::Failed)
            ]
        );
        assert!(matches!(gone, Err(ExecError::Refused(_))));
    }

    #[test]
    fn notify_group_lua_names_the_started_quest() {
        let mut harness = Harness::new();
        harness.push(QuestOp::Accept {
            quest: QUEST,
            source: AcceptSource::Cond,
            gate: Gate::Honour,
        });
        harness.clear_events();

        run_exec(
            &mut harness,
            QUEST,
            MAIN,
            notify_group_lua,
            &["3", "133103908"],
        )
        .unwrap();

        let started = NotifyGroupLua {
            uid: UID,
            scene_id: SceneId(3),
            group_id: GroupId(133103908),
            quest: QUEST,
            event: QuestLuaEvent::Started,
        };
        assert_eq!(harness.intents(), [format!("{started:?}")]);
    }

    fn weather(area_id: u32, state: AreaState) -> String {
        let weather = SetWeatherArea {
            uid: UID,
            area_id,
            state,
        };
        format!("{weather:?}")
    }

    #[test]
    fn set_weather_gadget_opens_on_any_non_zero_state() {
        let mut harness = Harness::new();

        for state in ["2", "0"] {
            run_exec(
                &mut harness,
                QUEST,
                MAIN,
                set_weather_gadget,
                &["3137", state],
            )
            .unwrap();
        }
        let lone = run_exec(&mut harness, QUEST, MAIN, set_weather_gadget, &["3137"]);

        assert_eq!(
            harness.intents(),
            [
                weather(3137, AreaState::Open),
                weather(3137, AreaState::Closed)
            ]
        );
        assert!(matches!(lone, Err(ExecError::MissingParam { index: 1 })));
    }

    #[test]
    fn modify_weather_area_pairs_areas_with_their_states() {
        let mut harness = Harness::new();
        let modify = modify_weather_area;

        run_exec(
            &mut harness,
            QUEST,
            MAIN,
            modify,
            &["3507;3508;3509", "1;0"],
        )
        .unwrap();
        let padded = run_exec(&mut harness, QUEST, MAIN, modify, &["3507; 3508", "1;1"]);

        assert_eq!(
            harness.intents(),
            [
                weather(3507, AreaState::Open),
                weather(3508, AreaState::Closed)
            ]
        );
        assert!(matches!(padded, Err(ExecError::BadParam { index: 0, .. })));
    }

    #[test]
    fn set_game_time_takes_fractional_hours() {
        let mut harness = Harness::new();

        run_exec(&mut harness, QUEST, MAIN, set_game_time, &["14.5"]).unwrap();

        let time = SetGameTime {
            uid: UID,
            minute_of_day: 870,
        };
        assert_eq!(harness.intents(), [format!("{time:?}")]);
    }

    #[test]
    fn set_game_time_reads_a_bad_hour_as_midnight_and_fails_only_a_missing_one() {
        let mut harness = Harness::new();

        run_exec(&mut harness, QUEST, MAIN, set_game_time, &["x"]).unwrap();
        let missing = run_exec(&mut harness, QUEST, MAIN, set_game_time, &[]);

        let midnight = SetGameTime {
            uid: UID,
            minute_of_day: 0,
        };
        assert_eq!(harness.intents(), [format!("{midnight:?}")]);
        assert!(matches!(missing, Err(ExecError::MissingParam { index: 0 })));
    }
}
