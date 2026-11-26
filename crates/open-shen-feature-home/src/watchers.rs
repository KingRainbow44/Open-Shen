//! This crate's watcher triggers, as the 3.4 `PlayerWatcherComp::trigger*` calls name them.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_player_core::scene_progress::ObtainedWoodTypes;
use open_shen_player_watcher::table::{Cx, id_set};
use open_shen_player_watcher::{Step, WatcherConfig, report_with, set_leaf_refresh};
use open_shen_resources::{HomeTables, WatcherTriggerType};
use open_shen_types::{AvatarId, ItemId};

use crate::snapshot::HomeSnapshot;

use WatcherTriggerType as T;

/// Official `getFurnitureCountByType(0)`: every placed piece, typed or not.
const EVERY_TYPE: u32 = 0;

/// What the arrangement watchers read: the snapshot, with pieces counted by furniture type.
struct Layout {
    comfort_level: u32,
    arranged_suites: u32,
    module_comfort: Vec<u32>,
    by_item: BTreeMap<ItemId, u32>,
    by_type: BTreeMap<u32, u32>,
}

impl Layout {
    fn of(world: &World, owner: Entity) -> Self {
        let data = world.resource::<GameData>().0.clone();
        let home = data.home();
        let snapshot = HomeSnapshot::of(world, owner);

        let mut by_type = BTreeMap::new();
        for (&item, &count) in &snapshot.furniture_counts {
            if let Some(furniture_type) = first_type(home, item) {
                *by_type.entry(furniture_type).or_default() += count;
            }
            *by_type.entry(EVERY_TYPE).or_default() += count;
        }

        Self {
            comfort_level: comfort_level(home, snapshot.max_comfort()),
            arranged_suites: u32::try_from(snapshot.arranged_suites.len()).unwrap_or(u32::MAX),
            module_comfort: snapshot.comfort.values().copied().collect(),
            by_item: snapshot.furniture_counts,
            by_type,
        }
    }
}

/// Official `getFurnitureType`: the first non-zero `furnType`.
fn first_type(home: &HomeTables, item: ItemId) -> Option<u32> {
    let row = home.furniture.get(item)?;
    row.furn_types
        .iter()
        .copied()
        .find(|&furniture_type| furniture_type != 0)
}

/// Official `getComfortLevelByValue`: the highest level whose comfort is reached, else 0.
fn comfort_level(home: &HomeTables, comfort: u32) -> u32 {
    let reached = home
        .comfort_levels
        .iter()
        .filter(|row| row.comfort <= comfort);
    reached
        .max_by_key(|row| row.comfort)
        .map_or(0, |row| row.level_id)
}

/// Official `refreshProgressImpl` of the layout watchers, so a save before the add counts.
pub(crate) fn install_refreshes(world: &mut World) {
    set_leaf_refresh(world, T::HomeComfortLevel, comfort_reached_now);
    set_leaf_refresh(world, T::FurnitureSuiteType, suites_arranged_now);
    set_leaf_refresh(world, T::ArrangementFurnitureCount, most_of_types_now);
    set_leaf_refresh(world, T::HomeModuleComfortValue, realms_at_comfort_now);
    set_leaf_refresh(world, T::ArrangementFurniture, placed_of_items_now);
    set_leaf_refresh(world, T::ObtainWoodType, wood_types_now);
}

/// Official `triggerArrangementFurniture`, after a save; each watcher recounts the snapshot.
pub(crate) fn arrangement_saved(world: &mut World, owner: Entity) {
    let layout = Layout::of(world, owner);
    report_with(world, owner, T::HomeComfortLevel, &layout, comfort_reached);
    report_with(
        world,
        owner,
        T::FurnitureSuiteType,
        &layout,
        suites_arranged,
    );
    report_with(
        world,
        owner,
        T::ArrangementFurnitureCount,
        &layout,
        most_of_types,
    );
    report_with(
        world,
        owner,
        T::HomeModuleComfortValue,
        &layout,
        realms_at_comfort,
    );
    report_with(
        world,
        owner,
        T::ArrangementFurniture,
        &layout,
        placed_of_items,
    );
}

