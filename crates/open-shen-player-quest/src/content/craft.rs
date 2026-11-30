//! Recipe contents over feature-craft's learned recipes, read through `WorldReads`.

use open_shen_resources::QuestContent;

use super::{ContentCx, ContentEvent, Step};
use crate::reads::WorldReads;
use crate::trigger::QuestTrigger;

/// Assumed: `[133601030, 30001]` the pot's group and config; any dish, or one `param_str` lists.
pub(super) fn finish_any_food_cook(
    _: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let ContentEvent::World(QuestTrigger::FoodCooked {
        group_id,
        config_id,
        item_id,
    }) = *event
    else {
        return None;
    };
    let [group, config, ..] = content.params[..] else {
        return None;
    };
    if (group, config) != (i64::from(group_id.0), i64::from(config_id.0)) {
        return None;
    }

    let foods = content.param_str.trim();
    let listed = |food: &str| food.trim().parse() == Ok(item_id.0);
    let counts = foods.is_empty() || foods.split(',').any(listed);
    counts.then_some(Step::Add(1))
}

/// Official `isParamMatch`: the learned recipe is listed and every listed one is learned.
pub(super) fn unlocked_recipe(
    cx: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let ContentEvent::World(QuestTrigger::RecipeUnlocked { recipe_id }) = *event else {
        return None;
    };
    let listed = recipe_ids(content)?;
    if !listed.contains(&recipe_id) {
        return None;
    }

    let all_learned = learned(cx, &listed)?.into_iter().all(|learned| learned);
    all_learned.then_some(Step::Set(1))
}

/// Official `refreshProgress`: 1 once every listed recipe is learned, untouched before.
pub(super) fn unlocked_recipe_now(cx: &ContentCx, content: &QuestContent) -> Option<u32> {
    let listed = recipe_ids(content)?;
    let all_learned = learned(cx, &listed)?.into_iter().all(|learned| learned);
    all_learned.then_some(1)
}

/// Official `isParamMatch` never matches it; only the refresh moves it.
pub(super) fn not_unlocked_recipe(
    _: &ContentCx,
    _: &QuestContent,
    _: &ContentEvent,
) -> Option<Step> {
    None
}

/// Official `refreshProgress`: 1 while no listed recipe is learned, untouched after.
pub(super) fn not_unlocked_recipe_now(cx: &ContentCx, content: &QuestContent) -> Option<u32> {
    let listed = recipe_ids(content)?;
    let none_learned = learned(cx, &listed)?.into_iter().all(|learned| !learned);
    none_learned.then_some(1)
}

/// Official `rewriteQuestContent`'s `param_str` list; official refuses to load a bad one.
fn recipe_ids(content: &QuestContent) -> Option<Vec<u32>> {
    content
        .param_str
        .split(',')
        .map(|id| id.trim().parse().ok())
        .collect()
}

fn learned(cx: &ContentCx, recipes: &[u32]) -> Option<Vec<bool>> {
    let read = WorldReads::of(cx.world).recipe_unlocked;
    recipes
        .iter()
        .map(|&recipe| read(cx.world, cx.player, recipe))
        .collect()
}

#[cfg(test)]
mod tests {
    use open_shen_ecs::prelude::*;
    use open_shen_resources::QuestContentType;
    use open_shen_types::{ConfigId, GroupId, ItemId};

    use super::*;
    use crate::testing::{Harness, MAIN, QUEST, content};

