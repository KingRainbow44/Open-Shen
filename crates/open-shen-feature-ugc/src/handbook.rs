//! The Beyond handbook's watchers, live from every login.

use open_shen_ecs::prelude::*;
use open_shen_player_watcher::{self as watcher, WatcherConfig, WatcherId, WatcherKind};
use open_shen_resources::{BeyondHandbookWatcherRow, Table};

/// Every login, as the add keeps saved progress; when official adds them is 079's.
pub(crate) fn on_login(world: &mut World, player: Entity) {
    let pack = world.resource::<GameData>().0.clone();
    let Some(activity) = pack.try_activity() else {
        return;
    };

    let watchers = handbook_watchers(&activity.beyond_handbook_watchers);
    watcher::add_all(world, player, watchers);
}

fn handbook_watchers(rows: &Table<BeyondHandbookWatcherRow>) -> Vec<(WatcherId, WatcherConfig)> {
    let live = rows.iter().filter(|row| !row.is_disuse);

    live.map(|row| {
        let id = WatcherId::new(WatcherKind::Beyond, row.id);
        (id, WatcherConfig::new(&row.trigger_config, row.progress))
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{TriggerConfig, TypeName, WatcherTriggerType};

    use super::*;

    fn row(
        id: u32,
        trigger: WatcherTriggerType,
        progress: u32,
        is_disuse: bool,
    ) -> BeyondHandbookWatcherRow {
        BeyondHandbookWatcherRow {
            id,
            is_disuse,
            trigger_config: TriggerConfig {
                trigger: TypeName::Known(trigger),
                ..TriggerConfig::default()
            },
            progress,
        }
    }

    #[test]
    fn every_handbook_row_but_a_disused_one_is_a_beyond_watcher() {
        let rows = vec![
            row(
                120_013,
                WatcherTriggerType::ClientSubscribeBeyondLevel,
                5,
                false,
            ),
            row(
                120_016,
                WatcherTriggerType::ClientOpenEditBeyondPersonal,
                1,
                false,
            ),
            row(120_017, WatcherTriggerType::EnterBeyondHallEdit, 1, true),
        ];
        let rows = Table::from_rows("handbook", rows).unwrap();

        let watchers = handbook_watchers(&rows);

        let ids: Vec<WatcherId> = watchers.iter().map(|(id, _)| *id).collect();
        assert_eq!(
            ids,
            [
                WatcherId::new(WatcherKind::Beyond, 120_013),
                WatcherId::new(WatcherKind::Beyond, 120_016),
            ]
        );
        assert_eq!(watchers[0].1.progress, 5);
        assert_eq!(
            watchers[0].1.trigger.known(),
            Some(WatcherTriggerType::ClientSubscribeBeyondLevel)
        );
    }
}
