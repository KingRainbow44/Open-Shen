//! Activity push tips, official `PlayerActivityComp::tryRecordActivityPushTips`.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::ActivityInfoNotify;

use crate::ids::ActivityId;
use crate::info::activity_info;
use crate::record::Activities;
use crate::send_to;

#[derive(Debug, PartialEq, Eq)]
pub enum PushTipsRefusal {
    UnknownTip(u32),
    /// No record of the tip's activity, or one not opening.
    NotOpening(ActivityId),
    Recorded(u32),
}

/// Records the tip on its activity, then sends that activity's info, which lists it.
pub fn record(world: &mut World, player: Entity, push_tips_id: u32) -> Result<(), PushTipsRefusal> {
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.activity().push_tips.get(push_tips_id) else {
        return Err(PushTipsRefusal::UnknownTip(push_tips_id));
    };
    let activity = ActivityId(row.activity_id);
    let now = world.resource::<WallClock>().now();
    let Some(mut activities) = world.get_mut::<Activities>(player) else {
        return Err(PushTipsRefusal::NotOpening(activity));
    };
    let Some(record) = activities
        .records
        .get_mut(&activity)
        .filter(|record| record.is_opening(now))
    else {
        return Err(PushTipsRefusal::NotOpening(activity));
    };
    if !record.push_tips.insert(push_tips_id) {
        return Err(PushTipsRefusal::Recorded(push_tips_id));
    }

    if let Some(info) = activity_info(world, player, activity) {
        let notify = ActivityInfoNotify {
            activity_info: Some(info),
            ..ActivityInfoNotify::default()
        };
        send_to(world, player, notify);
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ActivityPushTipsState;
    use open_shen_types::UnixMillis;

    use super::*;
    use crate::testing::{BANNER, BEGIN, DAY_MS, Harness, OTHER, OTHER_PUSH_TIP, PUSH_TIP};

    fn record_tip(harness: &mut Harness, tip: u32) -> Result<(), PushTipsRefusal> {
        let player = harness.player;
        let recorded = record(&mut harness.world, player, tip);
        harness.settle();
        recorded
    }

    #[test]
    fn a_recorded_push_tip_rides_the_activity_info_as_started() {
        let mut harness = Harness::open(BANNER);

        record_tip(&mut harness, PUSH_TIP).unwrap();

        let sent = harness.sent_of::<ActivityInfoNotify>();
        let info = sent[0].activity_info.as_ref().unwrap();
        assert_eq!(sent.len(), 1);
        assert_eq!(info.activity_id, BANNER);
        let tips = &info.activity_push_tips_data_list;
        assert_eq!(tips.len(), 1);
        assert_eq!(tips[0].activity_push_tips_id, PUSH_TIP);
        assert_eq!(tips[0].state, ActivityPushTipsState::START);
        assert!(harness.record(BANNER).push_tips.contains(&PUSH_TIP));
    }

    #[test]
    fn a_push_tip_is_recorded_once() {
        let mut harness = Harness::open(BANNER);
        record_tip(&mut harness, PUSH_TIP).unwrap();
        harness.sent();

        let again = record_tip(&mut harness, PUSH_TIP);

        assert_eq!(again, Err(PushTipsRefusal::Recorded(PUSH_TIP)));
        assert!(harness.sent_of::<ActivityInfoNotify>().is_empty());
    }

    #[test]
    fn an_unknown_push_tip_or_one_of_a_closed_activity_is_refused() {
        let mut harness = Harness::open(BANNER);

        let unknown = record_tip(&mut harness, 1);
        let closed = record_tip(&mut harness, OTHER_PUSH_TIP);
        harness.advance_to(UnixMillis(BEGIN.0 + 31 * DAY_MS));
        let settled = record_tip(&mut harness, PUSH_TIP);

        assert_eq!(unknown, Err(PushTipsRefusal::UnknownTip(1)));
        assert_eq!(closed, Err(PushTipsRefusal::NotOpening(ActivityId(OTHER))));
        assert_eq!(
            settled,
            Err(PushTipsRefusal::NotOpening(ActivityId(BANNER)))
        );
    }
}
