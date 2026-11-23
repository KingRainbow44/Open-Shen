//! Official `EffigyChallengeV2Activity`'s gallery settle: the room's finish watchers.

use open_shen_ecs::prelude::*;
use open_shen_player_watcher::{self as watcher, Step, WatcherConfig};
use open_shen_resources::{NewActivityType, WatcherTriggerType};
use open_shen_types::DungeonId;
use tracing::debug;

use crate::dungeon_context::opening_of_type;

/// The gallery and difficulty a won room reports.
struct FinishedRoom {
    gallery_id: u32,
    difficulty: u32,
}

/// Official `onGallerySettleEvent`: the room's finish watchers, its difficulty and below.
pub fn room_finished(
    world: &mut World,
    player: Entity,
    dungeon: DungeonId,
    difficulty: u32,
    gallery_id: u32,
) {
    if opening_of_type(world, player, NewActivityType::EffigyChallengeV2).is_none() {
        return;
    }
    let data = world.resource::<GameData>().0.clone();
    if data
        .activity()
        .effigy
        .v2_level_of_dungeon(dungeon)
        .is_none()
    {
        return debug!("effigy V2 room {gallery_id} settled off a V2 level dungeon {dungeon}");
    }

    let room = FinishedRoom {
        gallery_id,
        difficulty,
    };
    let kind = WatcherTriggerType::EffigyChallengeV2FinishRoom;
    watcher::report_with(world, player, kind, &room, finish_room_step);
}

/// Official `EffigyChallengeV2FinishRoomWatcher`: `param[0]` the gallery, `param[1]` the least.
fn finish_room_step(config: &WatcherConfig, room: &FinishedRoom) -> Option<Step> {
    let gallery = config.param(0) == Some(room.gallery_id);
    let hard_enough = room.difficulty >= config.param(1).unwrap_or(0);
    (gallery && hard_enough).then_some(Step::Add(1))
}

#[cfg(test)]
mod tests {
    use open_shen_player_watcher::{WatcherId, WatcherKind};

    use super::*;
    use crate::testing::*;

    fn cur(harness: &Harness, watcher_id: u32) -> u32 {
        let id = WatcherId::new(WatcherKind::Activity, watcher_id);
        let progress = watcher::progress(&harness.world, harness.player, id);
        progress.map_or(0, |progress| progress.cur)
    }

    fn finish(harness: &mut Harness, dungeon: DungeonId, difficulty: u32) {
        let player = harness.player;
        room_finished(
            &mut harness.world,
            player,
            dungeon,
            difficulty,
            V2_ROOM_GALLERY,
        );
        harness.settle();
    }

    #[test]
    fn a_finished_room_moves_its_watchers_up_to_its_difficulty() {
        let mut harness = Harness::open(EFFIGY_V2);

        finish(&mut harness, V2_NORMAL_DUNGEON, 0);
        assert_eq!(
            (
                cur(&harness, V2_ROOM_WATCHER),
                cur(&harness, V2_HARD_ROOM_WATCHER)
            ),
            (1, 0)
        );
        finish(&mut harness, V2_CHALLENGE_DUNGEON, HARD);

        assert_eq!(cur(&harness, V2_HARD_ROOM_WATCHER), 1);
    }

    #[test]
    fn a_room_off_a_v2_level_dungeon_moves_nothing() {
        let mut harness = Harness::open(EFFIGY_V2);

        finish(&mut harness, EFFIGY_DUNGEON, HARD);

        assert_eq!(cur(&harness, V2_HARD_ROOM_WATCHER), 0);
    }
}
