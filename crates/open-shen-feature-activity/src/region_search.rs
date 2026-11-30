//! Region search plays an activity opens and closes; 069's `region_search` runs them.

use open_shen_ecs::prelude::*;
use open_shen_types::Uid;

use crate::ids::ActivityId;
use crate::record::Activities;

/// Official `addRegionSearchPlay(play, { ACTIVITY, schedule_id })`; the activity names its type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OpenRegionSearch {
    pub uid: Uid,
    pub play_id: u32,
    pub activity_id: u32,
    pub schedule_id: u32,
}

impl Intent for OpenRegionSearch {}

/// Official `delRegionSearchPlay(play)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CloseRegionSearch {
    pub uid: Uid,
    pub play_id: u32,
}

impl Intent for CloseRegionSearch {}

/// The source is the activity's schedule, as official's `RegionSearchSource`.
pub(crate) fn open(world: &mut World, player: Entity, activity: ActivityId, play_id: u32) {
    let Some(&PlayerUid(uid)) = world.get::<PlayerUid>(player) else {
        return;
    };
    let record = world
        .get::<Activities>(player)
        .and_then(|all| all.get(activity));
    let Some(schedule_id) = record.map(|record| record.schedule_id.0) else {
        return;
    };

    let open = OpenRegionSearch {
        uid,
        play_id,
        activity_id: activity.0,
        schedule_id,
    };
    request(world, open);
}

pub(crate) fn close(world: &mut World, player: Entity, play_id: u32) {
    let Some(&PlayerUid(uid)) = world.get::<PlayerUid>(player) else {
        return;
    };
    request(world, CloseRegionSearch { uid, play_id });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::*;

    #[test]
    fn an_open_carries_the_records_schedule_and_a_close_the_play() {
        let mut harness = Harness::open(OTHER);
        let player = harness.player;
        let schedule = harness.record(OTHER).schedule_id.0;

        open(&mut harness.world, player, ActivityId(OTHER), 1001);
        close(&mut harness.world, player, 1001);
        harness.settle();

        let opened = OpenRegionSearch {
            uid: UID,
            play_id: 1001,
            activity_id: OTHER,
            schedule_id: schedule,
        };
        assert_eq!(harness.caught().region_opens, [opened]);
        let closed = CloseRegionSearch {
            uid: UID,
            play_id: 1001,
        };
        assert_eq!(harness.caught().region_closes, [closed]);
    }

    #[test]
    fn an_open_without_the_record_asks_for_nothing() {
        let mut harness = Harness::open(OTHER);
        let player = harness.player;

        open(&mut harness.world, player, ActivityId(OTHER + 1), 1001);
        harness.settle();

        assert!(harness.caught().region_opens.is_empty());
    }
}
