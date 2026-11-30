//! Post-3.4 scene execs, built on assumed readings: sceneries, scene vars, persistent dungeons.

use open_shen_ecs::prelude::*;
use open_shen_resources::QuestExec;
use open_shen_types::{Retcode, SceneId, SceneType};

use super::{ExecCx, ExecError, ExecParams};
use crate::content::ContentEvent;
use crate::exec_state::{Scenery, SceneryState, exec_state};
use crate::intent::ResetPersistentDungeon;
use crate::reads::WorldReads;
use crate::tables;
use crate::trigger::update;

/// `["10100102"]`: its row's primary scenery runs it; the row's group suites are not applied.
pub(super) fn activate_scenery(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    let params = ExecParams::of(exec);
    let sub_scenery = params.u32(0)?;
    let data = tables(cx.world);
    let Some(row) = data.quest().sub_sceneries.get(sub_scenery) else {
        return Err(params.bad(0, "a sub scenery"));
    };
    let scenery = Scenery {
        sub_scenery,
        state: SceneryState::Running,
    };

    let primary = row.primary;
    exec_state(cx.world, cx.player)
        .sceneries
        .insert(primary, scenery);
    update(cx.world, cx.player, ContentEvent::ExecState);

    Ok(())
}

/// `["3", "Scenevar_GZJR", "0"]`: a scene, a var name and a signed value.
pub(super) fn set_scene_var(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    let params = ExecParams::of(exec);
    let scene_id = SceneId(params.u32(0)?);
    let name = exec
        .params
        .get(1)
        .ok_or(ExecError::MissingParam { index: 1 })?;
    if name.trim().is_empty() {
        return Err(params.bad(1, "a var name"));
    }
    let value = params.i32(2)?;

    exec_state(cx.world, cx.player)
        .scene_vars
        .insert((scene_id, name.clone()), value);
    Ok(())
}

/// This server keeps a persistent dungeon's state from its first entry, so only the scene is read.
pub(super) fn activate_persistent_dungeon_scene(
    cx: &mut ExecCx,
    exec: &QuestExec,
) -> Result<(), ExecError> {
    persistent_scene(cx.world, ExecParams::of(exec)).map(|_| ())
}

/// Official's GM `resetPlayerPersistentDungeonByMuip` borrowed for the scene, own world only.
pub(super) fn clear_persistent_dungeon_scene(
    cx: &mut ExecCx,
    exec: &QuestExec,
) -> Result<(), ExecError> {
    let scene_id = persistent_scene(cx.world, ExecParams::of(exec))?;
    if !(WorldReads::of(cx.world).own_world)(cx.world, cx.uid) {
        return Err(ExecError::Refused(Retcode::FAIL));
    }

    let reset = ResetPersistentDungeon {
        uid: cx.uid,
        scene_id,
    };
    request(cx.world, reset);
    Ok(())
}

fn persistent_scene(world: &World, params: ExecParams) -> Result<SceneId, ExecError> {
    let scene_id = SceneId(params.u32(0)?);
    let data = tables(world);
    let persistent = data
        .scene()
        .scenes
        .get(scene_id)
        .is_some_and(|row| row.scene_type == SceneType::Dungeon && !row.is_transient_dungeon());

    if persistent {
        Ok(scene_id)
    } else {
        Err(params.bad(0, "a persistent dungeon scene"))
    }
}

/// `["3", "2", "1409"]`: a scene, a kind, a point of it; nothing here makes a temp resource.
pub(super) fn del_scene_temp_res(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    let params = ExecParams::of(exec);
    let scene_id = SceneId(params.u32(0)?);

    if tables(cx.world).scene().scenes.contains(scene_id) {
        Ok(())
    } else {
        Err(params.bad(0, "a scene"))
    }
}

