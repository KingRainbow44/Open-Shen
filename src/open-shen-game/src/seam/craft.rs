//! Craft glue: recipes, pot cooks and quest-gated combines between craft and the quests.

use open_shen_ecs::prelude::*;
use open_shen_feature_craft::combine::{self, CombineQuestReads};
use open_shen_feature_craft::cook::{self, FoodCooked, RecipeUnlocked};
use open_shen_player_quest::event::{ParentQuestStateChanged, QuestStateChanged};
use open_shen_player_quest::state::{ParentQuestState, QuestState};
use open_shen_player_quest::{QuestTrigger, WorldReads, parent_state, random, state, trigger};
use open_shen_types::{MainQuestId, QuestId};

pub(super) fn register_quest(r: &mut Registrar) {
    r.on_event(recipe_unlocked);
    r.on_event(food_cooked);
    r.on_event(combine_steps);
    r.on_event(combine_parent_ended);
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

fn step_started(world: &World, player: Entity, quest: QuestId) -> bool {
    matches!(
        state(world, player, quest),
        QuestState::Unfinished | QuestState::Finished | QuestState::Failed
    )
}

/// Official `isUnlockCombineByQuest`: an ended parent ends every step.
fn step_ended(world: &World, player: Entity, quest: QuestId) -> bool {
    let ended = matches!(
        state(world, player, quest),
        QuestState::Finished | QuestState::Failed
    );
    ended || parent_ended(world, player, quest)
}

fn parent_ended(world: &World, player: Entity, quest: QuestId) -> bool {
    parent_of(world, player, quest)
        .and_then(|main| parent_state(world, player, main))
        .is_some_and(|state| state != ParentQuestState::None)
}

fn parent_of(world: &World, player: Entity, quest: QuestId) -> Option<MainQuestId> {
    let data = &world.resource::<GameData>().0;
    random::sub_row(world, player, data.quest(), quest).map(|row| row.main)
}

/// Official `PlayerCombineComp::onQuestStart` and `onQuestFinish`; a fail raises neither.
fn combine_steps(world: &mut World, event: &QuestStateChanged) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    match event.state {
        QuestState::Unfinished => combine::on_quest_accepted(world, player, event.quest_id),
        QuestState::Finished => combine::on_quest_ended(world, player, event.quest_id),
        _ => {}
    }
}

/// Official `onFinishParentQuestEvent`, `onFailParentQuestEvent` and `onCancelParentQuestEvent`.
fn combine_parent_ended(world: &mut World, event: &ParentQuestStateChanged) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    let main = event.main_id;
    combine::on_parent_quest_ended(world, player, |world, step| {
        parent_of(world, player, step) == Some(main)
    });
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

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::Arc;

    use open_shen_player_quest::state::{ParentQuest, QuestBook};
    use open_shen_resources::{QuestTables, ResourcePack, SubQuestRow, Table};

    use super::*;

    const MAIN: MainQuestId = MainQuestId(1012);
    const START: QuestId = QuestId(101210);
    const END: QuestId = QuestId(101215);
    const UNKNOWN: QuestId = QuestId(101299);

    fn world_with(state: ParentQuestState, children: &[(QuestId, QuestState)]) -> (World, Entity) {
        let step = |id| SubQuestRow {
            id,
            main: MAIN,
            ..SubQuestRow::default()
        };
        let subs = Table::from_rows("subs", vec![step(START), step(END)]).unwrap();
        let tables = QuestTables::new(Table::default(), subs, Table::default(), Table::default());
        let mut pack = ResourcePack::for_tests("7.2.0");
        pack.set_quest(tables);

        let mut world = World::new();
        world.insert_resource(GameData(Arc::new(pack)));
        let parent = ParentQuest {
            state,
            children: children.iter().copied().collect::<BTreeMap<_, _>>(),
            ..ParentQuest::new(MAIN)
        };
        let player = world.spawn(QuestBook::with_parents([parent])).id();

        (world, player)
    }

    #[test]
    fn a_step_starts_on_its_accept_and_ends_on_its_finish_or_fail() {
        let live = [
            (START, QuestState::Unfinished),
            (END, QuestState::Unstarted),
        ];
        let (world, player) = world_with(ParentQuestState::None, &live);

        assert!(step_started(&world, player, START));
        assert!(!step_ended(&world, player, START));
        assert!(!step_started(&world, player, END));
        assert!(!step_ended(&world, player, END));
        assert!(!parent_ended(&world, player, START));

        for ended in [QuestState::Finished, QuestState::Failed] {
            let (world, player) = world_with(ParentQuestState::None, &[(END, ended)]);
            assert!(step_started(&world, player, END));
            assert!(step_ended(&world, player, END));
        }
    }

    #[test]
    fn an_ended_parent_ends_every_step_it_holds() {
        for state in [
            ParentQuestState::Finished,
            ParentQuestState::Failed,
            ParentQuestState::Canceled,
        ] {
            let (world, player) = world_with(state, &[(START, QuestState::Finished)]);

            assert!(parent_ended(&world, player, END), "{state:?}");
            assert!(step_ended(&world, player, END), "{state:?}");
            assert!(!parent_ended(&world, player, UNKNOWN), "{state:?}");
        }
    }
}
