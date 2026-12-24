//! A dialogue step's scene variable, kept where `QUEST_EXEC_SET_SCENE_VAR` keeps its own.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::QuestSetSceneVarReq;
use open_shen_types::{MainQuestId, SceneId};
use tracing::debug;

use crate::exec::state::exec_state;
use crate::lifecycle::parent_live;
use crate::state::QuestBook;
use crate::tables;

/// Bytes. The save keeps every name a client sends.
const MAX_NAME_LEN: usize = 64;
/// Per player, over all scenes.
const MAX_VARS: usize = 256;

pub(crate) fn on_set(world: &mut World, ctx: &HandlerCtx, req: QuestSetSceneVarReq) {
    let main = MainQuestId(req.parent_quest_id);
    let live = world
        .get::<QuestBook>(ctx.player)
        .is_some_and(|book| parent_live(book, main));
    let scene = SceneId(req.scene_id);
    let named = (1..=MAX_NAME_LEN).contains(&req.var_name.len());
    if !live || !named || !tables(world).scene().scenes.contains(scene) {
        debug!(
            "{}: scene var of {} bytes from main {main} dropped",
            ctx.uid,
            req.var_name.len()
        );
        return;
    }

    let key = (scene, req.var_name.into());
    let mut state = exec_state(world, ctx.player);
    let vars = &mut state.scene_vars;
    if vars.len() >= MAX_VARS && !vars.contains_key(&key) {
        debug!(
            "{}: scene var dropped, {MAX_VARS} are kept already",
            ctx.uid
        );
        return;
    }
    vars.insert(key, req.value as i32);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::exec::state::ExecState;
    use crate::testing::{Harness, MAIN};

    const SCENE: u32 = 3;

    fn set(harness: &mut Harness, main: MainQuestId, scene_id: u32, name: &str, value: f32) {
        let ctx = harness.ctx();
        let req = QuestSetSceneVarReq {
            var_name: name.to_owned(),
            scene_id,
            value,
            parent_quest_id: main.0,
            ..QuestSetSceneVarReq::default()
        };
        on_set(&mut harness.world, &ctx, req);
    }

    fn kept(harness: &Harness) -> usize {
        let state = harness.world.get::<ExecState>(harness.player);
        state.map_or(0, |state| state.scene_vars.len())
    }

    #[test]
    fn a_dialogue_step_sets_the_scene_var_of_a_running_quest_only() {
        let mut harness = Harness::with_live_quest();
        set(&mut harness, MainQuestId(MAIN.0 + 1), SCENE, "Light", 1.0);
        let stranger = kept(&harness);

        set(&mut harness, MAIN, SCENE, "Light", 1.0);

        assert_eq!(stranger, 0);
        let state = harness.world.get::<ExecState>(harness.player).unwrap();
        let key = (SceneId(SCENE), "Light".into());
        assert_eq!(state.scene_vars.get(&key), Some(&1));
    }

    #[test]
    fn a_long_or_empty_name_and_an_unknown_scene_are_dropped() {
        let mut harness = Harness::with_live_quest();

        set(&mut harness, MAIN, SCENE, "", 1.0);
        set(
            &mut harness,
            MAIN,
            SCENE,
            &"a".repeat(MAX_NAME_LEN + 1),
            1.0,
        );
        set(&mut harness, MAIN, 999_999, "Light", 1.0);

        assert_eq!(kept(&harness), 0);
        set(&mut harness, MAIN, SCENE, &"a".repeat(MAX_NAME_LEN), 1.0);
        assert_eq!(kept(&harness), 1);
    }

    #[test]
    fn a_full_table_takes_no_new_var_but_still_changes_its_own() {
        let mut harness = Harness::with_live_quest();
        for index in 0..=MAX_VARS {
            set(&mut harness, MAIN, SCENE, &format!("Var_{index}"), 1.0);
        }

        set(&mut harness, MAIN, SCENE, "Var_0", 2.0);

        assert_eq!(kept(&harness), MAX_VARS);
        let state = harness.world.get::<ExecState>(harness.player).unwrap();
        let key = (SceneId(SCENE), "Var_0".into());
        assert_eq!(state.scene_vars.get(&key), Some(&2));
    }
}
