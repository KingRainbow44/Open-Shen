//! Region search plays an activity opens and closes; 069's `region_search` runs them.

use open_shen_ecs::prelude::*;
use open_shen_types::Uid;

use crate::ids::ActivityId;
use crate::record::Activities;
use crate::water_spirit;

/// Official `addRegionSearchPlay(play, { ACTIVITY, schedule_id })`; the activity names its type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OpenRegionSearch {
    pub uid: Uid,
    pub play_id: u32,
    pub activity_id: u32,
    pub schedule_id: u32,
    /// Closed once this play opens, as official `WaterSpiritActivity` does with the one it held.
    pub replaces: Option<u32>,
}

impl Intent for OpenRegionSearch {}

/// Official `delRegionSearchPlay(play)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CloseRegionSearch {
    pub uid: Uid,
    pub play_id: u32,
}

impl Intent for CloseRegionSearch {}

/// 069's answers; until the seam installs them no play or search is finished.
#[derive(Resource, Clone, Copy)]
pub struct RegionSearchFinishReads {
    /// Official `isPlayFinish`.
    pub play: fn(&World, Entity, u32) -> bool,
    /// Official `isRegionSearchFinish`: the play, then its search.
    pub search: fn(&World, Entity, u32, u32) -> bool,
}

impl Default for RegionSearchFinishReads {
    fn default() -> Self {
        Self {
            play: |_, _, _| false,
            search: |_, _, _, _| false,
        }
    }
}

pub(crate) fn finish_reads(world: &World) -> RegionSearchFinishReads {
    world
        .get_resource::<RegionSearchFinishReads>()
        .copied()
        .unwrap_or_default()
}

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
        replaces: water_spirit::opened(world, player, activity, play_id),
    };
    request(world, open);
}

pub(crate) fn close(world: &mut World, player: Entity, activity: ActivityId, play_id: u32) {
    water_spirit::closed(world, player, activity, play_id);
    ask_close(world, player, play_id);
}

pub(crate) fn ask_close(world: &mut World, player: Entity, play_id: u32) {
    let Some(&PlayerUid(uid)) = world.get::<PlayerUid>(player) else {
        return;
    };
    request(world, CloseRegionSearch { uid, play_id });
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ActivityCondStateChangeNotify;

    use super::*;
    use crate::record::CondState;
    use crate::testing::*;

    #[test]
    fn an_open_carries_the_records_schedule_and_a_close_the_play() {
        let mut harness = Harness::open(OTHER);
        let player = harness.player;
        let schedule = harness.record(OTHER).schedule_id.0;

        open(&mut harness.world, player, ActivityId(OTHER), 1001);
        close(&mut harness.world, player, ActivityId(OTHER), 1001);
        harness.settle();

        let opened = OpenRegionSearch {
            uid: UID,
            play_id: 1001,
            activity_id: OTHER,
            schedule_id: schedule,
            replaces: None,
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

    #[test]
    fn a_finished_search_and_play_meet_their_conds_at_once() {
        let mut harness = Harness::open(WATER_SPIRIT);
        let met = |harness: &Harness| harness.record(WATER_SPIRIT).conds_in(CondState::Met);
        assert!(met(&harness).is_empty());
        harness.sent();

        harness.finish_region_search(REGION_PLAY, REGION_SEARCH, false);
        assert_eq!(met(&harness), [COND_SEARCH_FINISHED]);
        harness.finish_region_search(REGION_PLAY, REGION_SEARCH + 1, true);

        assert_eq!(met(&harness), [COND_SEARCH_FINISHED, COND_PLAY_FINISHED]);
        let notifies = harness.sent_of::<ActivityCondStateChangeNotify>();
        assert_eq!(notifies.len(), 2);
    }
}
