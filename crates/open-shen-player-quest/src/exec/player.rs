//! Execs on the player's own state: scene points and areas, open states, props and elements.

use open_shen_ecs::prelude::*;
use open_shen_player_core::avatar::{self, CostumeId};
use open_shen_player_core::basic::open_state::{self, OpenStateId};
use open_shen_player_core::basic::props::PlayerProp;
use open_shen_player_core::basic::set_prop;
use open_shen_player_core::basic::time::{GameTimeLock, set_game_time_locked};
use open_shen_player_core::scene_progress::{self, ForceState, PointVisibility};
use open_shen_resources::QuestExec;
use open_shen_types::{AvatarId, ElementType, PointId, Retcode, SceneId};

use super::{ExecCx, ExecError, ExecParams};
use crate::intent::{
    ChangeAvatarElement, CondActive, LockGameTime, LockWeather, QuestLock, SetActivityCondState,
    SetAranaraCollection,
};
use crate::tables;

/// Unlocks over the list: the first point that cannot unlock ends it.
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

/// `params[0]` a map area row, `params[1]` any non-zero opens it.
pub(super) fn change_map_area_state(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    let params = ExecParams::of(exec);
    let area = params.u32(0)?;
    let open = params.u32(1)? != 0;

    if !scene_progress::change_map_area(cx.world, cx.player, area, open) {
        return Err(ExecError::Refused(Retcode::FAIL));
    }

    Ok(())
}

