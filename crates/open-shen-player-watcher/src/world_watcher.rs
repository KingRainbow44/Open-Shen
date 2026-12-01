//! World watchers: 7.2's `WorldWatcherConfigData`, owned here as the global rows are.

use open_shen_ecs::prelude::*;

use crate::api::add_all;
use crate::state::{WatcherConfig, WatcherId, WatcherKind};

/// Every row not disused; a finished one stays live, as its reward is taken later.
pub(crate) fn on_spawned(world: &mut World, player: Entity) {
    let data = world.resource::<GameData>().0.clone();
    let watchers = data
        .watcher()
        .worlds
        .iter()
        .filter(|row| !row.is_disuse)
        .map(|row| {
            let id = WatcherId::new(WatcherKind::World, row.id);
            (id, WatcherConfig::new(&row.trigger_config, row.progress))
        });

    add_all(world, player, watchers);
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{TriggerConfig, TypeName, WatcherTriggerType, WorldWatcherRow};
    use open_shen_types::QuestId;

    use crate::input::WatcherEvent;
    use crate::state::{WatcherId, WatcherKind, WatcherStatus};
    use crate::testing::Harness;

    const OFFERING: WatcherId = WatcherId::new(WatcherKind::World, 100_001_001);
    const DISUSED: WatcherId = WatcherId::new(WatcherKind::World, 100_302_003);

    fn row(id: WatcherId, quests: &str, is_disuse: bool) -> WorldWatcherRow {
        WorldWatcherRow {
            id: id.id,
            trigger_config: TriggerConfig {
                trigger: TypeName::Known(WatcherTriggerType::FinishQuestAnd),
                params: [quests, "", "", "", ""].map(Box::from),
            },
            progress: 1,
            is_disuse,
            ..WorldWatcherRow::default()
        }
    }

    fn harness() -> Harness {
        Harness::with_world_watchers(vec![
            row(OFFERING, "11,12", false),
            row(DISUSED, "11", true),
        ])
    }

    fn finish(harness: &mut Harness, quest: u32) {
        harness.finish_quest(QuestId(quest));
        harness.feed(WatcherEvent::QuestFinished {
            quest_id: QuestId(quest),
        });
    }

    #[test]
    fn every_world_watcher_row_not_disused_is_live_from_spawn() {
        let harness = harness();

        assert_eq!(harness.progress(OFFERING).unwrap().cur, 0);
        assert!(harness.progress(DISUSED).is_none());
    }

    #[test]
    fn a_finish_quest_and_world_watcher_steps_once_its_quests_finish_and_stays_live() {
        let mut harness = harness();

        finish(&mut harness, 11);
        assert_eq!(harness.progress(OFFERING).unwrap().cur, 0);
        finish(&mut harness, 12);

        let progress = harness.progress(OFFERING).unwrap();
        assert_eq!(
            (progress.cur, progress.status),
            (1, WatcherStatus::Finished)
        );
    }
}
