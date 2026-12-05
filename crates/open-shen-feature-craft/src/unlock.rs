//! Recipe, forge and combine unlocks from used items, as official `internalUseItem` runs them.

use open_shen_ecs::prelude::*;
use open_shen_ecs::world::WorldInit;
use open_shen_player_core::item::claim_use_op;
use open_shen_proto::Command;
use open_shen_proto::game::{
    CombineFormulaDataNotify, CookRecipeData, CookRecipeDataNotify, ForgeFormulaDataNotify,
    MarkNewNotify, MarkNewType,
};
use open_shen_resources::{CombineUnlockMethod, ForgeUnlockMethod, ItemUseOp};
use open_shen_types::ItemId;
use tracing::{debug, warn};

use crate::combine::UnlockedCombines;
use crate::cook::{self, Cooking, RecipeUnlocked};
use crate::forge::ForgeQueues;
use crate::watchers;

const OPS: [ItemUseOp; 3] = [
    ItemUseOp::UnlockCookRecipe,
    ItemUseOp::UnlockForge,
    ItemUseOp::UnlockCombine,
];

pub(crate) fn claim_ops(world: &mut World, _: &WorldInit) {
    for op in OPS {
        claim_use_op(world, op);
    }
}

/// The item is already used, so a bad param or a known id only logs, as official.
pub(crate) fn on_item_used(world: &mut World, player: Entity, item: ItemId) {
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.item().materials.get(item) else {
        return;
    };

    for item_use in &row.item_use {
        let unlock = match item_use.use_op {
            ItemUseOp::UnlockCookRecipe => unlock_recipe,
            ItemUseOp::UnlockForge => unlock_forge,
            ItemUseOp::UnlockCombine => unlock_combine,
            _ => continue,
        };
        let param = item_use.use_param.first();
        let Some(id) = param.and_then(|param| param.trim().parse().ok()) else {
            warn!("item {item} names no unlock id: {param:?}");
            continue;
        };
        unlock(world, player, id);
    }
}

/// Official `PlayerCookComp::unlockRecipe`.
pub(crate) fn unlock_recipe(world: &mut World, player: Entity, recipe_id: u32) {
    let data = world.resource::<GameData>().0.clone();
    let Some(recipe) = data.craft().recipes.get(recipe_id) else {
        return warn!("unlock of unknown recipe {recipe_id} skipped");
    };
    if cook::is_unlocked(world, player, recipe) {
        return debug!("recipe {recipe_id} already unlocked");
    }

    let mut entity = world.entity_mut(player);
    let mut cooking = entity.entry::<Cooking>().or_default().into_mut();
    cooking.recipes.insert(recipe_id, 0);

    watchers::recipe_unlocked(world, player);
    if let Some(&PlayerUid(uid)) = world.get::<PlayerUid>(player) {
        emit(world, RecipeUnlocked { uid, recipe_id });
    }

    let recipe_data = CookRecipeData {
        recipe_id,
        ..CookRecipeData::default()
    };
    let notify = CookRecipeDataNotify {
        recipe_data: Some(recipe_data),
        ..CookRecipeDataNotify::default()
    };
    send_to(world, player, notify);
}

/// Official `unlockForgeByFormula`: only a stored forge counts as unlocked here.
pub(crate) fn unlock_forge(world: &mut World, player: Entity, forge_id: u32) {
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.craft().forges.get(forge_id) else {
        return warn!("unlock of unknown forge {forge_id} skipped");
    };
    if row
        .unlock_method
        .is_some_and(|method| method != ForgeUnlockMethod::Formula)
    {
        return warn!("forge {forge_id} can not be unlocked by formula");
    }

    let mut entity = world.entity_mut(player);
    let mut queues = entity.entry::<ForgeQueues>().or_default().into_mut();
    if !queues.unlocked.insert(forge_id) {
        return debug!("forge {forge_id} already unlocked");
    }

    let formula = ForgeFormulaDataNotify {
        forge_id,
        is_locked: false,
        ..ForgeFormulaDataNotify::default()
    };
    send_to(world, player, formula);
    send_to(world, player, mark_new(MarkNewType::FORGE, forge_id));
    watchers::forge_unlocked(world, player);
}

/// Official `unlockCombineByFormula`: only a stored combine counts as unlocked here.
pub(crate) fn unlock_combine(world: &mut World, player: Entity, combine_id: u32) {
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.craft().combines.get(combine_id) else {
        return warn!("unlock of unknown combine {combine_id} skipped");
    };
    if row
        .unlock_method
        .is_some_and(|method| method != CombineUnlockMethod::Formula)
    {
        return warn!("combine {combine_id} can not be unlocked by formula");
    }

    let mut entity = world.entity_mut(player);
    let mut unlocked = entity.entry::<UnlockedCombines>().or_default().into_mut();
    if !unlocked.0.insert(combine_id) {
        return debug!("combine {combine_id} already unlocked");
    }

    let formula = CombineFormulaDataNotify {
        combine_id,
        is_locked: false,
        ..CombineFormulaDataNotify::default()
    };
    send_to(world, player, formula);
    send_to(world, player, mark_new(MarkNewType::COMBINE, combine_id));
}

