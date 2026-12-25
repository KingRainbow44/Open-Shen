//! Execs on the world: group suites and Lua events, scene and level tags, weather, game time.

pub(super) mod deferred;
pub(super) mod scene;
pub(super) mod vehicle;

use open_shen_ecs::prelude::*;
use open_shen_resources::QuestExec;
use open_shen_types::{GroupId, Retcode, SceneId, SceneType, Uid};
use tracing::debug;

use super::{ExecCx, ExecError, ExecParams};
use crate::intent::{
    AreaState, ChangeLevelTag, CreatePatternGroup, FillCurAvatarEnergy, FlowGroupLoad, GroupUnload,
    InitSuite, NotifyGroupLua, QuestLuaEvent, RefreshGroupMonster, RefreshGroupSuite,
    RefreshWorldQuestFlowSuite, RegisterDynamicGroup, ReloadTerrain, RemovePatternGroup,
    ReviveTeam, SetClimateArea, SetGameTime, SetSceneTag, SetWeatherArea, TagOp, TeamRefill,
    UnregisterDynamicGroup,
};
use crate::reads::WorldReads;
use crate::state::{QuestBook, QuestState};
use crate::tables;

/// Where the pattern execs place and find their groups.
const MAIN_WORLD_SCENE: SceneId = SceneId(3);

/// Refreshes the group suites in `params[1]`, written `group,suite;group,suite`.
///
/// An odd trailing group is dropped.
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

/// `params[0]` is the group alone.
///
/// The world looks for it in the player's current scene.
pub(super) fn refresh_group_monster(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    let group_id = GroupId(ExecParams::of(exec).u32(0)?);
    request(cx.world, RefreshGroupMonster { uid: cx.uid, group_id });

    Ok(())
}

/// `params[0]` the pattern, `params[1]` a dummy point of the big world, `params[2]` a revise level.
pub(super) fn create_pattern_group(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    let params = ExecParams::of(exec);
    let pattern_id = params.u32(0)?;
    let point = params.raw(1)?;
    let dummy_point = WorldReads::of(cx.world).dummy_point;
    let Some(pos) = dummy_point(cx.world, MAIN_WORLD_SCENE, point) else {
        return Err(params.bad(1, "a dummy point of scene 3"));
    };

    let revise_level = if exec.params.len() > 2 {
        params.u32(2)?
    } else {
        0
    };

    let revise_level = (revise_level != 0).then_some(revise_level);

    let create = CreatePatternGroup {
        uid: cx.uid,
        scene_id: MAIN_WORLD_SCENE,
        pattern_id,
        parent_quest: cx.main,
        pos,
        revise_level,
    };

    request(cx.world, create);

    Ok(())
}

/// `params[0]` the pattern whose group the exec's parent quest owns.
pub(super) fn remove_pattern_group(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    let pattern_id = ExecParams::of(exec).u32(0)?;
    let remove = RemovePatternGroup {
        uid: cx.uid,
        scene_id: MAIN_WORLD_SCENE,
        pattern_id,
        parent_quest: cx.main,
    };
    request(cx.world, remove);

    Ok(())
}

/// `params[0]` scenes and `params[1]` groups, paired.
///
/// A dungeon or non-player scene ends the list.
pub(super) fn register_dynamic_group(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    let params = ExecParams::of(exec);
    let scenes = params.trimmed_list(0, &[','])?;
    let groups = params.trimmed_list(1, &[','])?;
    if scenes.len() != groups.len() {
        return Err(params.bad(1, "one group per scene"));
    }

    let revise_level = match exec.params.len() {
        3 => params.u32(2)?,
        _ => 0,
    };

    let data = tables(cx.world);
    for (scene, group) in scenes.into_iter().zip(groups) {
        let scene_id = SceneId(scene);
        let Some(row) = data.scene().scenes.get(scene_id) else {
            debug!(
                "quest {}: dynamic group {group} names no scene {scene}",
                cx.quest
            );
            continue;
        };

        if !is_player_scene(row.scene_type) {
            return Err(ExecError::Refused(Retcode::FAIL));
        }

        let register = RegisterDynamicGroup {
            uid: cx.uid,
            scene_id,
            group_id: GroupId(group),
            revise_level,
            suite: InitSuite::Refresh,
        };

        request(cx.world, register);
    }

    Ok(())
}