/// Official `homeAvatarShownIn`: `HomeAvatarShowInWatcher` and `HomeAvatarInCountWatcher`.
pub(crate) fn companions_shown(world: &mut World, owner: Entity) {
    let deployed = HomeSnapshot::of(world, owner).deployed;
    let shown: BTreeSet<AvatarId> = deployed.into_iter().collect();
    for avatar in shown {
        report_with(world, owner, T::HomeAvatarIn, &avatar, of_avatar);
        report_with(world, owner, T::HomeAvatarInCount, &1, add);
    }
}

/// Official `HomeEnterSelfHomeWatcher`; 032 calls it on the owner's entry into the home world.
pub fn self_home_entered(world: &mut World, player: Entity) {
    report_with(world, player, T::EnterSelfHome, &1, add);
}

/// Official `HomeEnterHomeRoomWatcher`; 032 calls it on each entry into any home's room.
pub fn home_room_entered(world: &mut World, player: Entity) {
    report_with(world, player, T::HomeEnterRoom, &1, add);
}

/// Official `HomeUnlockFurnitureWatcher`: progress follows the unlocked formula count.
pub(crate) fn formulas_unlocked(world: &mut World, player: Entity, count: u32) {
    report_with(world, player, T::UnlockFurnitureCount, &count, at_least);
}

/// Official `HomeUnlockBgmCountWatcher`: progress follows the unlocked music count.
pub(crate) fn bgms_unlocked(world: &mut World, player: Entity, count: u32) {
    report_with(world, player, T::HomeUnlockBgmCount, &count, at_least);
}

/// Official `HomeFurnitureMakeWatcher`: every collected craft.
pub(crate) fn furniture_made(world: &mut World, player: Entity) {
    report_with(world, player, T::FurnitureMake, &1, add);
}

/// Official `HomeLevelWatcher`: once per level up that reaches the watcher's level.
pub(crate) fn level_reached(world: &mut World, player: Entity, level: u32) {
    report_with(world, player, T::HomeLevel, &level, reached);
}

/// Official `HomeCoinWatcher`: every realm currency obtained, from any source.
pub(crate) fn coin_obtained(world: &mut World, player: Entity, count: u32) {
    report_with(world, player, T::HomeCoin, &count, add);
}

/// Official `HomeAvatarTalkWatcher` and `HomeAvatarAllTalkWatcher`, on a new talk only.
pub(crate) fn talk_finished(world: &mut World, player: Entity, avatar: AvatarId) {
    report_with(
        world,
        player,
        T::HomeAvatarTalkFinishCount,
        &avatar,
        of_avatar,
    );
    report_with(world, player, T::HomeAvatarTalkFinishAllCount, &1, add);
}

/// Official `HomeAvatarEventRewardWatcher` and `HomeAvatarAllEventRewardWatcher`.
pub(crate) fn reward_taken(world: &mut World, player: Entity, avatar: AvatarId) {
    report_with(
        world,
        player,
        T::HomeAvatarRewardEventCount,
        &avatar,
        of_avatar,
    );
    report_with(world, player, T::HomeAvatarRewardEventAllCount, &1, add);
}

/// Official `HomeAvatarFetterGetWatcher`.
pub(crate) fn fetter_taken(world: &mut World, player: Entity) {
    report_with(world, player, T::HomeAvatarFetterGet, &1, add);
}

/// Official `HomeGatherCountWatcher` and `HomeFieldGatherCountWatcher`, on each crop harvested.
pub fn plant_gathered(world: &mut World, player: Entity, field: ItemId, home_gather_id: u32) {
    report_with(world, player, T::HomeGatherCount, &home_gather_id, listed);
    report_with(world, player, T::HomeFieldGatherCount, &field.0, listed);
}

/// Official `HomeDoPlantWatcher`: once per paid `HomePlantSeedReq`, however many seeds it sows.
pub fn plant_sown(world: &mut World, player: Entity) {
    report_with(world, player, T::HomeDoPlant, &1, add);
}

/// Official `triggerObtainWood` after a tree drop, which only fires for some wood.
pub fn wood_obtained(world: &mut World, player: Entity, count: u32) {
    if count == 0 {
        return;
    }

    report_with(world, player, T::ObtainWoodCount, &count, add);
    let types = wood_types(world, player);
    report_with(world, player, T::ObtainWoodType, &types, at_least);
}

fn wood_types(world: &World, player: Entity) -> u32 {
    let types = world.get::<ObtainedWoodTypes>(player);
    types.map_or(0, |types| u32::try_from(types.0.len()).unwrap_or(u32::MAX))
}

