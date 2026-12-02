//! Official `WaterSpiritActivity`'s region search and scene plays; coins and phase not built.

use open_shen_ecs::prelude::*;
use open_shen_resources::NewActivityType;

use crate::ids::ActivityId;
use crate::kind::ActivityKind;
use crate::mp_play::{ScenePlayChange, ToggleScenePlay};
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
    hold(world, player, activity, play_id, region_search_play)
}

/// Official `execAction(CLOSE_REGION_SEARCH)` forgets the held play when it is the one closed.
pub(crate) fn closed(world: &mut World, player: Entity, activity: ActivityId, play_id: u32) {
    forget(world, player, activity, play_id, region_search_play);
}

/// Official `execAction(OPEN_SCENE_MP_PLAY)`: the play held before, which the open replaces.
pub(crate) fn scene_play_opened(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    play_id: u32,
) -> Option<u32> {
    hold(world, player, activity, play_id, scene_play)
}

/// Official `execAction(CLOSE_SCENE_MP_PLAY)` forgets the held play when it is the one closed.
pub(crate) fn scene_play_closed(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    play_id: u32,
) {
    forget(world, player, activity, play_id, scene_play);
}

/// Official `onClear`'s `delRegionSearchPlay` and `closeScenePlay`, run at settle and drop.
fn close_held_play(world: &mut World, player: Entity, activity: ActivityId) {
    let Some(mut detail) = read_detail::<WaterSpiritDetailBin>(world, player, activity) else {
        return;
    };
    let region_search = std::mem::take(&mut detail.region_search_play_id);
    let scene = std::mem::take(&mut detail.scene_play_id);
    if region_search == 0 && scene == 0 {
        return;
    }

    write_detail(world, player, activity, &detail);
    if region_search != 0 {
        region_search::ask_close(world, player, region_search);
    }
    if scene != 0 {
        ask_close_scene_play(world, player, scene);
    }
}

fn ask_close_scene_play(world: &mut World, player: Entity, play_id: u32) {
    let Some(&PlayerUid(uid)) = world.get::<PlayerUid>(player) else {
        return;
    };
    let close = ToggleScenePlay {
        uid,
        play_id,
        change: ScenePlayChange::Close,
        replaces: None,
    };
    request(world, close);
}

fn region_search_play(detail: &mut WaterSpiritDetailBin) -> &mut u32 {
    &mut detail.region_search_play_id
}

fn scene_play(detail: &mut WaterSpiritDetailBin) -> &mut u32 {
    &mut detail.scene_play_id
}

/// Records `play_id` in the slot; the play held before, unless the same.
fn hold(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    play_id: u32,
    slot: fn(&mut WaterSpiritDetailBin) -> &mut u32,
) -> Option<u32> {
    if !is_water_spirit(world, activity) {
        return None;
    }
    let mut detail = read_detail::<WaterSpiritDetailBin>(world, player, activity)?;

    let held = std::mem::replace(slot(&mut detail), play_id);
    write_detail(world, player, activity, &detail);

    (held != 0 && held != play_id).then_some(held)
}

fn forget(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    play_id: u32,
    slot: fn(&mut WaterSpiritDetailBin) -> &mut u32,
) {
    if !is_water_spirit(world, activity) {
        return;
    }
    let Some(mut detail) = read_detail::<WaterSpiritDetailBin>(world, player, activity) else {
        return;
    };
    if *slot(&mut detail) == play_id {
        *slot(&mut detail) = 0;
        write_detail(world, player, activity, &detail);
    }
}

fn is_water_spirit(world: &World, activity: ActivityId) -> bool {
    let data = world.resource::<GameData>().0.clone();
    let row = data.activity().activities.get(activity.0);
    row.is_some_and(|row| row.activity_type.known() == Some(NewActivityType::WaterSpiritChallenge))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mp_play::toggle_scene_play;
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

    fn scene_play(harness: &mut Harness, change: ScenePlayChange, play_id: u32) {
        let player = harness.player;
        let activity = ActivityId(WATER_SPIRIT);
        toggle_scene_play(&mut harness.world, player, activity, play_id, change);
        harness.settle();
    }

    fn scene_plays(harness: &Harness) -> Vec<(ScenePlayChange, u32, Option<u32>)> {
        let toggles = harness.caught().scene_plays.iter();
        let toggles = toggles.map(|toggle| (toggle.change, toggle.play_id, toggle.replaces));
        toggles.collect()
    }

    #[test]
    fn a_scene_play_open_replaces_the_one_held_before_but_not_itself() {
        let mut harness = Harness::open(WATER_SPIRIT);

        scene_play(&mut harness, ScenePlayChange::Activate, 4);
        scene_play(&mut harness, ScenePlayChange::Open, 4);
        scene_play(&mut harness, ScenePlayChange::Open, 5);
        scene_play(&mut harness, ScenePlayChange::Open, 5);

        let expected = [
            (ScenePlayChange::Activate, 4, None),
            (ScenePlayChange::Open, 4, None),
            (ScenePlayChange::Open, 5, Some(4)),
            (ScenePlayChange::Open, 5, None),
        ];
        assert_eq!(scene_plays(&harness), expected);
    }

    #[test]
    fn settle_closes_the_held_scene_play_once() {
        let mut harness = Harness::open(WATER_SPIRIT);
        scene_play(&mut harness, ScenePlayChange::Open, 4);

        harness.apply_next(Vec::new());
        harness.apply_next(Vec::new());

        let closes = scene_plays(&harness).into_iter().skip(1);
        let closes: Vec<_> = closes.collect();
        assert_eq!(closes, [(ScenePlayChange::Close, 4, None)]);
    }

    #[test]
    fn a_closed_scene_play_is_forgotten_and_not_closed_again_at_settle() {
        let mut harness = Harness::open(WATER_SPIRIT);
        scene_play(&mut harness, ScenePlayChange::Open, 4);
        scene_play(&mut harness, ScenePlayChange::Close, 4);

        harness.apply_next(Vec::new());

        let expected = [
            (ScenePlayChange::Open, 4, None),
            (ScenePlayChange::Close, 4, None),
        ];
        assert_eq!(scene_plays(&harness), expected);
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