/// `params[0]` groups in the scene of the first, `params[1]` an optional revise level.
pub(super) fn register_dynamic_group_only(
    cx: &mut ExecCx,
    exec: &QuestExec,
) -> Result<(), ExecError> {
    let params = ExecParams::of(exec);
    let groups = params.trimmed_list(0, &[','])?;
    let revise_level = match params.u32(1) {
        Err(ExecError::MissingParam { .. }) => 0,
        revise_level => revise_level?,
    };

    let scene_id = first_group_scene(cx.world, &groups)?;

    for group in groups {
        let register = RegisterDynamicGroup {
            uid: cx.uid,
            scene_id,
            group_id: GroupId(group),
            revise_level,
            suite: InitSuite::Keep,
        };
        request(cx.world, register);
    }

    Ok(())
}

/// `params[0]` groups in the scene of the first.
///
/// `params[1]` other than 0 waits for range.
pub(super) fn unregister_dynamic_group(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    let params = ExecParams::of(exec);
    let groups = params.trimmed_list(0, &[','])?;
    let unload = match params.u32(1) {
        Ok(0) | Err(_) => GroupUnload::Now,
        Ok(_) => GroupUnload::WhenOutOfRange,
    };

    let scene_id = first_group_scene(cx.world, &groups)?;

    let unregister = UnregisterDynamicGroup {
        uid: cx.uid,
        scene_id,
        groups: groups.into_iter().map(GroupId).collect(),
        unload,
    };

    request(cx.world, unregister);

    Ok(())
}

/// `params[0]` is `group,suite;group,suite`, each group in its own scene, which must be a player's.
pub(super) fn refresh_world_quest_flow_group_suite(
    cx: &mut ExecCx,
    exec: &QuestExec,
) -> Result<(), ExecError> {
    let pairs = flow_pairs(ExecParams::of(exec))?;
    refresh_flow_pairs(cx, pairs, true, FlowGroupLoad::IfMissing)
}

/// The plain exec's list in `params[0]`, then `params[1]` is `is_force`.
pub(super) fn refresh_world_quest_flow_group_suite_builtin(
    cx: &mut ExecCx,
    exec: &QuestExec,
) -> Result<(), ExecError> {
    let params = ExecParams::of(exec);
    if exec.params.len() < 2 {
        return Err(ExecError::MissingParam { index: 1 });
    }

    let pairs = flow_pairs(params)?;
    let force = params.flag(1)?;

    refresh_flow_pairs(cx, pairs, force, FlowGroupLoad::ActiveOnly)
}

fn flow_pairs(params: ExecParams) -> Result<Vec<[u32; 2]>, ExecError> {
    let list = params.trimmed_list(0, &[',', ';'])?;
    let (pairs, _) = list.as_chunks::<2>();
    if pairs.is_empty() {
        return Err(params.bad(0, "group,suite pairs"));
    }

    Ok(pairs.to_vec())
}

fn refresh_flow_pairs(
    cx: &mut ExecCx,
    pairs: Vec<[u32; 2]>,
    force: bool,
    load: FlowGroupLoad,
) -> Result<(), ExecError> {
    let data = tables(cx.world);
    let group_scene = WorldReads::of(cx.world).group_scene;
    for [group, suite] in pairs {
        let group_id = GroupId(group);
        let player_scene = group_scene(cx.world, group_id).filter(|scene_id| {
            let row = data.scene().scenes.get(*scene_id);
            row.is_some_and(|row| is_player_scene(row.scene_type))
        });

        let Some(scene_id) = player_scene else {
            return Err(ExecError::Refused(Retcode::FAIL));
        };

        let refresh = RefreshWorldQuestFlowSuite {
            uid: cx.uid,
            scene_id,
            group_id,
            suite,
            force,
            load,
        };

        request(cx.world, refresh);
    }

    Ok(())
}