pub(crate) fn mark_new(mark_new_type: MarkNewType, id: u32) -> MarkNewNotify {
    MarkNewNotify {
        id_list: vec![id],
        mark_new_type: mark_new_type.0 as u32,
        ..MarkNewNotify::default()
    }
}

pub(crate) fn send_to<M: Command>(world: &mut World, player: Entity, message: M) {
    if let Some(&PlayerUid(uid)) = world.get::<PlayerUid>(player) {
        send(world, Recipient::Player(uid), message);
    }
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::item::{self, ItemStacks, UseTargets};
    use open_shen_resources::WatcherTriggerType;

    use super::*;
    use crate::testing::*;

    fn use_item(harness: &mut Harness, item_id: ItemId) {
        let player = harness.player;
        let guid = harness
            .world
            .get::<ItemStacks>(player)
            .and_then(|stacks| stacks.stack(item_id))
            .unwrap()
            .guid;
        let targets = UseTargets::default();

        let plan =
            item::check_use(&mut harness.world, player, guid, 1, 0, &targets, Ok(())).unwrap();
        item::consume(&mut harness.world, plan);
        harness.settle();
    }

    #[test]
    fn using_a_recipe_item_unlocks_its_recipe_at_zero_proficiency() {
        let mut harness = Harness::new();
        harness.give(RECIPE_SCROLL, 1);

        use_item(&mut harness, RECIPE_SCROLL);

        let cooking = harness.world.get::<Cooking>(harness.player).unwrap();
        assert_eq!(cooking.recipes.get(&LOCKED_RECIPE), Some(&0));
        assert_eq!(harness.count(RECIPE_SCROLL), 0);
        let notifies = harness.sent_of::<CookRecipeDataNotify>();
        assert_eq!(notifies.len(), 1);
        let data = notifies[0].recipe_data.clone().unwrap();
        assert_eq!((data.recipe_id, data.proficiency), (LOCKED_RECIPE, 0));
    }

    #[test]
    fn an_unlocked_recipe_keeps_its_proficiency_and_sends_nothing() {
        let mut harness = Harness::new();
        harness.set_proficiency(LOCKED_RECIPE, 2);

        unlock_recipe(&mut harness.world, harness.player, LOCKED_RECIPE);
        unlock_recipe(&mut harness.world, harness.player, RECIPE);

        let cooking = harness.world.get::<Cooking>(harness.player).unwrap();
        assert_eq!(cooking.recipes.get(&LOCKED_RECIPE), Some(&2));
        assert!(!cooking.recipes.contains_key(&RECIPE));
        assert!(harness.sent_of::<CookRecipeDataNotify>().is_empty());
    }

    #[test]
    fn a_forge_formula_unlocks_its_forge_once_with_the_formula_and_mark_new_notifies() {
        let mut harness = Harness::new();
        harness.give(FORGE_FORMULA, 2);

        use_item(&mut harness, FORGE_FORMULA);
        let formulas = harness.sent_of::<ForgeFormulaDataNotify>();
        use_item(&mut harness, FORGE_FORMULA);
        let again = harness.sent_of::<ForgeFormulaDataNotify>();

        let queues = harness.world.get::<ForgeQueues>(harness.player).unwrap();
        assert!(queues.unlocked.contains(&LOCKED_FORGE));
        let formula = ForgeFormulaDataNotify {
            forge_id: LOCKED_FORGE,
            is_locked: false,
            ..ForgeFormulaDataNotify::default()
        };
        assert_eq!(formulas, [formula]);
        assert!(again.is_empty());
    }

    #[test]
    fn a_forge_unlock_marks_the_forge_new() {
        let mut harness = Harness::new();

        unlock_forge(&mut harness.world, harness.player, LOCKED_FORGE);

        let marks = harness.sent_of::<MarkNewNotify>();
        let expected = MarkNewNotify {
            id_list: vec![LOCKED_FORGE],
            mark_new_type: 2,
            ..MarkNewNotify::default()
        };
        assert_eq!(marks, [expected]);
    }

    #[test]
    fn a_combine_formula_unlocks_its_combine_with_the_formula_and_mark_new_notifies() {
        let mut harness = Harness::new();
        harness.give(COMBINE_FORMULA, 1);

        use_item(&mut harness, COMBINE_FORMULA);

        let unlocked = harness
            .world
            .get::<UnlockedCombines>(harness.player)
            .unwrap();
        assert!(unlocked.0.contains(&LOCKED_COMBINE));
        let sent = harness.sent();
        let formula = CombineFormulaDataNotify {
            combine_id: LOCKED_COMBINE,
            is_locked: false,
            ..CombineFormulaDataNotify::default()
        };
        let formulas: Vec<_> = sent
            .iter()
            .filter_map(|packet| CombineFormulaDataNotify::try_from(packet.clone()).ok())
            .collect();
        let marks: Vec<_> = sent
            .into_iter()
            .filter_map(|packet| MarkNewNotify::try_from(packet).ok())
            .collect();
        let mark = MarkNewNotify {
            id_list: vec![LOCKED_COMBINE],
            mark_new_type: 1,
            ..MarkNewNotify::default()
        };
        assert_eq!(formulas, [formula]);
        assert_eq!(marks, [mark]);
    }

    #[test]
    fn an_item_naming_an_unknown_row_unlocks_nothing() {
        let mut harness = Harness::new();

        unlock_recipe(&mut harness.world, harness.player, 4242);
        unlock_forge(&mut harness.world, harness.player, 4242);
        unlock_combine(&mut harness.world, harness.player, 4242);

        assert!(
            harness
                .world
                .get::<UnlockedCombines>(harness.player)
                .is_none_or(|unlocked| unlocked.0.is_empty())
        );
        assert!(
            harness
                .world
                .get::<ForgeQueues>(harness.player)
                .is_none_or(|queues| queues.unlocked.is_empty())
        );
        assert!(
            harness
                .world
                .get::<Cooking>(harness.player)
                .is_none_or(|cooking| cooking.recipes.is_empty())
        );
        assert!(harness.sent().is_empty());
    }

    #[test]
    fn a_formula_unlocks_no_forge_or_combine_whose_method_is_not_formula() {
        let mut harness = Harness::new();

        unlock_forge(&mut harness.world, harness.player, FORGE);
        unlock_combine(&mut harness.world, harness.player, COMBINE);

        assert!(
            harness
                .world
                .get::<ForgeQueues>(harness.player)
                .is_none_or(|queues| queues.unlocked.is_empty())
        );
        assert!(
            harness
                .world
                .get::<UnlockedCombines>(harness.player)
                .is_none_or(|unlocked| unlocked.0.is_empty())
        );
        assert!(harness.sent().is_empty());
    }

    #[test]
    fn a_row_without_the_seeded_method_still_unlocks_by_formula() {
        let mut harness = Harness::new();

        unlock_forge(&mut harness.world, harness.player, HIGH_FORGE);
        unlock_combine(&mut harness.world, harness.player, CONVERT);

        let queues = harness.world.get::<ForgeQueues>(harness.player).unwrap();
        assert!(queues.unlocked.contains(&HIGH_FORGE));
        let unlocked = harness
            .world
            .get::<UnlockedCombines>(harness.player)
            .unwrap();
        assert!(unlocked.0.contains(&CONVERT));
    }

    #[test]
    fn a_learned_recipe_counts_toward_unlock_recipe() {
        let mut harness = Harness::new();
        harness.give(RECIPE_SCROLL, 1);
        let watcher = harness.watch(1, WatcherTriggerType::UnlockRecipe, ["", ""]);
        let before = harness.watched(watcher);

        use_item(&mut harness, RECIPE_SCROLL);

        assert_eq!(harness.watched(watcher), before + 1);
    }

    #[test]
    fn a_specific_recipe_watcher_counts_its_listed_recipes_unlocked() {
        let mut harness = Harness::new();
        harness.give(RECIPE_SCROLL, 1);
        let listed = format!("{RECIPE};{LOCKED_RECIPE}");
        let kind = WatcherTriggerType::UnlockSpecificRecipeOr;
        let watcher = harness.watch(1, kind, [listed.as_str(), ""]);
        let before = harness.watched(watcher);

        use_item(&mut harness, RECIPE_SCROLL);

        assert_eq!((before, harness.watched(watcher)), (1, 2));
    }

    #[test]
    fn a_specific_forge_watcher_counts_its_listed_forges_unlocked() {
        let mut harness = Harness::new();
        harness.give(FORGE_FORMULA, 1);
        let listed = format!("{FORGE};{LOCKED_FORGE}");
        let kind = WatcherTriggerType::UnlockSpecificForgeOr;
        let watcher = harness.watch(1, kind, [listed.as_str(), ""]);
        let before = harness.watched(watcher);

        use_item(&mut harness, FORGE_FORMULA);

        assert_eq!((before, harness.watched(watcher)), (1, 2));
    }

    #[test]
    fn a_learned_recipe_is_published_for_the_quests() {
        let mut harness = Harness::new();
        harness.give(RECIPE_SCROLL, 1);

        use_item(&mut harness, RECIPE_SCROLL);

        let published = harness.world.resource::<Published>();
        let learned = RecipeUnlocked {
            uid: UID,
            recipe_id: LOCKED_RECIPE,
        };
        assert_eq!(published.0, [learned]);
    }
}
