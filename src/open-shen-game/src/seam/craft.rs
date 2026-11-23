//! Craft glue: learned recipes reach the quests, which read them back through `WorldReads`.

use open_shen_ecs::prelude::*;
use open_shen_feature_craft::cook::{self, RecipeUnlocked};
use open_shen_player_quest::{QuestTrigger, WorldReads, trigger};

pub(super) fn register_quest(r: &mut Registrar) {
    r.on_event(recipe_unlocked);
    r.init_world(|world, _| install_quest_reads(world));
}

/// Runs after `quest::register` installed `WorldReads`, whose recipe read it fills in.
fn install_quest_reads(world: &mut World) {
    let mut reads = WorldReads::of(world);
    reads.recipe_unlocked =
        |world, player, recipe_id| Some(cook::is_recipe_unlocked(world, player, recipe_id));
    world.insert_resource(reads);
}

fn recipe_unlocked(world: &mut World, event: &RecipeUnlocked) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    let recipe_id = event.recipe_id;
    trigger(world, player, QuestTrigger::RecipeUnlocked { recipe_id });
}
