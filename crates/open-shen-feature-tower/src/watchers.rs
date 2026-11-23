//! A level pass reported to player-watcher and player-quest; unhurt kinds wait on 050.

use open_shen_ecs::prelude::*;
use open_shen_player_quest::{QuestTrigger, trigger};
use open_shen_player_watcher::table::Cx;
use open_shen_player_watcher::{Step, WatcherConfig, report_with, set_leaf_refresh};
use open_shen_resources::WatcherTriggerType;

use crate::record::TowerRecords;
use crate::schedule;

/// `DONE_TOWER_STARS` counts the entrance stars earned before the watcher was added.
pub(crate) fn install_refreshes(world: &mut World) {
    set_leaf_refresh(
        world,
        WatcherTriggerType::DoneTowerStars,
        done_tower_stars_now,
    );
}

/// Official `triggerDoneTowerStars`; `new_stars` are the ones the pass added to its level.
pub(crate) fn report_stars(world: &mut World, player: Entity, new_stars: u32) {
    let kind = WatcherTriggerType::TowerStarsNum;
    report_with(world, player, kind, &new_stars, tower_stars_num);

    let stars = entrance_stars(world, player);
    let kind = WatcherTriggerType::DoneTowerStars;
    report_with(world, player, kind, &stars, done_tower_stars);
}

/// Official `FinishTowerLevelEvent`, heard by the watchers and the quests.
pub(crate) fn report_finish(world: &mut World, player: Entity, floor_index: u32, level_index: u32) {
    let passed = LevelPassed {
        floor_index,
        level_index,
    };
    let kind = WatcherTriggerType::FinishTowerLevel;
    report_with(world, player, kind, &passed, finish_tower_level);

    let finished = QuestTrigger::FinishTowerLevel {
        floor_index,
        level_index,
    };
    trigger(world, player, finished);
}

/// Official `TowerStarsNumWatcher`.
fn tower_stars_num(_: &WatcherConfig, &stars: &u32) -> Option<Step> {
    (stars > 0).then_some(Step::Add(stars))
}

/// Official `DoneTowerStarsWatcher`: `tryCorrectProgress` only ever moves it up here.
fn done_tower_stars(_: &WatcherConfig, &stars: &u32) -> Option<Step> {
    Some(Step::Max(stars))
}

fn done_tower_stars_now(cx: &Cx, _: &WatcherConfig) -> Option<Step> {
    Some(Step::Max(entrance_stars(cx.world, cx.player)))
}

/// Official `FinishTowerLevelEvent`: the floor's 1-based index in the lineup and the level's.
struct LevelPassed {
    floor_index: u32,
    level_index: u32,
}

/// Official `FinishTowerLevelWatcher`: a floor index of 0 or none counts every pass.
fn finish_tower_level(config: &WatcherConfig, passed: &LevelPassed) -> Option<Step> {
    let any_floor = config.param(0).unwrap_or(0) == 0;
    let matched =
        config.param(0) == Some(passed.floor_index) && config.param(1) == Some(passed.level_index);
    (any_floor || matched).then_some(Step::Add(1))
}

fn entrance_stars(world: &World, player: Entity) -> u32 {
    let Some(records) = world.get::<TowerRecords>(player) else {
        return 0;
    };
    let entrance = schedule::entrance(world.resource::<GameData>().0.tower());
    records.entrance_stars(&entrance)
}

#[cfg(test)]
mod tests {
    use open_shen_player_watcher::{WatcherId, WatcherKind};
    use open_shen_resources::TypeName;

    use super::*;
    use crate::record::FloorRecord;
    use crate::testing::*;
    use crate::{StarMask, TowerFloorId};

    fn config(kind: WatcherTriggerType, params: [&str; 2]) -> WatcherConfig {
        WatcherConfig {
            trigger: TypeName::Known(kind),
            params: [params[0], params[1], "", "", ""].map(Box::from),
            progress: 72,
        }
    }

    #[test]
    fn tower_stars_count_only_the_stars_a_pass_added() {
        let watcher = config(WatcherTriggerType::TowerStarsNum, ["", ""]);

        assert_eq!(tower_stars_num(&watcher, &2), Some(Step::Add(2)));
        assert_eq!(tower_stars_num(&watcher, &0), None);
    }

    #[test]
    fn entrance_stars_set_the_done_stars_watcher_only_upwards() {
        let watcher = config(WatcherTriggerType::DoneTowerStars, ["", ""]);

        assert_eq!(done_tower_stars(&watcher, &9), Some(Step::Max(9)));
    }

    #[test]
    fn a_finish_level_watcher_matches_its_floor_and_level_or_any() {
        let floor_4_level_3 = config(WatcherTriggerType::FinishTowerLevel, ["4", "3"]);
        let any = config(WatcherTriggerType::FinishTowerLevel, ["", ""]);
        let zero = config(WatcherTriggerType::FinishTowerLevel, ["0", "3"]);

        let step = |config, floor_index, level_index| {
            let passed = LevelPassed {
                floor_index,
                level_index,
            };
            finish_tower_level(config, &passed)
        };
        assert_eq!(step(&floor_4_level_3, 4, 3), Some(Step::Add(1)));
        assert_eq!(step(&floor_4_level_3, 4, 2), None);
        assert_eq!(step(&floor_4_level_3, 12, 3), None);
        assert_eq!(step(&any, 1, 1), Some(Step::Add(1)));
        assert_eq!(step(&zero, 2, 1), Some(Step::Add(1)));
    }

    #[test]
    fn a_watcher_added_after_the_stars_counts_them_at_once() {
        let mut harness = Harness::new();
        let full = FloorRecord {
            levels: [1, 2, 3].map(|index| (index, StarMask(0b111))).into(),
            star_reward_progress: 0,
        };
        let player = harness.player;
        let mut records = harness.world.get_mut::<TowerRecords>(player).unwrap();
        records.floors.insert(TowerFloorId(FLOOR_1), full.clone());
        records.floors.insert(TowerFloorId(FLOOR_3), full);
        let id = WatcherId::new(WatcherKind::Achievement, 82051);
        let watcher = config(WatcherTriggerType::DoneTowerStars, ["", ""]);

        open_shen_player_watcher::add(&mut harness.world, player, id, &watcher);
        harness.settle();

        let progress = open_shen_player_watcher::progress(&harness.world, player, id);
        assert_eq!(progress.unwrap().cur, 9);
    }
}
