//! Official `BaseActivity::quest_content_map_`, the counts 059's `ACTIVITY_TRIGGER_UPDATE` reads.

use open_shen_ecs::prelude::*;

use crate::event::ActivityTriggerUpdated;
use crate::ids::ActivityId;
use crate::record::Activities;

/// Official `updateQuestContent`; a player without a record of the activity counts nothing.
pub fn update_quest_content(world: &mut World, player: Entity, activity: ActivityId, key: u32) {
    let Some(mut activities) = world.get_mut::<Activities>(player) else {
        return;
    };
    let Some(record) = activities.records.get_mut(&activity) else {
        return;
    };
    *record.quest_contents.entry(key).or_default() += 1;

    let Some(&PlayerUid(uid)) = world.get::<PlayerUid>(player) else {
        return;
    };
    let updated = ActivityTriggerUpdated {
        uid,
        activity_id: activity,
        key,
    };
    emit(world, updated);
}

/// Official `getQuestContentValue` on an opening record, 0 for a key never counted.
pub fn quest_content(world: &World, player: Entity, activity: ActivityId, key: u32) -> Option<u32> {
    let record = world.get::<Activities>(player)?.get(activity)?;
    let now = world.resource::<WallClock>().now();
    let count = record.quest_contents.get(&key).copied().unwrap_or(0);
    record.is_opening(now).then_some(count)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use open_shen_types::UnixMillis;

    use super::*;
    use crate::testing::{BANNER, BEGIN, DAY_MS, Harness, OTHER, UID};

    const KEY: u32 = 4_008_106;

    fn count(harness: &mut Harness, activity: u32, key: u32) {
        let player = harness.player;
        update_quest_content(&mut harness.world, player, ActivityId(activity), key);
        harness.settle();
    }

    #[test]
    fn a_count_goes_on_its_key_and_is_published() {
        let mut harness = Harness::open(BANNER);

        count(&mut harness, BANNER, KEY);
        count(&mut harness, BANNER, KEY);
        count(&mut harness, BANNER, 7);

        let counts = harness.record(BANNER).quest_contents;
        assert_eq!(counts, BTreeMap::from([(7, 1), (KEY, 2)]));
        let published = &harness.caught().trigger_updates;
        assert_eq!(published.len(), 3);
        let first = ActivityTriggerUpdated {
            uid: UID,
            activity_id: ActivityId(BANNER),
            key: KEY,
        };
        assert_eq!(published[0], first);
    }

    #[test]
    fn an_activity_with_no_record_counts_nothing() {
        let mut harness = Harness::open(BANNER);

        count(&mut harness, OTHER, KEY);

        assert!(harness.records().get(ActivityId(OTHER)).is_none());
        assert!(harness.caught().trigger_updates.is_empty());
    }

    #[test]
    fn a_count_is_read_only_while_its_record_is_opening() {
        let mut harness = Harness::open(BANNER);
        count(&mut harness, BANNER, KEY);
        let read = |harness: &Harness, key| {
            quest_content(&harness.world, harness.player, ActivityId(BANNER), key)
        };

        assert_eq!(read(&harness, KEY), Some(1));
        assert_eq!(read(&harness, 7), Some(0));
        let none = quest_content(&harness.world, harness.player, ActivityId(OTHER), KEY);
        assert_eq!(none, None);

        harness.advance_to(UnixMillis(BEGIN.0 + 31 * DAY_MS));
        assert_eq!(read(&harness, KEY), None);
    }
}
