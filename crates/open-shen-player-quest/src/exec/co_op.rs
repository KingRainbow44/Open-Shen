//! `UNLOCK_SCENE_MP`: scenes closed to co-op until a quest opens them.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::SceneMpUnlockNotify;
use open_shen_resources::{QuestExec, SceneMpType};
use open_shen_types::SceneId;

use super::{ExecCx, ExecError, ExecParams};
use crate::exec::state::{ExecState, exec_state};
use crate::notify::{audience, uid};
use crate::tables;

/// `["103"]`.
pub(crate) fn unlock_scene_mp(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    let params = ExecParams::of(exec);
    let scene = SceneId(params.u32(0)?);
    let data = tables(cx.world);
    let row = data.scene().scenes.get(scene);
    if !row.is_some_and(|row| row.mp_type == SceneMpType::SingleUntilUnlocked) {
        return Err(params.bad(0, "a scene closed to co-op"));
    }

    if is_open_to_co_op(cx.world, cx.player, scene) {
        return Ok(());
    }

    exec_state(cx.world, cx.player).co_op_scenes.insert(scene);
    if audience(cx.world, cx.player).is_some() {
        notify_all(cx.world, cx.player);
    }

    Ok(())
}

/// Did a quest open the scene to the player's co-op guests?
pub fn is_open_to_co_op(world: &World, player: Entity, scene: SceneId) -> bool {
    world
        .get::<ExecState>(player)
        .is_some_and(|state| state.co_op_scenes.contains(&scene))
}

/// Sends every opened scene, as the client drops the ones a notify leaves out.
pub(crate) fn notify_all(world: &mut World, player: Entity) {
    let Some(uid) = uid(world, player) else {
        return;
    };

    let state = world.get::<ExecState>(player);
    let opened = state.map_or_else(Vec::new, |state| {
        state.co_op_scenes.iter().map(|scene| scene.0).collect()
    });

    let notify = SceneMpUnlockNotify {
        unlocked_scene_id_list: opened,
        ..Default::default()
    };
    send(world, Recipient::Player(uid), notify);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{FIRMAMENT, Harness, MAIN, QUEST, of, run_exec};

    fn unlock(harness: &mut Harness, scene: &str) -> Result<(), ExecError> {
        run_exec(harness, QUEST, MAIN, unlock_scene_mp, &[scene])
    }

    fn told(harness: &mut Harness) -> Vec<Vec<u32>> {
        let notifies: Vec<SceneMpUnlockNotify> = of(&harness.sent());
        notifies
            .into_iter()
            .map(|notify| notify.unlocked_scene_id_list)
            .collect()
    }

    #[test]
    fn a_scene_opens_to_co_op_once_and_the_client_is_told() {
        let mut harness = Harness::new();
        let before = is_open_to_co_op(&harness.world, harness.player, FIRMAMENT);

        unlock(&mut harness, "103").unwrap();
        unlock(&mut harness, "103").unwrap();

        assert!(!before);
        assert!(is_open_to_co_op(&harness.world, harness.player, FIRMAMENT));
        assert_eq!(told(&mut harness), [[FIRMAMENT.0]]);
    }

    #[test]
    fn a_scene_that_was_never_closed_is_refused() {
        let mut harness = Harness::new();

        let open = unlock(&mut harness, "3");
        let unknown = unlock(&mut harness, "104");

        assert!(matches!(open, Err(ExecError::BadParam { index: 0, .. })));
        assert!(matches!(unknown, Err(ExecError::BadParam { index: 0, .. })));
        assert!(told(&mut harness).is_empty());
    }
}
