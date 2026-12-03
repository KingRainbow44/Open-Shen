//! Official `MechanicusDungeonSettleEvent`'s watchers, which the mechanicus play's settle raises.

use open_shen_ecs::prelude::*;
use open_shen_player_watcher::{self as watcher, Step, WatcherConfig};
use open_shen_resources::{ActivityTables, WatcherTriggerType};
use open_shen_types::DungeonId;

/// Official `checkMechanicusConfig` refuses a teach level below this; the rule without a row.
const TEACH_DIFFICULT_LEVEL_MIN: u32 = 1000;

/// The mechanicus play's settle for one of its players; a teach level moves neither watcher.
pub fn dungeon_settled(
    world: &mut World,
    player: Entity,
    dungeon_id: DungeonId,
    success: bool,
    kill_monsters: u32,
) {
    let data = &world.resource::<GameData>().0;
    let level = data.activity().mechanicus_difficult_level(dungeon_id.0);
    if is_teach_level(data.activity(), level) {
        return;
    }

    let kind = WatcherTriggerType::MechanicusKillMonster;
    watcher::report_with(world, player, kind, &kill_monsters, kill_monster_step);
    if success {
        let kind = WatcherTriggerType::MechanicusDifficultEq;
        watcher::report_with(world, player, kind, &level, difficult_eq_step);
    }
}

/// Official `isTeachDifficultLevel`: a `MechanicusExcelConfigData` row's `teachDifficultLevel`.
fn is_teach_level(activity: &ActivityTables, level: u32) -> bool {
    if activity.mechanicus.is_empty() {
        return level >= TEACH_DIFFICULT_LEVEL_MIN;
    }

    let mut rows = activity.mechanicus.iter();
    level != 0 && rows.any(|row| row.teach_difficult_level == level)
}

/// Official `MechanicusKillMonsterWatcher`: every kill of the play counts.
fn kill_monster_step(_: &WatcherConfig, &kill_monsters: &u32) -> Option<Step> {
    (kill_monsters > 0).then_some(Step::Add(kill_monsters))
}

/// Official `MechanicusDifficultEqWatcher`: a won dungeon of difficulty level p0.
fn difficult_eq_step(config: &WatcherConfig, &level: &u32) -> Option<Step> {
    (config.param(0)? == level).then_some(Step::Add(1))
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{MechanicusRow, Table, WatcherTriggerType as T};

    use super::*;
    use crate::testing::*;

    #[test]
    fn a_mechanicus_settle_moves_the_kill_and_difficulty_watchers_off_the_teach_level() {
        let mut harness = Harness::new();
        harness.add_mission(1, T::MechanicusKillMonster, ["", ""]);
        harness.add_mission(2, T::MechanicusDifficultEq, ["3", ""]);
        harness.add_mission(3, T::MechanicusDifficultEq, ["4", ""]);
        let player = harness.player;
        let world = &mut harness.world;

        dungeon_settled(world, player, MECHANICUS_TEACH_DUNGEON, true, 4);
        dungeon_settled(world, player, MECHANICUS_LATE_DUNGEON, false, 2);
        dungeon_settled(world, player, MECHANICUS_DUNGEON, true, 1);
        harness.settle();

        let moved = [1, 2, 3].map(|id| harness.mission_cur(id));
        assert_eq!(moved, [3, 1, 0]);
    }

    #[test]
    fn the_teach_level_is_the_mechanicus_rows_else_any_level_from_1000() {
        let row = |mechanicus_id, teach_difficult_level| MechanicusRow {
            mechanicus_id,
            teach_difficult_level,
        };
        let rows = vec![row(1, 9999), row(2, 0)];
        let with_rows = ActivityTables {
            mechanicus: Table::from_rows("mechanicus", rows).unwrap(),
            ..ActivityTables::default()
        };
        let without_rows = ActivityTables::default();

        let levels = [0, 3, 1000, 9999];
        let from_rows = levels.map(|level| is_teach_level(&with_rows, level));
        let fallback = levels.map(|level| is_teach_level(&without_rows, level));

        assert_eq!(from_rows, [false, false, false, true]);
        assert_eq!(fallback, [false, false, true, true]);
    }
}
