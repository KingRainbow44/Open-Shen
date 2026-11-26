//! Crafting reported to player-watcher, as official `PlayerWatcherComp`'s craft triggers.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_player_watcher::table::{Cx, id_set};
use open_shen_player_watcher::{Step, WatcherConfig, report_with, set_leaf_refresh};
use open_shen_resources::{CookRecipeRow, ResourcePack, Table, WatcherTriggerType};
use open_shen_types::ItemCount;

use crate::cook::Cooking;
use crate::forge;

/// Official `PlayerCookEvent`: the answered quality, 3 for an auto cook.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct CookReport {
    pub quality: u32,
    pub count: u32,
}

/// Official `PlayerForgeEvent`: the items taken and the rank of each weapon among the output.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ForgeReport {
    pub count: u32,
    pub weapon_ranks: Vec<u32>,
}

impl ForgeReport {
    pub(crate) fn new(data: &ResourcePack, count: u32, output: &[ItemCount]) -> Self {
        let weapons = &data.weapon().weapons;
        let weapon_ranks = output
            .iter()
            .filter(|line| line.count > 0)
            .filter_map(|line| weapons.get(line.item))
            .map(|weapon| weapon.rank_level)
            .collect();
        Self {
            count,
            weapon_ranks,
        }
    }
}

/// Official `PlayerCombineEvent`, converts included.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct CombineReport {
    pub count: u32,
    pub combine_type: u32,
}

/// The refreshable leaves: recipes learned or mastered before the watcher count on add.
pub(crate) fn install_refreshes(world: &mut World) {
    set_leaf_refresh(world, WatcherTriggerType::UnlockRecipe, unlock_recipe_now);
    set_leaf_refresh(
        world,
        WatcherTriggerType::UnlockSpecificRecipeOr,
        unlock_specific_recipe_now,
    );
    set_leaf_refresh(world, WatcherTriggerType::SkilledAtRecipe, skilled_now);
    set_leaf_refresh(
        world,
        WatcherTriggerType::UnlockSpecificForgeOr,
        unlock_specific_forge_now,
    );
}

pub(crate) fn cooked(world: &mut World, player: Entity, report: &CookReport) {
    report_with(world, player, WatcherTriggerType::DoCook, report, do_cook);
}

/// Official `triggerSkilledAtRecipe`, once a recipe reaches its max proficiency.
pub(crate) fn skilled(world: &mut World, player: Entity) {
    let maxed = cooking(world, player).maxed(recipes(world));
    report_with(
        world,
        player,
        WatcherTriggerType::SkilledAtRecipe,
        &maxed,
        raise_to,
    );
}

pub(crate) fn compounded(world: &mut World, player: Entity) {
    report_with(world, player, WatcherTriggerType::DoCompound, &(), add_one);
}

pub(crate) fn forged(world: &mut World, player: Entity, report: &ForgeReport) {
    report_with(
        world,
        player,
        WatcherTriggerType::DoForge,
        &report.count,
        add_count,
    );
    report_with(
        world,
        player,
        WatcherTriggerType::ForgeWeapon,
        report,
        forge_weapon,
    );
}

pub(crate) fn combined(world: &mut World, player: Entity, report: &CombineReport) {
    report_with(world, player, WatcherTriggerType::DoCombine, &(), add_one);
    report_with(
        world,
        player,
        WatcherTriggerType::CombineItem,
        report,
        combine_item,
    );
}

/// Official `UnlockRecipeEvent`, after the recipe is stored.
pub(crate) fn recipe_unlocked(world: &mut World, player: Entity) {
    let kind = WatcherTriggerType::UnlockRecipe;
    report_with(world, player, kind, &(), add_one);

    let unlocked = cooking(world, player).unlocked(recipes(world));
    let kind = WatcherTriggerType::UnlockSpecificRecipeOr;
    report_with(world, player, kind, &unlocked, listed_unlocked);
}

/// Official `triggerUnlockForge`, after the forge is stored.
pub(crate) fn forge_unlocked(world: &mut World, player: Entity) {
    let unlocked = unlocked_forges(world, player);
    let kind = WatcherTriggerType::UnlockSpecificForgeOr;
    report_with(world, player, kind, &unlocked, listed_unlocked);
}

/// A player who never learned or cooked anything holds no `Cooking` yet.
static NOTHING_STORED: Cooking = Cooking {
    grade: 0,
    recipes: BTreeMap::new(),
};

fn cooking(world: &World, player: Entity) -> &Cooking {
    world.get::<Cooking>(player).unwrap_or(&NOTHING_STORED)
}

fn recipes(world: &World) -> &Table<CookRecipeRow> {
    &world.resource::<GameData>().0.craft().recipes
}

/// Official `isForgeUnlocked` over every row; no 3.4 forge row unlocks by quest.
fn unlocked_forges(world: &World, player: Entity) -> BTreeSet<u32> {
    let forges = &world.resource::<GameData>().0.craft().forges;
    forges
        .iter()
        .filter(|row| forge::is_unlocked(world, player, row))
        .map(|row| row.id)
        .collect()
}

fn add_one(_: &WatcherConfig, _: &()) -> Option<Step> {
    Some(Step::Add(1))
}

fn add_count(_: &WatcherConfig, &count: &u32) -> Option<Step> {
    Some(Step::Add(count))
}

/// Official `tryCorrectProgress`, run only when the count is larger.
fn raise_to(_: &WatcherConfig, &count: &u32) -> Option<Step> {
    Some(Step::Max(count))
}