fn add(_: &WatcherConfig, &delta: &u32) -> Option<Step> {
    Some(Step::Add(delta))
}

fn at_least(_: &WatcherConfig, &count: &u32) -> Option<Step> {
    Some(Step::Max(count))
}

fn reached(config: &WatcherConfig, &level: &u32) -> Option<Step> {
    (level >= config.param(0).unwrap_or(0)).then_some(Step::Add(1))
}

fn of_avatar(config: &WatcherConfig, avatar: &AvatarId) -> Option<Step> {
    (config.param(0) == Some(avatar.0)).then_some(Step::Add(1))
}

fn listed(config: &WatcherConfig, id: &u32) -> Option<Step> {
    param_ids(config).contains(id).then_some(Step::Add(1))
}

/// Param 0 as official's `unordered_set`, so a repeated id counts once.
fn param_ids(config: &WatcherConfig) -> BTreeSet<u32> {
    id_set(config, 0).into_iter().collect()
}

/// Official `HomeComfortLevelWatcher`: one each save while the level is at least param 0.
fn comfort_reached(config: &WatcherConfig, layout: &Layout) -> Option<Step> {
    (layout.comfort_level >= config.param(0).unwrap_or(0)).then_some(Step::Add(1))
}

/// Official `HomeFurnitureSuiteTypeWatcher`.
fn suites_arranged(_: &WatcherConfig, layout: &Layout) -> Option<Step> {
    Some(Step::Max(layout.arranged_suites))
}

/// Official `HomeArrangementFurnitureCountWatcher`.
fn most_of_types(config: &WatcherConfig, layout: &Layout) -> Option<Step> {
    let counts = param_ids(config)
        .into_iter()
        .map(|furniture_type| layout.by_type.get(&furniture_type).copied().unwrap_or(0));
    Some(Step::Max(counts.fold(0, u32::saturating_add)))
}

/// Official `HomeModuleComfortWatcher`, which corrects the progress down as well as up.
fn realms_at_comfort(config: &WatcherConfig, layout: &Layout) -> Option<Step> {
    let least = config.param(0).unwrap_or(0);
    let realms = layout
        .module_comfort
        .iter()
        .filter(|&&comfort| comfort >= least);
    Some(Step::Set(u32::try_from(realms.count()).unwrap_or(u32::MAX)))
}

/// Official `ArrangementFurnitureWatcher`: furniture item ids in param 0.
fn placed_of_items(config: &WatcherConfig, layout: &Layout) -> Option<Step> {
    let counts = param_ids(config)
        .into_iter()
        .map(|item| layout.by_item.get(&ItemId(item)).copied().unwrap_or(0));
    Some(Step::Max(counts.fold(0, u32::saturating_add)))
}

/// Adds once at most, since the refresh also runs on every login's re-add.
fn comfort_reached_now(cx: &Cx, config: &WatcherConfig) -> Option<Step> {
    if cx.cur != 0 {
        return None;
    }

    comfort_reached(config, &Layout::of(cx.world, cx.player))
}

fn suites_arranged_now(cx: &Cx, config: &WatcherConfig) -> Option<Step> {
    suites_arranged(config, &Layout::of(cx.world, cx.player))
}

fn most_of_types_now(cx: &Cx, config: &WatcherConfig) -> Option<Step> {
    most_of_types(config, &Layout::of(cx.world, cx.player))
}

fn realms_at_comfort_now(cx: &Cx, config: &WatcherConfig) -> Option<Step> {
    realms_at_comfort(config, &Layout::of(cx.world, cx.player))
}

fn placed_of_items_now(cx: &Cx, config: &WatcherConfig) -> Option<Step> {
    placed_of_items(config, &Layout::of(cx.world, cx.player))
}

/// Official `ObtainWoodTypeWatcher`: the tree types that ever dropped wood.
fn wood_types_now(cx: &Cx, config: &WatcherConfig) -> Option<Step> {
    at_least(config, &wood_types(cx.world, cx.player))
}

#[cfg(test)]
mod tests {
    use open_shen_player_watcher::{WatcherId, WatcherKind, add, progress};
    use open_shen_resources::TypeName;

    use super::*;
    use crate::snapshot::{self, ArrangementFacts, LayoutChange};
    use crate::testing::*;
    use crate::unlock::HomeModuleId;

