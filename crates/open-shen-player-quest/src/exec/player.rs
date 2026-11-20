//! Execs on the player's own state: scene points and areas, open states, props and elements.

use open_shen_ecs::prelude::*;
use open_shen_player_core::avatar;
use open_shen_player_core::basic::open_state::{self, OpenStateId};
use open_shen_player_core::basic::props::PlayerProp;
use open_shen_player_core::basic::set_prop;
use open_shen_player_core::scene_progress::{self, PointVisibility};
use open_shen_resources::QuestExec;
use open_shen_types::{ElementType, PointId, Retcode, SceneId};

use super::{ExecCx, ExecError, ExecParams};
use crate::intent::{ChangeAvatarElement, LockGameTime, LockWeather, QuestLock};

/// Official `unlockPoint` over the list: the first point that cannot unlock ends it.
pub(super) fn unlock_point(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    let params = ExecParams::of(exec);
    let scene = SceneId(params.u32(0)?);

    for point in params.list(1, &[','])? {
        if !scene_progress::unlock_point(cx.world, cx.player, scene, PointId(point)) {
            return Err(ExecError::Refused(Retcode::FAIL));
        }
    }
    Ok(())
}

pub(super) fn lock_point(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    let params = ExecParams::of(exec);
    let scene = SceneId(params.u32(0)?);
    let points: Vec<PointId> = params.list(1, &[','])?.into_iter().map(PointId).collect();

    if !scene_progress::lock_points(cx.world, cx.player, scene, &points) {
        return Err(ExecError::Refused(Retcode::FAIL));
    }
    Ok(())
}

/// Official `changeMapAreaInfo`: `params[0]` a map area row, `params[1]` any non-zero opens it.
pub(super) fn change_map_area_state(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    let params = ExecParams::of(exec);
    let area = params.u32(0)?;
    let open = params.u32(1)? != 0;

    if !scene_progress::change_map_area(cx.world, cx.player, area, open) {
        return Err(ExecError::Refused(Retcode::FAIL));
    }
    Ok(())
}

pub(super) fn hide_scene_point(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    point_visibility(cx, exec, PointVisibility::Hidden)
}

pub(super) fn unhide_scene_point(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    point_visibility(cx, exec, PointVisibility::Shown)
}

/// Official `hidePoint` and `unhidePoint`: `params[1]` a `,` list, one notify for all of it.
fn point_visibility(
    cx: &mut ExecCx,
    exec: &QuestExec,
    visibility: PointVisibility,
) -> Result<(), ExecError> {
    let params = ExecParams::of(exec);
    let scene = SceneId(params.u32(0)?);
    let points: Vec<PointId> = params.list(1, &[','])?.into_iter().map(PointId).collect();

    scene_progress::set_points_hidden(cx.world, cx.player, scene, &points, visibility);
    Ok(())
}

/// Official `changeElemType` on the current avatar; `params[0]` is the element's code.
pub(super) fn change_avatar_elemet(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    let code = ExecParams::of(exec).i32(0)?;
    let element = u32::try_from(code)
        .ok()
        .and_then(ElementType::from_code)
        .ok_or(ExecError::Refused(Retcode::FAIL))?;

    let plan = avatar::check_change_element_to(cx.world, cx.player, element)
        .map_err(|retcode| ExecError::Refused(Retcode(retcode.0)))?;
    request(cx.world, ChangeAvatarElement { uid: cx.uid, plan });
    Ok(())
}

/// Official `unlockArea` over the list tries every area.
pub(super) fn unlock_area(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    let params = ExecParams::of(exec);
    let scene = SceneId(params.u32(0)?);

    for area in params.list(1, &[','])? {
        scene_progress::unlock_area(cx.world, cx.player, scene, area);
    }
    Ok(())
}

pub(super) fn set_open_state(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    let params = ExecParams::of(exec);
    let id = OpenStateId(params.u32(0)?);
    let value = u32::from(params.flag(1)?);

    open_state::set(cx.world, cx.player, id, value);
    Ok(())
}

pub(super) fn set_is_flyable(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    set_flag(cx, exec, PlayerProp::IsFlyable)?;
    Ok(())
}

pub(super) fn set_is_transferable(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    set_flag(cx, exec, PlayerProp::IsTransferable)?;
    Ok(())
}

pub(super) fn set_is_weather_locked(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    let lock = lock_of(set_flag(cx, exec, PlayerProp::IsWeatherLocked)?);

    request(cx.world, LockWeather { uid: cx.uid, lock });
    Ok(())
}

/// Official `setGameTimeRunnable`: the prop and the world clock lock together.
pub(super) fn set_is_game_time_locked(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    let lock = lock_of(set_flag(cx, exec, PlayerProp::IsGameTimeLocked)?);

    request(cx.world, LockGameTime { uid: cx.uid, lock });
    Ok(())
}

fn set_flag(cx: &mut ExecCx, exec: &QuestExec, prop: PlayerProp) -> Result<bool, ExecError> {
    let flag = ExecParams::of(exec).flag(0)?;

    set_prop(cx.world, cx.player, prop, i64::from(flag));
    Ok(flag)
}

