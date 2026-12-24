//! A dialogue step's scene variable, kept where `QUEST_EXEC_SET_SCENE_VAR` keeps its own.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::QuestSetSceneVarReq;
use open_shen_types::{MainQuestId, SceneId};
use tracing::debug;

use crate::exec::state::exec_state;
use crate::lifecycle::parent_live;
use crate::state::QuestBook;

pub(crate) fn on_set(world: &mut World, ctx: &HandlerCtx, req: QuestSetSceneVarReq) {
    let main = MainQuestId(req.parent_quest_id);
    let live = world
        .get::<QuestBook>(ctx.player)
        .is_some_and(|book| parent_live(book, main));
    if !live || req.var_name.is_empty() {
        debug!(
            "{}: scene var {:?} from main {main} dropped",
            ctx.uid, req.var_name
        );
        return;
    }

    exec_state(world, ctx.player).scene_vars.insert(
        (SceneId(req.scene_id), req.var_name.into()),
        req.value as i32,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::exec::state::ExecState;
    use crate::testing::{Harness, MAIN};

    fn set(harness: &mut Harness, main: MainQuestId) {
        let ctx = harness.ctx();
        let req = QuestSetSceneVarReq {
            var_name: "Light".to_owned(),
            scene_id: 20352,
            value: 1.0,
            parent_quest_id: main.0,
            ..QuestSetSceneVarReq::default()
        };
        on_set(&mut harness.world, &ctx, req);
    }

    #[test]
    fn a_dialogue_step_sets_the_scene_var_of_a_running_quest_only() {
        let mut harness = Harness::with_live_quest();
        set(&mut harness, MainQuestId(MAIN.0 + 1));
        let stranger = harness.world.get::<ExecState>(harness.player).cloned();

        set(&mut harness, MAIN);

        assert!(stranger.is_none_or(|state| state.scene_vars.is_empty()));
        let state = harness.world.get::<ExecState>(harness.player).unwrap();
        let key = (SceneId(20352), "Light".into());
        assert_eq!(state.scene_vars.get(&key), Some(&1));
    }
}