/// The event comes from the exec's own quest state: started, else finished or failed.
pub(super) fn notify_group_lua(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    let state = quest_state(cx);
    notify_group_lua_as(cx, exec, state)
}

/// The exec's own quest's state, `None` once the quest has left the book.
pub(super) fn quest_state(cx: &ExecCx) -> QuestState {
    cx.world
        .get::<QuestBook>(cx.player)
        .and_then(|book| book.quest(cx.quest))
        .map(|quest| quest.state)
        .unwrap_or_default()
}

/// `notify_group_lua` with the quest's state given, for a held exec that ran at a later entry.
pub(super) fn notify_group_lua_as(
    cx: &mut ExecCx,
    exec: &QuestExec,
    state: QuestState,
) -> Result<(), ExecError> {
    let params = ExecParams::of(exec);
    let scene_id = SceneId(params.u32(0)?);
    let groups = params.trimmed_list(1, &[','])?;

    let event = match state {
        QuestState::Unfinished => QuestLuaEvent::Started,
        QuestState::Finished => QuestLuaEvent::Finished,
        QuestState::Failed => QuestLuaEvent::Failed,
        QuestState::None | QuestState::Unstarted => return Err(ExecError::Refused(Retcode::FAIL)),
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

/// Recovered: `"2153,2289;2152,2191"`, the scene tags to add, then those to take away.
///
/// The param names no scene, so each tag's row does.
pub(super) fn change_scene_tag(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    let params = ExecParams::of(exec);
    let lists = params.list_of_lists(0, ';')?;
    let [added, removed] = lists.as_slice() else {
        return Err(params.bad(0, "the tags to add and the tags to remove"));
    };

    let data = tables(cx.world);
    let added = added.iter().map(|tag| (*tag, TagOp::Add));
    let removed = removed.iter().map(|tag| (*tag, TagOp::Del));

    for (tag, op) in added.chain(removed) {
        let Some(row) = data.scene().scene_tags.get(tag) else {
            debug!("scene tag {tag} has no row, skipped");
            continue;
        };
        request(
            cx.world,
            SetSceneTag { uid: cx.uid, scene_id: row.scene_id, tag, op },
        );
    }

    Ok(())
}

pub(super) fn change_scene_level_tag(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    // 601011 writes " 144".
    for level_tag in ExecParams::of(exec).trimmed_list(0, &[','])? {
        request(cx.world, ChangeLevelTag { uid: cx.uid, level_tag });
    }

    Ok(())
}

/// A weather row's `areaID`, then its state: any non-zero opens it.
pub(super) fn set_weather_gadget(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    let params = ExecParams::of(exec);
    let area_id = params.u32(0)?;
    let state = area_state(params.u32(1)?);

    let area = SetWeatherArea { uid: cx.uid, area_id, state };
    request(cx.world, area);

    Ok(())
}

pub(super) fn modify_weather_area(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    for (area_id, state) in weather_areas(exec)? {
        let area = SetWeatherArea { uid: cx.uid, area_id, state };
        request(cx.world, area);
    }
    Ok(())
}

/// `a;b` areas paired with `1;0` states, untrimmed.
///
/// The shorter list ends it.
pub(super) fn weather_areas(exec: &QuestExec) -> Result<Vec<(u32, AreaState)>, ExecError> {
    let params = ExecParams::of(exec);
    let areas = params.list(0, &[';'])?;
    let states = params.list(1, &[';'])?;
    let states = states.into_iter().map(area_state);

    Ok(areas.into_iter().zip(states).collect())
}

fn area_state(raw: u32) -> AreaState {
    match raw {
        0 => AreaState::Closed,
        _ => AreaState::Open,
    }
}

/// The scene, the climate area, then its json climate type, all three needed.
pub(super) fn modify_climate_area(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    let params = ExecParams::of(exec);
    let scene_id = SceneId(params.u32(0)?);
    let area_id = params.u32(1)?;
    let climate_type = params.u32(2)?;

    request(
        cx.world,
        SetClimateArea { uid: cx.uid, scene_id, area_id, climate_type },
    );

    Ok(())
}

pub(super) fn add_cur_avatar_energy(cx: &mut ExecCx, _: &QuestExec) -> Result<(), ExecError> {
    request(cx.world, FillCurAvatarEnergy { uid: cx.uid });
    Ok(())
}

/// Refills over the field avatars.
///
/// `params[0]` picks the refill.
pub(super) fn optional_revival_team(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    let refill = match ExecParams::of(exec).u32(0)? {
        1 => TeamRefill::Hp,
        2 => TeamRefill::Energy,
        3 => TeamRefill::HpAndEnergy,
        other => {
            debug!("quest {}: revival type {other} only revives", cx.quest.0);
            TeamRefill::Nothing
        }
    };

    request(cx.world, ReviveTeam { uid: cx.uid, refill });

    Ok(())
}

pub(super) fn set_game_time(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    request_game_time(cx.world, cx.uid, ExecParams::of(exec))
}

/// Hours in `params[0]`, the quest and talk execs alike.
///
/// A bad number is midnight.
pub(crate) fn request_game_time(
    world: &mut World,
    uid: Uid,
    params: ExecParams,
) -> Result<(), ExecError> {
    // "7.5x" is a bad number here, not 7.5.
    let hour = match params.f32(0) {
        Err(ExecError::BadParam { .. }) => 0.0,
        hour => hour?,
    };
    let minute_of_day = (60.0 * hour) as u32;
    request(world, SetGameTime { uid, minute_of_day });

    Ok(())
}

/// The world and room scenes a player owns.
fn is_player_scene(kind: SceneType) -> bool {
    matches!(kind, SceneType::World | SceneType::Room)
}

/// The scene of the list's first group.
fn first_group_scene(world: &World, groups: &[u32]) -> Result<SceneId, ExecError> {
    let first = groups.first().copied().map(GroupId);
    first
        .and_then(|group| (WorldReads::of(world).group_scene)(world, group))
        .ok_or(ExecError::Refused(Retcode::FAIL))
}

/// `params[0]` a scene with a row.
///
/// No tag moves, the terrain only reloads.
pub(super) fn reload_scene_tag(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    let scene_id = SceneId(ExecParams::of(exec).u32(0)?);
    if tables(cx.world).scene().scenes.get(scene_id).is_none() {
        return Err(ExecError::Refused(Retcode::FAIL));
    }

    request(cx.world, ReloadTerrain { uid: cx.uid, scene_id });

    Ok(())
}

fn scene_tag(cx: &mut ExecCx, exec: &QuestExec, op: TagOp) -> Result<(), ExecError> {
    let params = ExecParams::of(exec);
    let scene_id = SceneId(params.u32(0)?);
    let tag = params.u32(1)?;

    request(cx.world, SetSceneTag { uid: cx.uid, scene_id, tag, op });

    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use open_shen_types::{QuestId, Vec3};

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

    fn with_group_scenes() -> Harness {
        let mut harness = Harness::new();
        harness.world.insert_resource(WorldReads {
            group_scene: |_, group| match group.0 / 1000 {
                133003 => Some(SceneId(3)),
                220299 => Some(SceneId(20299)),
                _ => None,
            },
            ..WorldReads::default()
        });

        harness
    }

    fn registered(scene: u32, group: u32, revise_level: u32, suite: InitSuite) -> String {
        let register = RegisterDynamicGroup {
            uid: UID,
            scene_id: SceneId(scene),
            group_id: GroupId(group),
            revise_level,
            suite,
        };
        format!("{register:?}")
    }

    #[test]
    fn register_dynamic_group_pairs_scenes_with_groups_and_stops_at_a_dungeon() {
        let mut harness = Harness::new();
        let register = register_dynamic_group;

        run_exec(
            &mut harness,
            QUEST,
            MAIN,
            register,
            &["3, 1080", "133003134 ,108001"],
        )
        .unwrap();
        run_exec(
            &mut harness,
            QUEST,
            MAIN,
            register,
            &["3", "133003135", "7"],
        )
        .unwrap();
        let first = harness.intents();
        harness.clear_events();
        let dungeon = run_exec(
            &mut harness,
            QUEST,
            MAIN,
            register,
            &["404,20299,3", "1,2,3"],
        );
        let uneven = run_exec(&mut harness, QUEST, MAIN, register, &["3,3", "133003134"]);
        let short = run_exec(&mut harness, QUEST, MAIN, register, &["3"]);

        let refresh = InitSuite::Refresh;
        let expected = [
            registered(3, 133003134, 0, refresh),
            registered(1080, 108001, 0, refresh),
            registered(3, 133003135, 7, refresh),
        ];
        assert_eq!(first, expected);
        assert!(harness.intents().is_empty());
        assert!(matches!(dungeon, Err(ExecError::Refused(Retcode::FAIL))));
        assert!(matches!(uneven, Err(ExecError::BadParam { index: 1, .. })));
        assert!(matches!(short, Err(ExecError::MissingParam { index: 1 })));
    }

    #[test]
    fn register_dynamic_group_only_finds_the_scene_of_its_first_group() {
        let mut harness = with_group_scenes();
        let only = register_dynamic_group_only;

        run_exec(&mut harness, QUEST, MAIN, only, &["133003228,133003229"]).unwrap();
        run_exec(&mut harness, QUEST, MAIN, only, &["133003230", "4"]).unwrap();
        let unknown = run_exec(&mut harness, QUEST, MAIN, only, &["404"]);

        let keep = InitSuite::Keep;
        let expected = [
            registered(3, 133003228, 0, keep),
            registered(3, 133003229, 0, keep),
            registered(3, 133003230, 4, keep),
        ];
        assert_eq!(harness.intents(), expected);
        assert!(matches!(unknown, Err(ExecError::Refused(Retcode::FAIL))));
    }

    #[test]
    fn unregister_dynamic_group_waits_for_range_only_on_a_non_zero_params_1() {
        let mut harness = with_group_scenes();
        let unregister = unregister_dynamic_group;

        run_exec(&mut harness, QUEST, MAIN, unregister, &["133003012 "]).unwrap();
        run_exec(
            &mut harness,
            QUEST,
            MAIN,
            unregister,
            &["133003012,133003053", "0"],
        )
        .unwrap();
        run_exec(
            &mut harness,
            QUEST,
            MAIN,
            unregister,
            &["133003012", "1", "37190978"],
        )
        .unwrap();
        run_exec(&mut harness, QUEST, MAIN, unregister, &["133003012", "x"]).unwrap();

        let unregistered = |groups: &[u32], unload| {
            let unregister = UnregisterDynamicGroup {
                uid: UID,
                scene_id: SceneId(3),
                groups: groups.iter().copied().map(GroupId).collect(),
                unload,
            };
            format!("{unregister:?}")
        };

        let expected = [
            unregistered(&[133003012], GroupUnload::Now),
            unregistered(&[133003012, 133003053], GroupUnload::Now),
            unregistered(&[133003012], GroupUnload::WhenOutOfRange),
            unregistered(&[133003012], GroupUnload::Now),
        ];
        assert_eq!(harness.intents(), expected);
    }

    #[test]
    fn refresh_world_quest_flow_group_suite_stops_at_a_group_outside_a_player_scene() {
        let mut harness = with_group_scenes();
        let refresh = refresh_world_quest_flow_group_suite;

        run_exec(
            &mut harness,
            QUEST,
            MAIN,
            refresh,
            &["133003011,4;133003118,2"],
        )
        .unwrap();
        let first = harness.intents();
        harness.clear_events();
        let dungeon = run_exec(
            &mut harness,
            QUEST,
            MAIN,
            refresh,
            &["220299001,2;133003011,4"],
        );
        let unknown = run_exec(&mut harness, QUEST, MAIN, refresh, &["404,2"]);

        let flow = |group, suite| {
            let refresh = RefreshWorldQuestFlowSuite {
                uid: UID,
                scene_id: SceneId(3),
                group_id: GroupId(group),
                suite,
                force: true,
                load: FlowGroupLoad::IfMissing,
            };
            format!("{refresh:?}")
        };

        assert_eq!(first, [flow(133003011, 4), flow(133003118, 2)]);
        assert!(harness.intents().is_empty());
        assert!(matches!(dungeon, Err(ExecError::Refused(Retcode::FAIL))));
        assert!(matches!(unknown, Err(ExecError::Refused(Retcode::FAIL))));
    }

    #[test]
    fn the_builtin_flow_refresh_takes_an_active_group_forced_only_by_params_1() {
        let mut harness = with_group_scenes();
        let builtin = refresh_world_quest_flow_group_suite_builtin;

        run_exec(
            &mut harness,
            QUEST,
            MAIN,
            builtin,
            &["133003011,4;133003118,2", "1"],
        )
        .unwrap();
        run_exec(&mut harness, QUEST, MAIN, builtin, &["133003011,4", "0"]).unwrap();
        let first = harness.intents();
        harness.clear_events();
        let dungeon = run_exec(
            &mut harness,
            QUEST,
            MAIN,
            builtin,
            &["220299001,2;133003011,4", "1"],
        );
        let no_force = run_exec(&mut harness, QUEST, MAIN, builtin, &["133003011,4"]);
        let bad_force = run_exec(&mut harness, QUEST, MAIN, builtin, &["133003011,4", "2"]);
        let no_pair = run_exec(&mut harness, QUEST, MAIN, builtin, &["133003011", "1"]);

        let flow = |group, suite, force| {
            let refresh = RefreshWorldQuestFlowSuite {
                uid: UID,
                scene_id: SceneId(3),
                group_id: GroupId(group),
                suite,
                force,
                load: FlowGroupLoad::ActiveOnly,
            };
            format!("{refresh:?}")
        };

        let expected = [
            flow(133003011, 4, true),
            flow(133003118, 2, true),
            flow(133003011, 4, false),
        ];
        assert_eq!(first, expected);
        assert!(harness.intents().is_empty());
        assert!(matches!(dungeon, Err(ExecError::Refused(Retcode::FAIL))));
        assert!(matches!(
            no_force,
            Err(ExecError::MissingParam { index: 1 })
        ));
        assert!(matches!(
            bad_force,
            Err(ExecError::BadParam { index: 1, .. })
        ));
        assert!(matches!(no_pair, Err(ExecError::BadParam { index: 0, .. })));
    }

    #[test]
    fn change_scene_tag_adds_the_first_list_and_removes_the_second_in_each_tags_scene() {
        let mut harness = Harness::new();
        let change = change_scene_tag;

        run_exec(&mut harness, QUEST, MAIN, change, &["2153,404;2152"]).unwrap();
        let half = run_exec(&mut harness, QUEST, MAIN, change, &["2153"]);

        let set = |tag, op| SetSceneTag { uid: UID, scene_id: SceneId(3), tag, op };
        let wanted = [set(2153, TagOp::Add), set(2152, TagOp::Del)];
        assert_eq!(
            harness.intents(),
            wanted.map(|intent| format!("{intent:?}"))
        );
        assert!(matches!(half, Err(ExecError::BadParam { index: 0, .. })));
    }

    #[test]
    fn reload_scene_tag_reloads_only_a_scene_with_a_row() {
        let mut harness = Harness::new();
        let reload = reload_scene_tag;

        run_exec(&mut harness, QUEST, MAIN, reload, &["3"]).unwrap();
        let unknown = run_exec(&mut harness, QUEST, MAIN, reload, &["404"]);
        let bad = run_exec(&mut harness, QUEST, MAIN, reload, &["x"]);
        let missing = run_exec(&mut harness, QUEST, MAIN, reload, &[]);

        let reloaded = ReloadTerrain { uid: UID, scene_id: SceneId(3) };
        assert_eq!(harness.intents(), [format!("{reloaded:?}")]);
        assert!(matches!(unknown, Err(ExecError::Refused(Retcode::FAIL))));
        assert!(matches!(bad, Err(ExecError::BadParam { index: 0, .. })));
        assert!(matches!(missing, Err(ExecError::MissingParam { index: 0 })));
    }

    #[test]
    fn optional_revival_team_asks_the_world_to_revive_and_refill_by_type() {
        let mut harness = Harness::new();

        for revival in ["1", "2", "3", "0", "7"] {
            run_exec(&mut harness, QUEST, MAIN, optional_revival_team, &[revival]).unwrap();
        }

        let revive = |refill| format!("{:?}", ReviveTeam { uid: UID, refill });
        let expected = [
            revive(TeamRefill::Hp),
            revive(TeamRefill::Energy),
            revive(TeamRefill::HpAndEnergy),
            revive(TeamRefill::Nothing),
            revive(TeamRefill::Nothing),
        ];
        assert_eq!(harness.intents(), expected);
    }

    #[test]
    fn optional_revival_team_fails_without_a_revival_type() {
        let mut harness = Harness::new();

        let missing = run_exec(&mut harness, QUEST, MAIN, optional_revival_team, &[]);
        let bad = run_exec(&mut harness, QUEST, MAIN, optional_revival_team, &["x"]);

        assert!(matches!(missing, Err(ExecError::MissingParam { index: 0 })));
        assert!(matches!(bad, Err(ExecError::BadParam { index: 0, .. })));
        assert!(harness.intents().is_empty());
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

        let refresh = RefreshGroupMonster { uid: UID, group_id: GroupId(133004015) };
        assert_eq!(harness.intents(), [format!("{refresh:?}")]);
        assert!(matches!(padded, Err(ExecError::BadParam { index: 0, .. })));
        assert!(matches!(missing, Err(ExecError::MissingParam { index: 0 })));
    }

    #[test]
    fn a_padded_level_tag_is_still_changed() {
        let mut harness = Harness::new();

        run_exec(&mut harness, QUEST, MAIN, change_scene_level_tag, &[" 144"]).unwrap();

        let change = ChangeLevelTag { uid: UID, level_tag: 144 };
        assert_eq!(harness.intents(), [format!("{change:?}")]);
    }

    fn with_rescue_point() -> Harness {
        let mut harness = Harness::new();
        harness.world.insert_resource(WorldReads {
            dummy_point: |_, scene, name| {
                let known = scene == SceneId(3) && name == "Q3000001RescuePos";
                known.then_some(Vec3::new(1.0, 2.0, 3.0))
            },
            ..WorldReads::default()
        });

        harness
    }

    #[test]
    fn create_pattern_group_asks_for_the_pattern_at_a_big_world_point() {
        let mut harness = with_rescue_point();
        let create = create_pattern_group;

        run_exec(
            &mut harness,
            QUEST,
            MAIN,
            create,
            &["7", "Q3000001RescuePos"],
        )
        .unwrap();
        run_exec(
            &mut harness,
            QUEST,
            MAIN,
            create,
            &["8", "Q3000001RescuePos", "35"],
        )
        .unwrap();

        let created = |pattern_id, revise_level| {
            let create = CreatePatternGroup {
                uid: UID,
                scene_id: SceneId(3),
                pattern_id,
                parent_quest: MAIN,
                pos: Vec3::new(1.0, 2.0, 3.0),
                revise_level,
            };
            format!("{create:?}")
        };

        assert_eq!(harness.intents(), [created(7, None), created(8, Some(35))]);
    }

    #[test]
    fn create_pattern_group_takes_the_last_zone_level_for_a_blank_or_zero_level() {
        let mut harness = with_rescue_point();
        let create = create_pattern_group;

        run_exec(
            &mut harness,
            QUEST,
            MAIN,
            create,
            &["7", "Q3000001RescuePos", ""],
        )
        .unwrap();
        run_exec(
            &mut harness,
            QUEST,
            MAIN,
            create,
            &["8", "Q3000001RescuePos", "0"],
        )
        .unwrap();

        let created = |pattern_id| {
            let create = CreatePatternGroup {
                uid: UID,
                scene_id: SceneId(3),
                pattern_id,
                parent_quest: MAIN,
                pos: Vec3::new(1.0, 2.0, 3.0),
                revise_level: None,
            };
            format!("{create:?}")
        };

        assert_eq!(harness.intents(), [created(7), created(8)]);
    }

    #[test]
    fn create_pattern_group_fails_on_a_missing_point_or_a_bad_param() {
        let mut harness = with_rescue_point();
        let create = create_pattern_group;

        let short = run_exec(&mut harness, QUEST, MAIN, create, &["7"]);
        let template = run_exec(
            &mut harness,
            QUEST,
            MAIN,
            create,
            &["{PatternID}", "Q3000001RescuePos"],
        );
        let unknown = run_exec(&mut harness, QUEST, MAIN, create, &["7", "Q404Pos"]);
        let level = run_exec(
            &mut harness,
            QUEST,
            MAIN,
            create,
            &["7", "Q3000001RescuePos", "x"],
        );

        assert!(matches!(short, Err(ExecError::MissingParam { index: 1 })));
        assert!(matches!(
            template,
            Err(ExecError::BadParam { index: 0, .. })
        ));
        assert!(matches!(unknown, Err(ExecError::BadParam { index: 1, .. })));
        assert!(matches!(level, Err(ExecError::BadParam { index: 2, .. })));
        assert!(harness.intents().is_empty());
    }

    #[test]
    fn remove_pattern_group_names_the_pattern_of_the_exec_s_parent() {
        let mut harness = Harness::new();

        run_exec(&mut harness, QUEST, MAIN, remove_pattern_group, &["7"]).unwrap();
        let missing = run_exec(&mut harness, QUEST, MAIN, remove_pattern_group, &[]);

        let remove = RemovePatternGroup {
            uid: UID,
            scene_id: SceneId(3),
            pattern_id: 7,
            parent_quest: MAIN,
        };

        assert_eq!(harness.intents(), [format!("{remove:?}")]);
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
        let weather = SetWeatherArea { uid: UID, area_id, state };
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
    fn modify_climate_area_names_the_scene_the_area_and_the_climate() {
        let mut harness = Harness::new();
        let modify = modify_climate_area;

        run_exec(&mut harness, QUEST, MAIN, modify, &["3", "10", "0"]).unwrap();
        run_exec(&mut harness, QUEST, MAIN, modify, &["3", "4", "2"]).unwrap();
        let short = run_exec(&mut harness, QUEST, MAIN, modify, &["3", "10"]);

        let climate = |area_id, climate_type| {
            let climate = SetClimateArea {
                uid: UID,
                scene_id: SceneId(3),
                area_id,
                climate_type,
            };
            format!("{climate:?}")
        };

        assert_eq!(harness.intents(), [climate(10, 0), climate(4, 2)]);
        assert!(matches!(short, Err(ExecError::MissingParam { index: 2 })));
    }

    #[test]
    fn set_game_time_takes_fractional_hours() {
        let mut harness = Harness::new();

        run_exec(&mut harness, QUEST, MAIN, set_game_time, &["14.5"]).unwrap();

        let time = SetGameTime { uid: UID, minute_of_day: 870 };
        assert_eq!(harness.intents(), [format!("{time:?}")]);
    }

    #[test]
    fn set_game_time_reads_a_bad_hour_as_midnight_and_fails_only_a_missing_one() {
        let mut harness = Harness::new();

        run_exec(&mut harness, QUEST, MAIN, set_game_time, &["x"]).unwrap();
        let missing = run_exec(&mut harness, QUEST, MAIN, set_game_time, &[]);

        let midnight = SetGameTime { uid: UID, minute_of_day: 0 };
        assert_eq!(harness.intents(), [format!("{midnight:?}")]);
        assert!(matches!(missing, Err(ExecError::MissingParam { index: 0 })));
    }
}
