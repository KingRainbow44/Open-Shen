//! Official `WaterSpiritActivity`'s region search play; coins, scene play and phase not built.

use open_shen_ecs::prelude::*;
use open_shen_resources::NewActivityType;

use crate::ids::ActivityId;
use crate::kind::ActivityKind;
use crate::proto::WaterSpiritDetailBin;
use crate::record::{read_detail, write_detail};
use crate::region_search;

pub(crate) const KIND: ActivityKind = ActivityKind {
    on_settle: close_held_play,
    ..ActivityKind::base(NewActivityType::WaterSpiritChallenge)
};

/// Official `execAction(OPEN_REGION_SEARCH)`: the play held before, which the open replaces.
pub(crate) fn opened(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    play_id: u32,
) -> Option<u32> {
    if !is_water_spirit(world, activity) {
        return None;
    }
    let mut detail = read_detail::<WaterSpiritDetailBin>(world, player, activity)?;

    let held = std::mem::replace(&mut detail.region_search_play_id, play_id);
    write_detail(world, player, activity, &detail);

    (held != 0 && held != play_id).then_some(held)
}

/// Official `execAction(CLOSE_REGION_SEARCH)` forgets the held play when it is the one closed.
pub(crate) fn closed(world: &mut World, player: Entity, activity: ActivityId, play_id: u32) {
    if !is_water_spirit(world, activity) {
        return;
    }
    let Some(mut detail) = read_detail::<WaterSpiritDetailBin>(world, player, activity) else {
        return;
    };
    if detail.region_search_play_id == play_id {
        detail.region_search_play_id = 0;
        write_detail(world, player, activity, &detail);
    }
}

/// Official `onClear`'s `delRegionSearchPlay`, run at settle and drop.
fn close_held_play(world: &mut World, player: Entity, activity: ActivityId) {
    let Some(mut detail) = read_detail::<WaterSpiritDetailBin>(world, player, activity) else {
        return;
    };
    let held = std::mem::take(&mut detail.region_search_play_id);
    if held == 0 {
        return;
    }

    write_detail(world, player, activity, &detail);
    region_search::ask_close(world, player, held);
}

fn is_water_spirit(world: &World, activity: ActivityId) -> bool {
    let data = world.resource::<GameData>().0.clone();
    let row = data.activity().activities.get(activity.0);
    row.is_some_and(|row| row.activity_type.known() == Some(NewActivityType::WaterSpiritChallenge))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::record::CondState;
    use crate::testing::*;

    fn opens(harness: &Harness) -> Vec<(u32, Option<u32>)> {
        let opens = harness.caught().region_opens.iter();
        opens.map(|open| (open.play_id, open.replaces)).collect()
    }

    fn closes(harness: &Harness) -> Vec<u32> {
        let closes = harness.caught().region_closes.iter();
        closes.map(|close| close.play_id).collect()
    }

    fn open(harness: &mut Harness, activity: u32, play_id: u32) {
        let player = harness.player;
        region_search::open(&mut harness.world, player, ActivityId(activity), play_id);
        harness.settle();
    }

    #[test]
    fn an_open_replaces_the_play_held_before_but_not_itself() {
        let mut harness = Harness::open(WATER_SPIRIT);

        open(&mut harness, WATER_SPIRIT, REGION_PLAY);
        open(&mut harness, WATER_SPIRIT, REGION_PLAY + 1);
        open(&mut harness, WATER_SPIRIT, REGION_PLAY + 1);

        let expected = [
            (REGION_PLAY, None),
            (REGION_PLAY + 1, Some(REGION_PLAY)),
            (REGION_PLAY + 1, None),
        ];
        assert_eq!(opens(&harness), expected);
    }

    #[test]
    fn settle_closes_the_held_play_once() {
        let mut harness = Harness::open(WATER_SPIRIT);
        open(&mut harness, WATER_SPIRIT, REGION_PLAY);

        harness.apply_next(Vec::new());

        assert_eq!(closes(&harness), [REGION_PLAY]);
        let detail = read_detail::<WaterSpiritDetailBin>(
            &harness.world,
            harness.player,
            ActivityId(WATER_SPIRIT),
        );
        assert_eq!(detail.unwrap().region_search_play_id, 0);
    }

    #[test]
    fn a_closed_play_is_not_closed_again_at_settle() {
        let mut harness = Harness::open(WATER_SPIRIT);
        open(&mut harness, WATER_SPIRIT, REGION_PLAY);
        let player = harness.player;
        let activity = ActivityId(WATER_SPIRIT);
        region_search::close(&mut harness.world, player, activity, REGION_PLAY);
        harness.settle();

        harness.apply_next(Vec::new());

        assert_eq!(closes(&harness), [REGION_PLAY]);
    }

    #[test]
    fn the_expiring_cond_closes_its_play_at_settle_once() {
        let mut harness = Harness::open(ENDORA);
        assert_eq!(opens(&harness), [(REGION_PLAY, None)]);

        harness.apply_next(Vec::new());

        assert_eq!(closes(&harness), [REGION_PLAY]);
        let expired = harness.record(ENDORA).conds_in(CondState::Expired);
        assert_eq!(expired, [COND_ENDORA_PLAY]);
    }

    #[test]
    fn another_kind_replaces_and_closes_nothing() {
        let mut harness = Harness::open(OTHER);

        open(&mut harness, OTHER, REGION_PLAY);
        open(&mut harness, OTHER, REGION_PLAY + 1);
        harness.apply_next(Vec::new());

        assert_eq!(
            opens(&harness),
            [(REGION_PLAY, None), (REGION_PLAY + 1, None)]
        );
        assert!(closes(&harness).is_empty());
    }
}
