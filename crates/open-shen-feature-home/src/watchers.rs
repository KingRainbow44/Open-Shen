//! This crate's watcher triggers, as the 3.4 `PlayerWatcherComp::trigger*` calls name them.

use open_shen_ecs::prelude::*;
use open_shen_player_watcher::{Step, WatcherConfig, report_with};
use open_shen_resources::WatcherTriggerType;
use open_shen_types::AvatarId;

use WatcherTriggerType as T;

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

#[cfg(test)]
mod tests {
    use open_shen_player_watcher::{WatcherId, WatcherKind, add, progress};
    use open_shen_resources::TypeName;

    use super::*;
    use crate::testing::*;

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
}