/// No 7.2 row; nothing here makes a scene temp resource, so a finished parent has none to pass.
pub(super) fn inherit_finished_parent_quest_scene_temp_resource(
    _: &mut ExecCx,
    _: &QuestExec,
) -> Result<(), ExecError> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::exec_state::ExecState;
    use crate::testing::{Harness, MAIN, PERSISTENT_SCENE, QUEST, UID, run_exec};

    fn state(harness: &Harness) -> ExecState {
        harness
            .world
            .get::<ExecState>(harness.player)
            .cloned()
            .unwrap_or_default()
    }

    #[test]
    fn activating_a_known_sub_scenery_runs_it_on_its_rows_primary() {
        let mut harness = Harness::new();

        run_exec(&mut harness, QUEST, MAIN, activate_scenery, &["10100102"]).unwrap();
        run_exec(&mut harness, QUEST, MAIN, activate_scenery, &["10100103"]).unwrap();
        run_exec(&mut harness, QUEST, MAIN, activate_scenery, &["10100202"]).unwrap();
        run_exec(&mut harness, QUEST, MAIN, activate_scenery, &["10200101"]).unwrap();
        let bad = run_exec(&mut harness, QUEST, MAIN, activate_scenery, &["scenery"]);
        let unknown = run_exec(&mut harness, QUEST, MAIN, activate_scenery, &["10100199"]);

        let running = |sub_scenery| Scenery {
            sub_scenery,
            state: SceneryState::Running,
        };
        let wanted = BTreeMap::from([(101001, running(10100103)), (101002, running(10200101))]);
        assert_eq!(state(&harness).sceneries, wanted);
        assert!(matches!(bad, Err(ExecError::BadParam { index: 0, .. })));
        assert!(matches!(unknown, Err(ExecError::BadParam { index: 0, .. })));
    }

    #[test]
    fn a_scene_var_is_set_per_scene_and_name() {
        let mut harness = Harness::new();

        run_exec(
            &mut harness,
            QUEST,
            MAIN,
            set_scene_var,
            &["3", "Scenevar_GZJR", "0"],
        )
        .unwrap();
        run_exec(
            &mut harness,
            QUEST,
            MAIN,
            set_scene_var,
            &["3", "Scenevar_A", "-2"],
        )
        .unwrap();
        run_exec(
            &mut harness,
            QUEST,
            MAIN,
            set_scene_var,
            &["3", "Scenevar_A", "5"],
        )
        .unwrap();
        let unnamed = run_exec(&mut harness, QUEST, MAIN, set_scene_var, &["3", "", "1"]);
        let short = run_exec(
            &mut harness,
            QUEST,
            MAIN,
            set_scene_var,
            &["3", "Scenevar_A"],
        );

        let wanted = BTreeMap::from([
            ((SceneId(3), "Scenevar_A".into()), 5),
            ((SceneId(3), "Scenevar_GZJR".into()), 0),
        ]);
        assert_eq!(state(&harness).scene_vars, wanted);
        assert!(matches!(unnamed, Err(ExecError::BadParam { index: 1, .. })));
        assert!(matches!(short, Err(ExecError::MissingParam { index: 2 })));
    }

    #[test]
    fn only_a_persistent_dungeon_scene_is_activated_or_cleared() {
        let mut harness = Harness::new();
        let scene = PERSISTENT_SCENE.0.to_string();
        let scene = scene.as_str();

        run_exec(
            &mut harness,
            QUEST,
            MAIN,
            activate_persistent_dungeon_scene,
            &[scene],
        )
        .unwrap();
        run_exec(
            &mut harness,
            QUEST,
            MAIN,
            clear_persistent_dungeon_scene,
            &[scene],
        )
        .unwrap();
        let world = run_exec(
            &mut harness,
            QUEST,
            MAIN,
            activate_persistent_dungeon_scene,
            &["3"],
        );
        let plain = run_exec(
            &mut harness,
            QUEST,
            MAIN,
            clear_persistent_dungeon_scene,
            &["20299"],
        );

        let reset = ResetPersistentDungeon {
            uid: UID,
            scene_id: PERSISTENT_SCENE,
        };
        assert_eq!(harness.intents(), [format!("{reset:?}")]);
        assert!(matches!(world, Err(ExecError::BadParam { index: 0, .. })));
        assert!(matches!(plain, Err(ExecError::BadParam { index: 0, .. })));
    }

    #[test]
    fn clearing_a_persistent_dungeon_outside_the_own_world_asks_for_nothing() {
        let mut harness = Harness::new();
        harness.world.insert_resource(WorldReads {
            own_world: |_, _| false,
            ..WorldReads::default()
        });
        let scene = PERSISTENT_SCENE.0.to_string();
        let scene = scene.as_str();

        let guest = run_exec(
            &mut harness,
            QUEST,
            MAIN,
            clear_persistent_dungeon_scene,
            &[scene],
        );

        assert!(matches!(guest, Err(ExecError::Refused(Retcode::FAIL))));
        assert!(harness.intents().is_empty());
    }

    #[test]
    fn deleting_a_scene_temp_resource_reads_its_scene_and_changes_nothing() {
        let mut harness = Harness::new();

        run_exec(
            &mut harness,
            QUEST,
            MAIN,
            del_scene_temp_res,
            &["3", "2", "1409"],
        )
        .unwrap();
        run_exec(&mut harness, QUEST, MAIN, del_scene_temp_res, &["3"]).unwrap();
        let unknown = run_exec(&mut harness, QUEST, MAIN, del_scene_temp_res, &["99999"]);

        assert!(matches!(unknown, Err(ExecError::BadParam { index: 0, .. })));
        assert_eq!(state(&harness), ExecState::default());
        assert!(harness.intents().is_empty());
    }
}