/// Official `DoCookWatcher`: param 0 the quality, param 1 non-zero to count cooks below it.
fn do_cook(config: &WatcherConfig, cooked: &CookReport) -> Option<Step> {
    let quality = config.param(0).unwrap_or(0);
    let below = config.param(1).unwrap_or(0) != 0;
    let counts = if below {
        cooked.quality < quality
    } else {
        cooked.quality >= quality
    };
    counts.then_some(Step::Add(cooked.count))
}

/// Official `ForgeWeaponWatcher`: one weapon of param 0's rank counts the whole take.
fn forge_weapon(config: &WatcherConfig, forged: &ForgeReport) -> Option<Step> {
    let rank = config.param(0).unwrap_or(0);
    let holds = forged.weapon_ranks.contains(&rank);
    holds.then_some(Step::Add(forged.count))
}

/// Official `CombineItemCountWatcher`: param 0 the combine type.
fn combine_item(config: &WatcherConfig, combined: &CombineReport) -> Option<Step> {
    let matches = config.param(0).unwrap_or(0) == combined.combine_type;
    matches.then_some(Step::Add(combined.count))
}

/// Official `UnlockSpecificRecipeOrWatcher` and its forge twin: how many listed ids are unlocked.
fn listed_unlocked(config: &WatcherConfig, unlocked: &BTreeSet<u32>) -> Option<Step> {
    let listed: BTreeSet<u32> = id_set(config, 0).into_iter().collect();
    let count = listed.intersection(unlocked).count();
    Some(Step::Set(count as u32))
}

/// Official `UnlockRecipeWatcher::refreshProgressImpl`: every recipe known, defaults included.
fn unlock_recipe_now(cx: &Cx, _: &WatcherConfig) -> Option<Step> {
    let unlocked = cooking(cx.world, cx.player).unlocked(recipes(cx.world));
    Some(Step::Max(unlocked.len() as u32))
}

fn unlock_specific_recipe_now(cx: &Cx, config: &WatcherConfig) -> Option<Step> {
    let unlocked = cooking(cx.world, cx.player).unlocked(recipes(cx.world));
    listed_unlocked(config, &unlocked)
}

fn unlock_specific_forge_now(cx: &Cx, config: &WatcherConfig) -> Option<Step> {
    listed_unlocked(config, &unlocked_forges(cx.world, cx.player))
}

/// Official `SkilledAtRecipeWatcher::refreshProgressImpl`.
fn skilled_now(cx: &Cx, _: &WatcherConfig) -> Option<Step> {
    let maxed = cooking(cx.world, cx.player).maxed(recipes(cx.world));
    Some(Step::Max(maxed))
}

#[cfg(test)]
mod tests {
    use open_shen_resources::TypeName;

    use super::*;
    use crate::testing::*;

    fn config(kind: WatcherTriggerType, params: [&str; 2]) -> WatcherConfig {
        WatcherConfig {
            trigger: TypeName::Known(kind),
            params: [params[0], params[1], "", "", ""].map(Box::from),
            progress: 1,
        }
    }

    fn cook_report(quality: u32) -> CookReport {
        CookReport { quality, count: 4 }
    }

    #[test]
    fn do_cook_counts_cooks_at_or_above_its_quality() {
        let normal = config(WatcherTriggerType::DoCook, ["2", ""]);

        assert_eq!(do_cook(&normal, &cook_report(3)), Some(Step::Add(4)));
        assert_eq!(do_cook(&normal, &cook_report(2)), Some(Step::Add(4)));
        assert_eq!(do_cook(&normal, &cook_report(1)), None);
    }

    #[test]
    fn do_cook_with_its_below_flag_counts_only_cooks_under_its_quality() {
        let suspicious = config(WatcherTriggerType::DoCook, ["2", "1"]);

        assert_eq!(do_cook(&suspicious, &cook_report(1)), Some(Step::Add(4)));
        assert_eq!(do_cook(&suspicious, &cook_report(2)), None);
    }

    #[test]
    fn forge_weapon_counts_a_take_holding_a_weapon_of_its_rank() {
        let four_star = config(WatcherTriggerType::ForgeWeapon, ["4", ""]);
        let forged = |weapon_ranks: Vec<u32>| ForgeReport {
            count: 2,
            weapon_ranks,
        };

        assert_eq!(
            forge_weapon(&four_star, &forged(vec![3, 4])),
            Some(Step::Add(2))
        );
        assert_eq!(forge_weapon(&four_star, &forged(vec![3])), None);
        assert_eq!(forge_weapon(&four_star, &forged(Vec::new())), None);
    }

    #[test]
    fn combine_item_counts_only_its_combine_type() {
        let type_8 = config(WatcherTriggerType::CombineItem, ["8", ""]);
        let combined = |combine_type| CombineReport {
            count: 5,
            combine_type,
        };

        assert_eq!(combine_item(&type_8, &combined(8)), Some(Step::Add(5)));
        assert_eq!(combine_item(&type_8, &combined(7)), None);
    }

    #[test]
    fn an_unlock_recipe_watcher_added_late_counts_default_and_learned_recipes() {
        let mut harness = Harness::new();
        harness.set_proficiency(LOCKED_RECIPE, 0);

        let watcher = harness.watch(1, WatcherTriggerType::UnlockRecipe, ["", ""]);

        assert_eq!(harness.watched(watcher), 3);
    }

    #[test]
    fn a_skilled_at_recipe_watcher_added_late_counts_only_maxed_recipes() {
        let mut harness = Harness::new();
        harness.set_proficiency(RECIPE, RECIPE_MAX_PROFICIENCY);
        harness.set_proficiency(SPECIALTY_RECIPE, RECIPE_MAX_PROFICIENCY - 1);
        harness.set_proficiency(999, 100);

        let watcher = harness.watch(1, WatcherTriggerType::SkilledAtRecipe, ["", ""]);

        assert_eq!(harness.watched(watcher), 1);
    }
}
