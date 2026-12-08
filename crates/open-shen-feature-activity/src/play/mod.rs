//! The join to world-side play: settles coming in, and the gallery start intent going out.

pub mod level;
pub mod mp;

use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_types::{DungeonId, Uid};
use tracing::trace;

use crate::event::ActivityPlaySettled;
use crate::ids::ActivityId;
use crate::index::ActivityIndex;
use crate::kind::kind_of;
use crate::record::Activities;

#[derive(Clone, Debug, PartialEq)]
pub struct PlaySettle {
    pub source: PlaySource,
    pub outcome: PlayOutcome,
    pub score: u32,
    pub elapsed: Duration,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaySource {
    Gallery(u32),
    Dungeon(DungeonId),
    MultistagePlay(u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayOutcome {
    Success,
    Fail,
    Abort,
}

/// Starts a world-side gallery for a kind, executed by the seam.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StartGallery {
    pub uid: Uid,
    pub gallery_id: u32,
}

impl Intent for StartGallery {}

/// Called by the seam after world-play or world-dungeon settles.
pub fn on_play_settled(world: &mut World, player: Entity, settle: &PlaySettle) {
    let Some(activity) = owner(world, player, settle.source) else {
        return trace!(
            "play settle {:?} owned by no open activity dropped",
            settle.source
        );
    };

    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };

    let data = world.resource::<GameData>().0.clone();
    if let Some(row) = data.activity().activities.get(activity.0) {
        (kind_of(world, &row.activity_type).on_play)(world, player, activity, settle);
    }

    let settled = ActivityPlaySettled {
        uid,
        activity_id: activity,
        outcome: settle.outcome,
        score: settle.score,
    };

    emit(world, settled);
}

/// Galleries and multistage plays belong to kinds: no 7.2 activity table names them.
fn owner(world: &World, player: Entity, source: PlaySource) -> Option<ActivityId> {
    let PlaySource::Dungeon(dungeon) = source else {
        return None;
    };

    let activities = world.get::<Activities>(player)?;
    let index = world.resource::<ActivityIndex>();
    let listed = index.dungeon(dungeon).iter();
    let mut open = listed.filter(|activity| {
        activities
            .get(**activity)
            .is_some_and(|record| record.is_open())
    });

    open.next().copied()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::*;

    fn settle(source: PlaySource) -> PlaySettle {
        PlaySettle {
            source,
            outcome: PlayOutcome::Success,
            score: 120,
            elapsed: Duration::from_secs(30),
        }
    }

    #[test]
    fn a_dungeon_settle_reaches_the_activity_that_lists_the_dungeon() {
        let mut harness = Harness::open(BANNER);

        on_play_settled(
            &mut harness.world,
            harness.player,
            &settle(PlaySource::Dungeon(DUNGEON)),
        );
        harness.settle();

        let expected = ActivityPlaySettled {
            uid: UID,
            activity_id: ActivityId(BANNER),
            outcome: PlayOutcome::Success,
            score: 120,
        };

        assert_eq!(harness.plays(), [expected]);
    }

    #[test]
    fn a_settle_no_open_activity_owns_is_dropped() {
        let mut harness = Harness::new();

        on_play_settled(
            &mut harness.world,
            harness.player,
            &settle(PlaySource::Dungeon(DUNGEON)),
        );
        on_play_settled(
            &mut harness.world,
            harness.player,
            &settle(PlaySource::Gallery(7)),
        );
        harness.settle();

        assert!(harness.plays().is_empty());
    }
}
