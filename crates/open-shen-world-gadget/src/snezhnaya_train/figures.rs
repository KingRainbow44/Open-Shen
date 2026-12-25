//! The figures quests put in a player's own train, each shown by a server global value on it.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_resources::train_figure_key;
use open_shen_types::Uid;
use open_shen_world_ability::{seed_server_global_values, set_server_global_value};
use open_shen_world_scene::enter::ScenePresence;

use super::callers_train;

/// Reads a player's figures. The game's seam installs it, as player-quest keeps them.
#[derive(Resource, Clone, Copy)]
pub struct TrainFigures(pub fn(&World, Entity) -> BTreeSet<u32>);

impl Default for TrainFigures {
    fn default() -> Self {
        Self(|_, _| BTreeSet::new())
    }
}

/// Puts the caller's figures in a train nobody sees yet.
pub(super) fn furnish(world: &mut World, train: Entity, caller: Uid) {
    let Some(player) = world.resource::<PlayerIndex>().get(caller) else {
        return;
    };

    let TrainFigures(figures) = *world.resource::<TrainFigures>();
    let keys = figures(world, player)
        .into_iter()
        .filter_map(train_figure_key);
    let values = keys.map(|key| (key, 1.0)).collect();
    seed_server_global_values(world, train, &values);
}

/// Changes a figure in the train the player called, if it stands in their scene.
pub fn show_figure(world: &mut World, player: Entity, figure: u32, is_shown: bool) {
    let (Some(scene), Some(uid), Some(key)) = (
        world.get::<ScenePresence>(player).map(|at| at.scene),
        world.get::<PlayerUid>(player).map(|uid| uid.0),
        train_figure_key(figure),
    ) else {
        return;
    };

    if let Some(train) = callers_train(world, scene, uid) {
        let value = if is_shown { 1.0 } else { 0.0 };
        set_server_global_value(world, train, &key, value);
    }
}