    fn watch(harness: &mut Harness, row: u32, kind: WatcherTriggerType, param: &str) -> WatcherId {
        let config = WatcherConfig {
            trigger: TypeName::Known(kind),
            params: [param, "", "", "", ""].map(Box::from),
            progress: 100,
        };
        let id = WatcherId::new(WatcherKind::Achievement, row);
        add(&mut harness.world, harness.player, id, &config);
        id
    }

    fn cur(harness: &Harness, id: WatcherId) -> u32 {
        progress(&harness.world, harness.player, id).unwrap().cur
    }

    #[test]
    fn counts_follow_the_unlocked_total() {
        let mut harness = Harness::new();
        let formulas = watch(
            &mut harness,
            1,
            WatcherTriggerType::UnlockFurnitureCount,
            "",
        );
        let bgms = watch(&mut harness, 2, WatcherTriggerType::HomeUnlockBgmCount, "");

        formulas_unlocked(&mut harness.world, harness.player, 3);
        formulas_unlocked(&mut harness.world, harness.player, 2);
        bgms_unlocked(&mut harness.world, harness.player, 4);

        assert_eq!((cur(&harness, formulas), cur(&harness, bgms)), (3, 4));
    }

    #[test]
    fn a_harvest_counts_for_the_watchers_listing_its_gather_or_field() {
        let mut harness = Harness::new();
        let gather = watch(
            &mut harness,
            1,
            WatcherTriggerType::HomeGatherCount,
            "7022,7023",
        );
        let other_gather = watch(&mut harness, 2, WatcherTriggerType::HomeGatherCount, "7001");
        let field = watch(
            &mut harness,
            3,
            WatcherTriggerType::HomeFieldGatherCount,
            "372501",
        );
        let other_field = watch(
            &mut harness,
            4,
            WatcherTriggerType::HomeFieldGatherCount,
            "372502",
        );

        plant_gathered(&mut harness.world, harness.player, ItemId(372501), 7023);
        plant_gathered(&mut harness.world, harness.player, ItemId(372501), 7022);

        assert_eq!((cur(&harness, gather), cur(&harness, other_gather)), (2, 0));
        assert_eq!((cur(&harness, field), cur(&harness, other_field)), (2, 0));
    }

    #[test]
    fn a_level_counts_once_it_reaches_the_watchers_level() {
        let mut harness = Harness::new();
        let id = watch(&mut harness, 1, WatcherTriggerType::HomeLevel, "3");

        level_reached(&mut harness.world, harness.player, 2);
        level_reached(&mut harness.world, harness.player, 3);

        assert_eq!(cur(&harness, id), 1);
    }

    #[test]
    fn coin_adds_its_count_and_crafts_add_one_each() {
        let mut harness = Harness::new();
        let coin = watch(&mut harness, 1, WatcherTriggerType::HomeCoin, "");
        let made = watch(&mut harness, 2, WatcherTriggerType::FurnitureMake, "");
        let fetter = watch(&mut harness, 3, WatcherTriggerType::HomeAvatarFetterGet, "");

        coin_obtained(&mut harness.world, harness.player, 40);
        furniture_made(&mut harness.world, harness.player);
        fetter_taken(&mut harness.world, harness.player);

        let counts = (
            cur(&harness, coin),
            cur(&harness, made),
            cur(&harness, fetter),
        );
        assert_eq!(counts, (40, 1, 1));
    }

    #[test]
    fn a_talk_moves_the_all_watcher_and_only_its_own_avatars_watcher() {
        let mut harness = Harness::new();
        let own = &COMPANION.0.to_string();
        let mine = watch(
            &mut harness,
            1,
            WatcherTriggerType::HomeAvatarTalkFinishCount,
            own,
        );
        let all = watch(
            &mut harness,
            2,
            WatcherTriggerType::HomeAvatarTalkFinishAllCount,
            "",
        );
        let reward = watch(
            &mut harness,
            3,
            WatcherTriggerType::HomeAvatarRewardEventCount,
            own,
        );
        let rewards = watch(
            &mut harness,
            4,
            WatcherTriggerType::HomeAvatarRewardEventAllCount,
            "",
        );

        talk_finished(&mut harness.world, harness.player, COMPANION);
        talk_finished(&mut harness.world, harness.player, RETURNER);
        reward_taken(&mut harness.world, harness.player, RETURNER);

        assert_eq!((cur(&harness, mine), cur(&harness, all)), (1, 2));
        assert_eq!((cur(&harness, reward), cur(&harness, rewards)), (0, 1));
    }

