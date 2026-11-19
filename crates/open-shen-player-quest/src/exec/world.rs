//! Execs on the world: group suites and Lua events, scene and level tags, weather, game time.

use open_shen_ecs::prelude::*;
use open_shen_resources::QuestExec;
use open_shen_types::{GroupId, Retcode, SceneId};

use super::{ExecCx, ExecError, ExecParams};
use crate::intent::{
    AreaState, ChangeLevelTag, NotifyGroupLua, QuestLuaEvent, RefreshGroupSuite, SetGameTime,
    SetSceneTag, SetWeatherArea, TagOp,
};
use crate::state::{QuestBook, QuestState};

/// `params[1]` is `group,suite;group,suite`; an odd trailing group is dropped, as official.
pub(super) fn refresh_group_suite(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    let params = ExecParams::of(exec);
    let scene_id = SceneId(params.u32(0)?);
    let list = params.list(1, &[',', ';'])?;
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
    let list = params.list(1, &[','])?;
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

/// Official picks the event from the exec's own quest state: started, else finished or failed.
pub(super) fn notify_group_lua(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    let params = ExecParams::of(exec);
    let scene_id = SceneId(params.u32(0)?);
    let groups = params.list(1, &[','])?;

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

/// A weather area id, then 1 to open it or 0 to close it.
pub(super) fn set_weather_gadget(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    let params = ExecParams::of(exec);
    let area_id = params.u32(0)?;
    let open = params.u32(1)? != 0;

    weather_area(cx, area_id, open);
    Ok(())
}

/// `a;b` areas paired with `1;0` flags; the shorter list ends it.
pub(super) fn modify_weather_area(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    let params = ExecParams::of(exec);
    let areas = params.list(0, &[';'])?;
    let flags = params.list(1, &[';'])?;

    for (area_id, flag) in areas.into_iter().zip(flags) {
        weather_area(cx, area_id, flag != 0);
    }
    Ok(())
}

/// `params[0]` is an hour of day, fractions allowed.
pub(super) fn set_game_time(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    let hour = ExecParams::of(exec).f32(0)?;
    let minute_of_day = (60.0 * hour) as u32;

    request(
        cx.world,
        SetGameTime {
            uid: cx.uid,
            minute_of_day,
        },
    );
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

fn weather_area(cx: &mut ExecCx, area_id: u32, open: bool) {
    let state = if open {
        AreaState::Open
    } else {
        AreaState::Closed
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
    fn notify_group_lua_carries_the_quest_state_to_each_group() {
        let mut harness = Harness::with_live_quest();
        let groups = &["3", "133103908,133103913"];

        let mut book = harness.world.get_mut::<QuestBook>(harness.player).unwrap();
        book.quests.get_mut(&QUEST).unwrap().state = QuestState::Failed;

        run_exec(
            &mut harness,
            QUEST,
            MAIN,
            notify_group_lua,
            &["3", "133103908"],
        )
        .unwrap();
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
            [notify(133103908, QuestLuaEvent::Failed)]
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

    #[test]
    fn modify_weather_area_pairs_areas_with_their_flags() {
        let mut harness = Harness::new();

        run_exec(
            &mut harness,
            QUEST,
            MAIN,
            modify_weather_area,
            &["3507;3508;3509", "1;0"],
        )
        .unwrap();

        let area = |area_id, state| {
            format!(
                "{:?}",
                SetWeatherArea {
                    uid: UID,
                    area_id,
                    state
                }
            )
        };
        assert_eq!(
            harness.intents(),
            [area(3507, AreaState::Open), area(3508, AreaState::Closed)]
        );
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
}
