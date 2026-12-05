//! Craft glue: recipes, pot cooks and quest-gated combines between craft and the quests.

use open_shen_ecs::prelude::*;
use open_shen_feature_craft::combine::{self, CombineQuestReads};
use open_shen_feature_craft::cook::{self, FoodCooked, RecipeUnlocked};
use open_shen_player_quest::event::QuestStateChanged;
use open_shen_player_quest::state::{ParentQuestState, QuestState};
use open_shen_player_quest::{QuestTrigger, WorldReads, parent_state, state, trigger};
use open_shen_types::QuestId;

pub(super) fn register_quest(r: &mut Registrar) {
    r.on_event(recipe_unlocked);
    r.on_event(food_cooked);
    r.on_event(combine_steps);
    r.init_world(|world, _| install_quest_reads(world));
}

/// Runs after `quest::register` installed `WorldReads`, whose recipe read it fills in.
fn install_quest_reads(world: &mut World) {
    let mut reads = WorldReads::of(world);
    reads.recipe_unlocked =
        |world, player, recipe_id| Some(cook::is_recipe_unlocked(world, player, recipe_id));
    world.insert_resource(reads);
    world.insert_resource(CombineQuestReads {
        started: step_started,
        ended: step_ended,
    });
}

/// Official `isUnlockCombineByQuest`: an ended parent counts as started too.
fn step_started(world: &World, player: Entity, quest: QuestId) -> bool {
    let reached = matches!(
        state(world, player, quest),
        QuestState::Unfinished | QuestState::Finished | QuestState::Failed
    );
    reached || parent_ended(world, player, quest)
}

fn step_ended(world: &World, player: Entity, quest: QuestId) -> bool {
    let ended = matches!(
        state(world, player, quest),
        QuestState::Finished | QuestState::Failed
    );
    ended || parent_ended(world, player, quest)
}

fn parent_ended(world: &World, player: Entity, quest: QuestId) -> bool {
    let data = &world.resource::<GameData>().0;
    let Some(main) = data.quest().subs.get(quest).map(|row| row.main) else {
        return false;
    };
    parent_state(world, player, main).is_some_and(|state| state != ParentQuestState::None)
}

/// Official `PlayerCombineComp::onQuestStart` and `onQuestFinish`.
fn combine_steps(world: &mut World, event: &QuestStateChanged) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    match event.state {
        QuestState::Unfinished => combine::on_quest_accepted(world, player, event.quest_id),
        QuestState::Finished | QuestState::Failed => {
            combine::on_quest_ended(world, player, event.quest_id);
        }
        _ => {}
    }
}

fn recipe_unlocked(world: &mut World, event: &RecipeUnlocked) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    let recipe_id = event.recipe_id;
    trigger(world, player, QuestTrigger::RecipeUnlocked { recipe_id });
}

fn food_cooked(world: &mut World, event: &FoodCooked) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    let cooked = QuestTrigger::FoodCooked {
        group_id: event.group_id,
        config_id: event.config_id,
        item_id: event.item_id,
    };
    trigger(world, player, cooked);
}