    fn arrange(harness: &mut Harness, counts: &[(ItemId, u32)], deployed: &[AvatarId]) {
        let facts = ArrangementFacts {
            module: HomeModuleId(FREE_MODULE),
            deployed: deployed.to_vec(),
            furniture_counts: counts.iter().copied().collect(),
            ..ArrangementFacts::default()
        };
        snapshot::on_arrangement(&mut harness.world, harness.player, facts);
    }

    fn comfort(harness: &mut Harness, modules: &[(u32, u32)]) {
        let modules = modules
            .iter()
            .map(|&(module, comfort)| (HomeModuleId(module), comfort));
        snapshot::on_comfort(&mut harness.world, harness.player, modules.collect());
    }

    fn save(harness: &mut Harness, suites: &[u32]) {
        let change = LayoutChange::Arranged {
            suites: suites.to_vec(),
        };
        snapshot::on_layout(&mut harness.world, harness.player, change);
    }

    #[test]
    fn a_type_counts_by_its_first_type_and_type_zero_counts_every_piece() {
        let mut harness = Harness::new();
        let tables = watch(&mut harness, 1, T::ArrangementFurnitureCount, "9002");
        let every = watch(&mut harness, 2, T::ArrangementFurnitureCount, "0");
        let both = watch(&mut harness, 3, T::ArrangementFurnitureCount, "9002;0");

        arrange(&mut harness, &[(CHAIR, 2), (TABLE, 3)], &[]);
        save(&mut harness, &[]);

        let counts = (
            cur(&harness, tables),
            cur(&harness, every),
            cur(&harness, both),
        );
        assert_eq!(counts, (3, 5, 8));
    }

    #[test]
    fn listed_furniture_only_raises_the_progress() {
        let mut harness = Harness::new();
        let listed = format!("{};{}", CHAIR.0, TABLE.0);
        let id = watch(&mut harness, 1, T::ArrangementFurniture, &listed);

        arrange(&mut harness, &[(CHAIR, 2), (TABLE, 3)], &[]);
        save(&mut harness, &[]);
        arrange(&mut harness, &[(CHAIR, 1)], &[]);
        save(&mut harness, &[]);

        assert_eq!(cur(&harness, id), 5);
    }

    #[test]
    fn the_comfort_level_watcher_adds_one_per_save_at_its_level() {
        let mut harness = Harness::new();
        let id = watch(&mut harness, 1, T::HomeComfortLevel, "2");
        arrange(&mut harness, &[], &[]);

        comfort(&mut harness, &[(FREE_MODULE, 500)]);
        save(&mut harness, &[]);
        comfort(&mut harness, &[(FREE_MODULE, 1000)]);
        save(&mut harness, &[]);
        save(&mut harness, &[]);

        assert_eq!(cur(&harness, id), 2);
    }

    #[test]
    fn module_comfort_sets_the_count_of_realms_at_the_value() {
        let mut harness = Harness::new();
        let id = watch(&mut harness, 1, T::HomeModuleComfortValue, "1000");
        let realms = [
            (FREE_MODULE, 1200),
            (OTHER_FREE_MODULE, 1000),
            (PAID_MODULE, 30),
        ];
        comfort(&mut harness, &realms);

        save(&mut harness, &[]);
        let first = cur(&harness, id);
        comfort(&mut harness, &[(OTHER_FREE_MODULE, 999)]);
        save(&mut harness, &[]);

        assert_eq!((first, cur(&harness, id)), (2, 1));
    }

    #[test]
    fn arranged_suites_count_every_suite_ever_saved() {
        let mut harness = Harness::new();
        let id = watch(&mut harness, 1, T::FurnitureSuiteType, "");

        save(&mut harness, &[SUITE, 32]);
        save(&mut harness, &[SUITE]);

        assert_eq!(cur(&harness, id), 2);
        let snapshot = HomeSnapshot::of(&harness.world, harness.player);
        assert_eq!(snapshot.arranged_suites, BTreeSet::from([SUITE, 32]));
    }