fn lock_of(locked: bool) -> QuestLock {
    if locked {
        QuestLock::Locked
    } else {
        QuestLock::Free
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use open_shen_player_core::avatar::AvatarDepots;
    use open_shen_player_core::basic::props::prop;

    use super::*;
    use open_shen_proto::game::ScenePointUnlockNotify;

    use crate::testing::{
        COMMON_DEPOT, Harness, MAIN, MAP_AREA, QUEST, SCENE_POINT, TRAVELER, UID, of, run_exec,
    };

    #[test]
    fn change_avatar_elemet_needs_an_element_and_a_current_avatar() {
        let mut harness = Harness::new();

        let no_avatar = run_exec(&mut harness, QUEST, MAIN, change_avatar_elemet, &["7"]);
        let bad = run_exec(&mut harness, QUEST, MAIN, change_avatar_elemet, &["wind"]);
        let unknown = run_exec(&mut harness, QUEST, MAIN, change_avatar_elemet, &["99"]);

        assert!(matches!(no_avatar, Err(ExecError::Refused(Retcode::FAIL))));
        assert!(matches!(bad, Err(ExecError::BadParam { index: 0, .. })));
        assert!(matches!(unknown, Err(ExecError::Refused(Retcode::FAIL))));
    }

    #[test]
    fn change_avatar_elemet_asks_the_world_to_swap_the_current_avatar_s_depot() {
        let mut harness = Harness::new();
        let avatar = harness
            .world
            .spawn((
                Avatar {
                    avatar_id: TRAVELER,
                },
                AvatarDepots {
                    current: COMMON_DEPOT,
                    depots: BTreeMap::new(),
                },
            ))
            .id();
        let team = ActiveTeam {
            avatars: vec![avatar],
            current: avatar,
        };
        harness.world.entity_mut(harness.player).insert(team);

        let wind = ElementType::Wind.code().to_string();
        run_exec(&mut harness, QUEST, MAIN, change_avatar_elemet, &[&wind]).unwrap();
        let fire = ElementType::Fire.code().to_string();
        let refused = run_exec(&mut harness, QUEST, MAIN, change_avatar_elemet, &[&fire]);

        let plan =
            avatar::check_change_element_to(&harness.world, harness.player, ElementType::Wind);
        let change = ChangeAvatarElement {
            uid: UID,
            plan: plan.unwrap(),
        };
        assert_eq!(harness.intents(), [format!("{change:?}")]);
        assert!(matches!(refused, Err(ExecError::Refused(Retcode::FAIL))));
        let depots = harness.world.get::<AvatarDepots>(avatar).unwrap();
        assert_eq!(depots.current, COMMON_DEPOT);
    }

    #[test]
    fn lock_point_locks_each_listed_point_and_stops_at_one_without_a_config() {
        let mut harness = Harness::new();
        let (scene, point) = (SceneId(3), SCENE_POINT);
        scene_progress::unlock_point(&mut harness.world, harness.player, scene, point);

        let listed = format!("{},404", point.0);
        let stopped = run_exec(&mut harness, QUEST, MAIN, lock_point, &["3", &listed]);
        let missing = run_exec(&mut harness, QUEST, MAIN, lock_point, &["3"]);

        assert!(matches!(stopped, Err(ExecError::Refused(Retcode::FAIL))));
        assert!(!scene_progress::is_point_unlocked(
            &harness.world,
            harness.player,
            scene,
            point
        ));
        assert!(matches!(missing, Err(ExecError::MissingParam { index: 1 })));
    }

    #[test]
    fn change_map_area_state_opens_on_any_non_zero_state_and_needs_a_row() {
        let mut harness = Harness::new();
        let area = MAP_AREA.to_string();

        run_exec(
            &mut harness,
            QUEST,
            MAIN,
            change_map_area_state,
            &[&area, "2"],
        )
        .unwrap();
        let open = scene_progress::map_areas(
            &harness.data().scene().map_areas,
            harness.world.get(harness.player),
        );
        let unknown = run_exec(
            &mut harness,
            QUEST,
            MAIN,
            change_map_area_state,
            &["404", "1"],
        );
        let short = run_exec(&mut harness, QUEST, MAIN, change_map_area_state, &[&area]);

        assert!(
            open.iter()
                .any(|info| info.map_area_id == MAP_AREA && info.is_open)
        );
        assert!(matches!(unknown, Err(ExecError::Refused(Retcode::FAIL))));
        assert!(matches!(short, Err(ExecError::MissingParam { index: 1 })));
    }

    #[test]
    fn hide_and_unhide_scene_point_move_each_listed_point_with_one_notify() {
        let mut harness = Harness::new();
        let listed = format!("{},404", SCENE_POINT.0);

        run_exec(
            &mut harness,
            QUEST,
            MAIN,
            unhide_scene_point,
            &["3", &listed],
        )
        .unwrap();
        let unhidden: Vec<ScenePointUnlockNotify> = of(&harness.sent());
        run_exec(&mut harness, QUEST, MAIN, hide_scene_point, &["3", "404"]).unwrap();
        let hidden: Vec<ScenePointUnlockNotify> = of(&harness.sent());
        let missing = run_exec(&mut harness, QUEST, MAIN, hide_scene_point, &["3"]);

        assert_eq!(unhidden.len(), 1);
        assert_eq!(unhidden[0].unhide_point_list, [SCENE_POINT.0, 404]);
        assert_eq!(hidden.len(), 1);
        assert_eq!(hidden[0].hide_point_list, [404]);
        assert!(matches!(missing, Err(ExecError::MissingParam { index: 1 })));
    }

    #[test]
    fn set_is_game_time_locked_sets_the_prop_and_locks_the_world_clock() {
        let mut harness = Harness::new();

        run_exec(&mut harness, QUEST, MAIN, set_is_game_time_locked, &["1"]).unwrap();
        let empty = run_exec(&mut harness, QUEST, MAIN, set_is_game_time_locked, &[]);

        let locked = prop(&harness.world, harness.player, PlayerProp::IsGameTimeLocked);
        assert_eq!(locked, 1);
        let lock = LockGameTime {
            uid: UID,
            lock: QuestLock::Locked,
        };
        assert_eq!(harness.intents(), [format!("{lock:?}")]);
        assert!(matches!(empty, Err(ExecError::MissingParam { index: 0 })));
    }
}