    fn cx(harness: &Harness) -> ContentCx<'_> {
        ContentCx {
            world: &harness.world,
            player: harness.player,
            quest: QUEST,
            main: MAIN,
            start_game_minutes: 0,
        }
    }

    fn listing(kind: QuestContentType, recipes: &str) -> QuestContent {
        QuestContent {
            param_str: recipes.into(),
            ..content(kind, &[])
        }
    }

    fn learning(harness: &mut Harness, read: fn(&World, Entity, u32) -> Option<bool>) {
        harness.world.insert_resource(WorldReads {
            recipe_unlocked: read,
            ..WorldReads::default()
        });
    }

    fn recipe_learned(recipe_id: u32) -> ContentEvent {
        ContentEvent::World(QuestTrigger::RecipeUnlocked { recipe_id })
    }

    #[test]
    fn unlocked_recipe_steps_once_every_listed_recipe_is_learned() {
        let mut harness = Harness::new();
        learning(&mut harness, |_, _, recipe| {
            Some([3107, 2105, 2102].contains(&recipe))
        });
        let three = listing(QuestContentType::UnlockedRecipe, "3107,2105,2102");

        let step = unlocked_recipe(&cx(&harness), &three, &recipe_learned(2102));

        assert_eq!(step, Some(Step::Set(1)));
    }

    #[test]
    fn unlocked_recipe_waits_for_the_rest_of_its_list() {
        let mut harness = Harness::new();
        learning(&mut harness, |_, _, recipe| Some(recipe == 3107));
        let three = listing(QuestContentType::UnlockedRecipe, "3107,2105,2102");

        assert_eq!(
            unlocked_recipe(&cx(&harness), &three, &recipe_learned(3107)),
            None
        );
    }

    #[test]
    fn unlocked_recipe_ignores_a_recipe_off_its_list() {
        let mut harness = Harness::new();
        learning(&mut harness, |_, _, _| Some(true));
        let two = listing(QuestContentType::UnlockedRecipe, "2703,1701");

        assert_eq!(
            unlocked_recipe(&cx(&harness), &two, &recipe_learned(3701)),
            None
        );
    }

    #[test]
    fn unlocked_recipe_refreshes_to_1_only_with_every_listed_recipe_learned() {
        let mut harness = Harness::new();
        learning(&mut harness, |_, _, recipe| {
            Some([2703, 1701].contains(&recipe))
        });
        let two = listing(QuestContentType::UnlockedRecipe, "2703,1701");
        let three = listing(QuestContentType::UnlockedRecipe, "2703,1701,3701");

        assert_eq!(unlocked_recipe_now(&cx(&harness), &two), Some(1));
        assert_eq!(unlocked_recipe_now(&cx(&harness), &three), None);
    }

    #[test]
    fn not_unlocked_recipe_refreshes_to_1_only_while_none_is_learned() {
        let mut harness = Harness::new();
        learning(&mut harness, |_, _, recipe| Some(recipe == 2105));
        let locked = listing(QuestContentType::NotUnlockedRecipe, "3107");
        let mixed = listing(QuestContentType::NotUnlockedRecipe, "3107,2105");
        let cx = cx(&harness);

        assert_eq!(not_unlocked_recipe_now(&cx, &locked), Some(1));
        assert_eq!(not_unlocked_recipe_now(&cx, &mixed), None);
        assert_eq!(
            not_unlocked_recipe(&cx, &locked, &recipe_learned(3107)),
            None
        );
    }

    #[test]
    fn recipe_contents_stay_put_until_the_read_is_installed() {
        let harness = Harness::new();
        let unlocked = listing(QuestContentType::UnlockedRecipe, "3701");
        let not_unlocked = listing(QuestContentType::NotUnlockedRecipe, "3701");
        let cx = cx(&harness);

        assert_eq!(unlocked_recipe(&cx, &unlocked, &recipe_learned(3701)), None);
        assert_eq!(unlocked_recipe_now(&cx, &unlocked), None);
        assert_eq!(not_unlocked_recipe_now(&cx, &not_unlocked), None);
    }

    #[test]
    fn a_malformed_recipe_list_moves_nothing() {
        let mut harness = Harness::new();
        learning(&mut harness, |_, _, _| Some(false));
        let cx = cx(&harness);

        for recipes in ["", "3107,", "3107;2105", "3107,x"] {
            let unlocked = listing(QuestContentType::UnlockedRecipe, recipes);
            let not_unlocked = listing(QuestContentType::NotUnlockedRecipe, recipes);
            assert_eq!(unlocked_recipe_now(&cx, &unlocked), None, "{recipes:?}");
            assert_eq!(
                not_unlocked_recipe_now(&cx, &not_unlocked),
                None,
                "{recipes:?}"
            );
        }
    }

    #[test]
    fn a_dish_cooked_at_its_pot_counts_when_any_dish_or_a_listed_one_does() {
        let harness = Harness::new();
        let at_pot = |foods: &str| QuestContent {
            param_str: foods.into(),
            ..content(QuestContentType::FinishAnyFoodCook, &[133601030, 30001])
        };
        let (any, listed) = (at_pot(""), at_pot("108880,108881"));
        let cooked = |config, item| {
            ContentEvent::World(QuestTrigger::FoodCooked {
                group_id: GroupId(133601030),
                config_id: ConfigId(config),
                item_id: ItemId(item),
            })
        };

        let step = |content, event| finish_any_food_cook(&cx(&harness), content, &event);
        assert_eq!(step(&any, cooked(30001, 108895)), Some(Step::Add(1)));
        assert_eq!(step(&listed, cooked(30001, 108881)), Some(Step::Add(1)));
        assert_eq!(step(&listed, cooked(30001, 108895)), None);
        assert_eq!(step(&any, cooked(30002, 108880)), None);
    }
}