    #[test]
    fn each_placed_companion_counts_once_per_save() {
        let mut harness = Harness::new();
        let own = &COMPANION.0.to_string();
        let mine = watch(&mut harness, 1, T::HomeAvatarIn, own);
        let count = watch(&mut harness, 2, T::HomeAvatarInCount, "");
        arrange(&mut harness, &[], &[COMPANION, RETURNER, COMPANION]);

        save(&mut harness, &[]);
        save(&mut harness, &[]);

        assert_eq!((cur(&harness, mine), cur(&harness, count)), (2, 4));
    }

    #[test]
    fn a_realm_change_reports_the_companions_only() {
        let mut harness = Harness::new();
        let count = watch(&mut harness, 1, T::HomeAvatarInCount, "");
        let level = watch(&mut harness, 2, T::HomeComfortLevel, "2");
        let suites = watch(&mut harness, 3, T::FurnitureSuiteType, "");
        arrange(&mut harness, &[], &[COMPANION]);
        comfort(&mut harness, &[(FREE_MODULE, 1000)]);

        let change = LayoutChange::ModuleChanged;
        snapshot::on_layout(&mut harness.world, harness.player, change);

        let counts = (
            cur(&harness, count),
            cur(&harness, level),
            cur(&harness, suites),
        );
        assert_eq!(counts, (1, 0, 0));
    }

    #[test]
    fn a_comfort_level_reached_before_the_add_counts_once() {
        let mut harness = Harness::new();
        comfort(&mut harness, &[(FREE_MODULE, 1000)]);

        let id = watch(&mut harness, 1, T::HomeComfortLevel, "2");

        assert_eq!(cur(&harness, id), 1);
    }

    #[test]
    fn suites_saved_before_the_add_count() {
        let mut harness = Harness::new();
        save(&mut harness, &[SUITE, 32]);

        let id = watch(&mut harness, 1, T::FurnitureSuiteType, "");

        assert_eq!(cur(&harness, id), 2);
    }

    #[test]
    fn pieces_placed_before_the_add_count_by_type() {
        let mut harness = Harness::new();
        arrange(&mut harness, &[(CHAIR, 2), (TABLE, 3)], &[]);

        let id = watch(&mut harness, 1, T::ArrangementFurnitureCount, "9002;9002");

        assert_eq!(cur(&harness, id), 3);
    }

    #[test]
    fn realm_comfort_reached_before_the_add_counts() {
        let mut harness = Harness::new();
        comfort(
            &mut harness,
            &[(FREE_MODULE, 1200), (OTHER_FREE_MODULE, 1000)],
        );

        let id = watch(&mut harness, 1, T::HomeModuleComfortValue, "1000");

        assert_eq!(cur(&harness, id), 2);
    }

    #[test]
    fn listed_furniture_placed_before_the_add_counts() {
        let mut harness = Harness::new();
        arrange(&mut harness, &[(CHAIR, 2), (TABLE, 3)], &[]);

        let listed = format!("{},{}", CHAIR.0, TABLE.0);
        let id = watch(&mut harness, 1, T::ArrangementFurniture, &listed);

        assert_eq!(cur(&harness, id), 5);
    }

    #[test]
    fn each_sowing_adds_one() {
        let mut harness = Harness::new();
        let id = watch(&mut harness, 1, T::HomeDoPlant, "");

        plant_sown(&mut harness.world, harness.player);
        plant_sown(&mut harness.world, harness.player);

        assert_eq!(cur(&harness, id), 2);
    }

    #[test]
    fn wood_adds_its_count_and_sets_the_types_obtained() {
        let mut harness = Harness::new();
        let count = watch(&mut harness, 1, T::ObtainWoodCount, "");
        let types = watch(&mut harness, 2, T::ObtainWoodType, "");
        let woods = ObtainedWoodTypes([1, 2].into());
        harness.world.entity_mut(harness.player).insert(woods);

        wood_obtained(&mut harness.world, harness.player, 3);
        wood_obtained(&mut harness.world, harness.player, 0);
        wood_obtained(&mut harness.world, harness.player, 2);

        assert_eq!((cur(&harness, count), cur(&harness, types)), (5, 2));
    }

    #[test]
    fn wood_types_obtained_before_the_add_count() {
        let mut harness = Harness::new();
        let woods = ObtainedWoodTypes([1, 5, 9].into());
        harness.world.entity_mut(harness.player).insert(woods);

        let id = watch(&mut harness, 1, T::ObtainWoodType, "");

        assert_eq!(cur(&harness, id), 3);
    }
}