/// Recovered: `"158,1;159,0"`, each pair a `CHANGE_MAP_AREA_STATE`.
///
/// An area with no row is refused after the others changed.
pub(super) fn batch_change_map_area(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    let params = ExecParams::of(exec);
    let states = params.list_of_lists(0, ';')?;
    if states.iter().any(|state| state.len() != 2) {
        return Err(params.bad(0, "an area and its state per pair"));
    }

    let mut refused = false;
    for state in states {
        refused |= !scene_progress::change_map_area(cx.world, cx.player, state[0], state[1] != 0);
    }

    if refused {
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

/// `params[1]` a `,` list, one notify for all of it.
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

/// Changes the element of the current avatar.
///
/// `params[0]` is the element's code.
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

/// `["10000005", "200501"]`: the avatar and the outfit the quest puts on it.
pub(super) fn change_avatar_costume(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    let params = ExecParams::of(exec);
    let (avatar_id, costume) = (AvatarId(params.u32(0)?), CostumeId(params.u32(1)?));

    avatar::wear_by_quest(cx.world, cx.player, avatar_id, costume)
        .map_err(|retcode| ExecError::Refused(Retcode(retcode.0)))
}

pub(super) fn lock_force(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    set_forces(cx, exec, ForceState::Locked)
}

pub(super) fn unlock_force(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    set_forces(cx, exec, ForceState::Unlocked)
}

/// `params[1]` a `,` list, never refused past the params.
fn set_forces(cx: &mut ExecCx, exec: &QuestExec, state: ForceState) -> Result<(), ExecError> {
    let params = ExecParams::of(exec);
    let scene = SceneId(params.u32(0)?);
    let forces = params.list(1, &[','])?;

    scene_progress::set_forces(cx.world, cx.player, scene, &forces, state);

    Ok(())
}

pub(super) fn lock_player_world_scene(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    let scene = SceneId(ExecParams::of(exec).u32(0)?);
    if !scene_progress::lock_scene(cx.world, cx.player, scene) {
        return Err(ExecError::Refused(Retcode::FAIL));
    }

    Ok(())
}

pub(super) fn unlock_player_world_scene(
    cx: &mut ExecCx,
    exec: &QuestExec,
) -> Result<(), ExecError> {
    let scene = SceneId(ExecParams::of(exec).u32(0)?);
    if !scene_progress::unlock_scene(cx.world, cx.player, scene) {
        return Err(ExecError::Refused(Retcode::FAIL));
    }

    Ok(())
}

/// `params[0]` indexes the current avatar's `candSkillDepotIds`.
pub(super) fn change_skill_depot(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    let index = ExecParams::of(exec).u32(0)?;
    let element =
        candidate_element(cx.world, cx.player, index).ok_or(ExecError::Refused(Retcode::FAIL))?;

    let plan = avatar::check_change_element_to(cx.world, cx.player, element)
        .map_err(|retcode| ExecError::Refused(Retcode(retcode.0)))?;
    request(cx.world, ChangeAvatarElement { uid: cx.uid, plan });

    Ok(())
}

/// The energy element of the current avatar's candidate depot at `index`.
fn candidate_element(world: &World, player: Entity, index: u32) -> Option<ElementType> {
    let current = world.get::<ActiveTeam>(player)?.current;
    let avatar_id = world.get::<Avatar>(current)?.avatar_id;
    let data = tables(world);
    let avatars = data.avatar();

    let row = avatars.avatars.get(avatar_id)?;
    let depot = *row.cand_skill_depot_ids.get(usize::try_from(index).ok()?)?;
    let energy = avatars.skill_depots.get(depot)?.energy_skill;

    Some(avatars.skills.get(energy)?.cost_elem_type)
}

/// Unlocking over the list tries every area.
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

/// Recovered: `SET_OPEN_STATE` with any value, as 6001 takes 2.
pub(super) fn set_open_state_v2(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    let params = ExecParams::of(exec);
    let id = OpenStateId(params.u32(0)?);
    let value = params.u32(1)?;

    open_state::set(cx.world, cx.player, id, value);

    Ok(())
}

/// Recovered: `"6310,6309"` open states and `"1,0"` values, each pair a `SET_OPEN_STATE_V2`.
pub(super) fn batch_set_open_state(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    let params = ExecParams::of(exec);
    let ids = params.list(0, &[','])?;
    let values = params.list(1, &[','])?;
    if ids.len() != values.len() {
        return Err(params.bad(1, "one value per open state"));
    }

    for (id, value) in ids.into_iter().zip(values) {
        open_state::set(cx.world, cx.player, OpenStateId(id), value);
    }

    Ok(())
}

/// Recovered: a map layer or a `;` list, then 1 to unlock or 0 to relock.
pub(super) fn set_map_layer_unlock_state(
    cx: &mut ExecCx,
    exec: &QuestExec,
) -> Result<(), ExecError> {
    let params = ExecParams::of(exec);
    let layers = params.list(0, &[';'])?;
    let unlocked = params.flag(1)?;

    scene_progress::set_map_layers(cx.world, cx.player, &layers, unlocked)
        .map_err(|_| ExecError::Refused(Retcode::FAIL))?;

    Ok(())
}

/// Assumed: opens map layer group `params[0]` as the client's `UnlockMapLayerGroupReq` would.
pub(super) fn show_map_layer_group(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    let group = ExecParams::of(exec).u32(0)?;
    scene_progress::unlock_map_layer_group(cx.world, cx.player, group)
        .map_err(|retcode| ExecError::Refused(Retcode(retcode.0)))?;

    Ok(())
}

pub(super) fn set_is_flyable(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    set_flag(cx, exec, PlayerProp::IsFlyable)?;
    Ok(())
}

/// Assumed: `SET_IS_FLYABLE` on `IS_DIVEABLE`.
pub(super) fn set_is_diveable(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    set_flag(cx, exec, PlayerProp::IsDiveable)?;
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

/// The prop, combined with the client's lock, and the world clock.
pub(super) fn set_is_game_time_locked(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    let locked = ExecParams::of(exec).flag(0)?;
    let prop_lock = if locked {
        GameTimeLock::Locked
    } else {
        GameTimeLock::Free
    };

    set_game_time_locked(cx.world, cx.player, prop_lock);
    request(
        cx.world,
        LockGameTime { uid: cx.uid, lock: lock_of(locked) },
    );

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

/// Type, id and state, all three or the exec fails.
pub(super) fn modify_aranara_collection_state(
    cx: &mut ExecCx,
    exec: &QuestExec,
) -> Result<(), ExecError> {
    let params = ExecParams::of(exec);
    let set = SetAranaraCollection {
        uid: cx.uid,
        collection_type: params.u32(0)?,
        id: params.u32(1)?,
        state: params.u32(2)?,
    };
    request(cx.world, set);

    Ok(())
}

pub(super) fn active_activity_cond_state(
    cx: &mut ExecCx,
    exec: &QuestExec,
) -> Result<(), ExecError> {
    set_activity_cond_state(cx, exec, CondActive::Active)
}

pub(super) fn inactive_activity_cond_state(
    cx: &mut ExecCx,
    exec: &QuestExec,
) -> Result<(), ExecError> {
    set_activity_cond_state(cx, exec, CondActive::Inactive)
}

/// The activity, then its cond, both or the exec fails.
fn set_activity_cond_state(
    cx: &mut ExecCx,
    exec: &QuestExec,
    state: CondActive,
) -> Result<(), ExecError> {
    let params = ExecParams::of(exec);
    let set = SetActivityCondState {
        uid: cx.uid,
        activity_id: params.u32(0)?,
        cond_id: params.u32(1)?,
        state,
    };
    request(cx.world, set);

    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use open_shen_player_core::avatar::AvatarDepots;
    use open_shen_player_core::basic::open_state::OpenStates;
    use open_shen_player_core::basic::props::prop;
    use open_shen_resources::QuestExecType;

    use super::*;
    use open_shen_proto::game::{OpenStateChangeNotify, ScenePointUnlockNotify};

    use crate::testing::{
        COMMON_DEPOT, Harness, MAIN, MAP_AREA, MAP_LAYER, MAP_LAYER_GROUP, QUEST, SCENE_POINT,
        SUB_MAP_LAYER, TRAVELER, UID, of, run_exec,
    };

    fn scene_3_layers(harness: &Harness) -> Option<Vec<u32>> {
        let scenes = scene_progress::map_layer_scenes(&harness.world, harness.player);
        scenes
            .get(&SceneId(3))
            .map(|layers| layers.iter().copied().collect())
    }

    #[test]
    fn set_map_layer_unlock_state_unlocks_a_list_and_relocks_one() {
        let mut harness = Harness::new();
        let run = set_map_layer_unlock_state;
        let list = format!("{MAP_LAYER};{SUB_MAP_LAYER}");
        let relock = MAP_LAYER.to_string();

        run_exec(&mut harness, QUEST, MAIN, run, &[&list, "1"]).unwrap();
        let unlocked = scene_3_layers(&harness);
        run_exec(&mut harness, QUEST, MAIN, run, &[&relock, "0"]).unwrap();

        assert_eq!(unlocked, Some(vec![MAP_LAYER, SUB_MAP_LAYER]));
        assert_eq!(scene_3_layers(&harness), Some(vec![SUB_MAP_LAYER]));
    }

    #[test]
    fn show_map_layer_group_opens_a_known_group() {
        let mut harness = Harness::new();

        let unknown = run_exec(&mut harness, QUEST, MAIN, show_map_layer_group, &["999"]);
        let group = MAP_LAYER_GROUP.to_string();
        run_exec(&mut harness, QUEST, MAIN, show_map_layer_group, &[&group]).unwrap();

        let scenes = scene_progress::map_layer_group_scenes(&harness.world, harness.player);
        let shown: Vec<u32> = scenes.into_values().flatten().collect();
        assert!(matches!(unknown, Err(ExecError::Refused(Retcode::FAIL))));
        assert_eq!(shown, [MAP_LAYER_GROUP]);
    }

    #[test]
    fn set_map_layer_unlock_state_refuses_an_unplaced_layer_and_a_bad_flag() {
        let mut harness = Harness::new();
        let run = set_map_layer_unlock_state;
        let list = format!("{MAP_LAYER};999");
        let layer = MAP_LAYER.to_string();

        let unplaced = run_exec(&mut harness, QUEST, MAIN, run, &[&list, "1"]);
        let bad = run_exec(&mut harness, QUEST, MAIN, run, &[&layer, "2"]);
        let missing = run_exec(&mut harness, QUEST, MAIN, run, &[&layer]);

        assert!(matches!(unplaced, Err(ExecError::Refused(Retcode::FAIL))));
        assert!(matches!(bad, Err(ExecError::BadParam { index: 1, .. })));
        assert!(matches!(missing, Err(ExecError::MissingParam { index: 1 })));
        assert_eq!(scene_3_layers(&harness), Some(Vec::new()));
    }

    #[test]
    fn modify_aranara_collection_state_asks_for_type_id_and_state() {
        let mut harness = Harness::new();
        let run = modify_aranara_collection_state;

        run_exec(&mut harness, QUEST, MAIN, run, &["1", "2", "3"]).unwrap();
        let short = run_exec(&mut harness, QUEST, MAIN, run, &["2", "3"]);
        let bad = run_exec(&mut harness, QUEST, MAIN, run, &["1", "x", "3"]);

        let set = SetAranaraCollection { uid: UID, collection_type: 1, id: 2, state: 3 };
        assert_eq!(harness.intents(), [format!("{set:?}")]);
        assert!(matches!(short, Err(ExecError::MissingParam { index: 2 })));
        assert!(matches!(bad, Err(ExecError::BadParam { index: 1, .. })));
    }

    #[test]
    fn activity_cond_state_execs_ask_for_the_activity_and_its_cond() {
        let mut harness = Harness::new();
        let (active, inactive) = (active_activity_cond_state, inactive_activity_cond_state);

        run_exec(&mut harness, QUEST, MAIN, active, &["2005", "2005005"]).unwrap();
        run_exec(&mut harness, QUEST, MAIN, inactive, &["2005", "2005006"]).unwrap();
        let short = run_exec(&mut harness, QUEST, MAIN, active, &["2005"]);
        let bad = run_exec(&mut harness, QUEST, MAIN, inactive, &["x", "2005006"]);

        let set =
            |cond_id, state| SetActivityCondState { uid: UID, activity_id: 2005, cond_id, state };
        let wanted = [
            format!("{:?}", set(2005005, CondActive::Active)),
            format!("{:?}", set(2005006, CondActive::Inactive)),
        ];
        assert_eq!(harness.intents(), wanted);
        assert!(matches!(short, Err(ExecError::MissingParam { index: 1 })));
        assert!(matches!(bad, Err(ExecError::BadParam { index: 0, .. })));
    }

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
    fn change_avatar_costume_needs_an_avatar_the_player_has_and_a_costume_id() {
        let mut harness = Harness::new();
        let change = change_avatar_costume;

        let absent = run_exec(&mut harness, QUEST, MAIN, change, &["10000005", "200501"]);
        let short = run_exec(&mut harness, QUEST, MAIN, change, &["10000005"]);

        assert!(matches!(
            absent,
            Err(ExecError::Refused(Retcode::AVATAR_ID_ERROR))
        ));
        assert!(matches!(short, Err(ExecError::MissingParam { index: 1 })));
    }

    #[test]
    fn change_avatar_elemet_asks_the_world_to_swap_the_current_avatar_s_depot() {
        let mut harness = Harness::new();
        let avatar = harness
            .world
            .spawn((
                Avatar { avatar_id: TRAVELER },
                AvatarDepots { current: COMMON_DEPOT, depots: BTreeMap::new() },
            ))
            .id();
        let team = ActiveTeam { avatars: vec![avatar], current: avatar };
        harness.world.entity_mut(harness.player).insert(team);

        let wind = ElementType::Wind.code().to_string();
        run_exec(&mut harness, QUEST, MAIN, change_avatar_elemet, &[&wind]).unwrap();
        let fire = ElementType::Fire.code().to_string();
        let refused = run_exec(&mut harness, QUEST, MAIN, change_avatar_elemet, &[&fire]);

        let plan =
            avatar::check_change_element_to(&harness.world, harness.player, ElementType::Wind);
        let change = ChangeAvatarElement { uid: UID, plan: plan.unwrap() };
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
    fn batch_change_map_area_sets_every_pair_even_past_an_unknown_area() {
        let mut harness = Harness::new();
        let mut batch =
            |params: &[&str]| run_exec(&mut harness, QUEST, MAIN, batch_change_map_area, params);

        let refused = batch(&[&format!("404,1;{MAP_AREA},1")]);
        let uneven = batch(&[&format!("{MAP_AREA},0;{MAP_AREA}")]);

        let areas = scene_progress::map_areas(
            &harness.data().scene().map_areas,
            harness.world.get(harness.player),
        );
        let open = areas.iter().find(|info| info.map_area_id == MAP_AREA);
        assert!(matches!(refused, Err(ExecError::Refused(Retcode::FAIL))));
        assert!(matches!(uneven, Err(ExecError::BadParam { index: 0, .. })));
        assert!(open.is_some_and(|info| info.is_open));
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

    fn forces(harness: &Harness) -> Vec<u32> {
        scene_progress::scene_points(&harness.world, harness.player, SceneId(3))
            .map(|points| points.forces.iter().copied().collect())
            .unwrap_or_default()
    }

    #[test]
    fn lock_and_unlock_force_move_each_listed_force() {
        let mut harness = Harness::new();

        run_exec(&mut harness, QUEST, MAIN, unlock_force, &["3", "1,2"]).unwrap();
        let unlocked = forces(&harness);
        run_exec(&mut harness, QUEST, MAIN, lock_force, &["3", "2,7"]).unwrap();
        let missing = run_exec(&mut harness, QUEST, MAIN, lock_force, &["3"]);

        assert_eq!(unlocked, [1, 2]);
        assert_eq!(forces(&harness), [1]);
        assert!(matches!(missing, Err(ExecError::MissingParam { index: 1 })));
    }

    #[test]
    fn the_player_world_scene_execs_refuse_what_cannot_lock() {
        let mut harness = Harness::new();

        run_exec(&mut harness, QUEST, MAIN, unlock_player_world_scene, &["3"]).unwrap();
        let main = run_exec(&mut harness, QUEST, MAIN, lock_player_world_scene, &["3"]);
        let room = run_exec(
            &mut harness,
            QUEST,
            MAIN,
            unlock_player_world_scene,
            &["1080"],
        );
        let missing = run_exec(&mut harness, QUEST, MAIN, lock_player_world_scene, &[]);

        let points = scene_progress::scene_points(&harness.world, harness.player, SceneId(3));
        assert!(points.is_some_and(|points| points.unlocked));
        assert!(matches!(main, Err(ExecError::Refused(Retcode::FAIL))));
        assert!(matches!(room, Err(ExecError::Refused(Retcode::FAIL))));
        assert!(matches!(missing, Err(ExecError::MissingParam { index: 0 })));
    }

    #[test]
    fn change_skill_depot_picks_the_candidate_at_the_index() {
        let mut harness = Harness::new();
        let avatar = harness
            .world
            .spawn((
                Avatar { avatar_id: TRAVELER },
                AvatarDepots { current: COMMON_DEPOT, depots: BTreeMap::new() },
            ))
            .id();
        let team = ActiveTeam { avatars: vec![avatar], current: avatar };
        harness.world.entity_mut(harness.player).insert(team);

        run_exec(&mut harness, QUEST, MAIN, change_skill_depot, &["1"]).unwrap();
        let past = run_exec(&mut harness, QUEST, MAIN, change_skill_depot, &["2"]);
        let missing = run_exec(&mut harness, QUEST, MAIN, change_skill_depot, &[]);

        let plan =
            avatar::check_change_element_to(&harness.world, harness.player, ElementType::Wind);
        let change = ChangeAvatarElement { uid: UID, plan: plan.unwrap() };
        assert_eq!(harness.intents(), [format!("{change:?}")]);
        assert!(matches!(past, Err(ExecError::Refused(Retcode::FAIL))));
        assert!(matches!(missing, Err(ExecError::MissingParam { index: 0 })));
    }

    #[test]
    fn set_is_game_time_locked_sets_the_prop_and_locks_the_world_clock() {
        let mut harness = Harness::new();

        run_exec(&mut harness, QUEST, MAIN, set_is_game_time_locked, &["1"]).unwrap();
        let empty = run_exec(&mut harness, QUEST, MAIN, set_is_game_time_locked, &[]);

        let locked = prop(&harness.world, harness.player, PlayerProp::IsGameTimeLocked);
        assert_eq!(locked, 1);
        let lock = LockGameTime { uid: UID, lock: QuestLock::Locked };
        assert_eq!(harness.intents(), [format!("{lock:?}")]);
        assert!(matches!(empty, Err(ExecError::MissingParam { index: 0 })));
    }

    #[test]
    fn set_is_diveable_sets_the_dive_prop() {
        let mut harness = Harness::new();

        run_exec(&mut harness, QUEST, MAIN, set_is_diveable, &["0"]).unwrap();
        let bad = run_exec(&mut harness, QUEST, MAIN, set_is_diveable, &["2"]);

        let diveable = prop(&harness.world, harness.player, PlayerProp::IsDiveable);
        assert_eq!(diveable, 0);
        assert!(matches!(bad, Err(ExecError::BadParam { index: 0, .. })));
    }

    #[test]
    fn the_v2_game_time_lock_is_the_3_4_lock() {
        let mut harness = Harness::new();
        let v2 = super::super::exec_handler(QuestExecType::SetIsGameTimeLockedV2).unwrap();

        run_exec(&mut harness, QUEST, MAIN, v2.run, &["1"]).unwrap();

        let locked = prop(&harness.world, harness.player, PlayerProp::IsGameTimeLocked);
        assert_eq!(locked, 1);
        let lock = LockGameTime { uid: UID, lock: QuestLock::Locked };
        assert_eq!(harness.intents(), [format!("{lock:?}")]);
    }

    fn open_state(harness: &Harness, id: u32) -> u32 {
        let states = harness.world.get::<OpenStates>(harness.player).unwrap();
        states.get(OpenStateId(id))
    }

    fn changed_states(harness: &mut Harness) -> Vec<BTreeMap<u32, u32>> {
        let notifies: Vec<OpenStateChangeNotify> = of(&harness.sent());
        notifies
            .into_iter()
            .map(|notify| notify.open_state_map.into_iter().collect())
            .collect()
    }

    #[test]
    fn set_open_state_v2_sets_any_value_with_a_change_notify() {
        let mut harness = Harness::new();
        harness.sent();

        run_exec(&mut harness, QUEST, MAIN, set_open_state_v2, &["6001", "2"]).unwrap();
        let after_two = open_state(&harness, 6001);
        let notified = changed_states(&mut harness);
        run_exec(&mut harness, QUEST, MAIN, set_open_state_v2, &["6001", "0"]).unwrap();
        let short = run_exec(&mut harness, QUEST, MAIN, set_open_state_v2, &["6001"]);
        let bad = run_exec(
            &mut harness,
            QUEST,
            MAIN,
            set_open_state_v2,
            &["6001", "-1"],
        );

        assert_eq!((after_two, open_state(&harness, 6001)), (2, 0));
        assert_eq!(notified, [BTreeMap::from([(6001, 2)])]);
        assert!(matches!(short, Err(ExecError::MissingParam { index: 1 })));
        assert!(matches!(bad, Err(ExecError::BadParam { index: 1, .. })));
    }

    #[test]
    fn batch_set_open_state_sets_each_pair_in_order_with_a_notify_each() {
        let mut harness = Harness::new();
        harness.sent();

        let params = ["6310,6309,6303", "1,2,1"];
        run_exec(&mut harness, QUEST, MAIN, batch_set_open_state, &params).unwrap();

        let held = [6310, 6309, 6303].map(|id| open_state(&harness, id));
        assert_eq!(held, [1, 2, 1]);
        let wanted = [(6310, 1), (6309, 2), (6303, 1)].map(|pair| BTreeMap::from([pair]));
        assert_eq!(changed_states(&mut harness), wanted);
    }

    #[test]
    fn batch_set_open_state_writes_nothing_on_an_uneven_or_bad_list() {
        let mut harness = Harness::new();
        let mut batch =
            |params: &[&str]| run_exec(&mut harness, QUEST, MAIN, batch_set_open_state, params);

        let uneven = batch(&["6001,6002", "1"]);
        let bad_state = batch(&["6001,x", "1,1"]);
        let bad_value = batch(&["6001,6002", "1,-1"]);

        assert!(matches!(uneven, Err(ExecError::BadParam { index: 1, .. })));
        assert!(matches!(
            bad_state,
            Err(ExecError::BadParam { index: 0, .. })
        ));
        assert!(matches!(
            bad_value,
            Err(ExecError::BadParam { index: 1, .. })
        ));
        assert_eq!(
            (open_state(&harness, 6001), open_state(&harness, 6002)),
            (0, 0)
        );
    }
}
