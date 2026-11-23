//! Challenge triggers, fed to the world owner on a successful challenge.

use open_shen_types::DungeonId;

use super::{Cx, id_set};
use crate::api::Step;
use crate::input::{ChallengeSuccess, WatcherEvent};
use crate::state::WatcherConfig;

/// Official `FinishChallengeWatcher`: p0 `dungeon,group,challenge id`, p1 the scene, p2 the index.
pub(super) fn finish_challenge(
    _: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::ChallengeSucceeded(success) = event else {
        return None;
    };
    let [dungeon, group, challenge_id] = id_set(config, 0)[..] else {
        return None;
    };
    let place = if dungeon == 0 {
        config.param(1) == Some(success.scene_id.0)
    } else {
        success.dungeon_id == Some(DungeonId(dungeon))
    };
    let counts = place
        && group == success.group_id.0
        && is_challenge(success, challenge_id, config.param(2).unwrap_or(0));
    counts.then_some(Step::Add(1))
}

/// Official `FinishChallengeInDurationWatcher`: p0 the group, p1 the id, p2 the index, p3 seconds.
pub(super) fn finish_challenge_in_duration(
    _: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::ChallengeSucceeded(success) = event else {
        return None;
    };
    let in_time = success.duration_s <= config.param(3).unwrap_or(0);
    (in_time && is_group_challenge(success, config)).then_some(Step::Add(1))
}

/// Official `FinishChallengeLeftTimeWatcher`: as above, p3 the fewest seconds left.
pub(super) fn finish_challenge_left_time(
    _: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::ChallengeSucceeded(success) = event else {
        return None;
    };
    let in_time = success.left_time_s >= config.param(3).unwrap_or(0);
    (in_time && is_group_challenge(success, config)).then_some(Step::Add(1))
}

/// p0 the group, then the challenge id (p1) or, when that is 0, the index (p2).
fn is_group_challenge(success: &ChallengeSuccess, config: &WatcherConfig) -> bool {
    let challenge_id = config.param(1).unwrap_or(0);
    let index = config.param(2).unwrap_or(0);
    config.param(0) == Some(success.group_id.0) && is_challenge(success, challenge_id, index)
}

/// Official matches the challenge id when given, else the index.
fn is_challenge(success: &ChallengeSuccess, challenge_id: u32, index: u32) -> bool {
    if challenge_id == 0 {
        success.index == index
    } else {
        success.challenge_id == challenge_id
    }
}

#[cfg(test)]
mod tests {
    use open_shen_resources::WatcherTriggerType;
    use open_shen_types::{DungeonId, GroupId, SceneId};

    use crate::input::{ChallengeSuccess, WatcherEvent};
    use crate::state::{WatcherId, WatcherKind};
    use crate::testing::{Harness, config};

    const ID: WatcherId = WatcherId::new(WatcherKind::Activity, 1);

    fn success() -> ChallengeSuccess {
        ChallengeSuccess {
            dungeon_id: None,
            scene_id: SceneId(3),
            group_id: GroupId(133_220_053),
            challenge_id: 111_167,
            index: 101,
            duration_s: 100,
            left_time_s: 60,
        }
    }

    fn cur_after(params: [&str; 5], successes: &[ChallengeSuccess]) -> u32 {
        let mut harness = Harness::new();
        let kind = match params[3] {
            "" => WatcherTriggerType::FinishChallenge,
            _ => WatcherTriggerType::FinishChallengeInDuration,
        };
        harness.add(ID, &config(kind, params, 10));
        for success in successes {
            harness.feed(WatcherEvent::ChallengeSucceeded(*success));
        }
        harness.progress(ID).unwrap().cur
    }

    #[test]
    fn finish_challenge_matches_the_scene_group_and_index_outside_a_dungeon() {
        let other_index = ChallengeSuccess {
            index: 102,
            ..success()
        };
        let other_scene = ChallengeSuccess {
            scene_id: SceneId(5),
            ..success()
        };
        let params = ["0,133220053,0", "3", "101", "", ""];

        assert_eq!(cur_after(params, &[success(), other_index, other_scene]), 1);
    }

    #[test]
    fn finish_challenge_matches_the_dungeon_and_challenge_id_when_given() {
        let in_dungeon = ChallengeSuccess {
            dungeon_id: Some(DungeonId(6131)),
            scene_id: SceneId(20_001),
            challenge_id: 1,
            index: 7,
            ..success()
        };
        let params = ["6131,133220053,1", "", "", "", ""];

        assert_eq!(cur_after(params, &[in_dungeon, success()]), 1);
    }

    #[test]
    fn finish_challenge_in_duration_needs_the_time_within_its_limit() {
        let slow = ChallengeSuccess {
            duration_s: 121,
            ..success()
        };
        let params = ["133220053", "111167", "101", "120", ""];

        assert_eq!(cur_after(params, &[success(), slow]), 1);
    }

    #[test]
    fn a_zero_challenge_id_matches_by_index() {
        let other_id = ChallengeSuccess {
            challenge_id: 5,
            ..success()
        };
        let params = ["133220053", "0", "101", "120", ""];

        assert_eq!(cur_after(params, &[other_id]), 1);
    }

    #[test]
    fn finish_challenge_left_time_needs_at_least_its_seconds_left() {
        let mut harness = Harness::new();
        let watcher = config(
            WatcherTriggerType::FinishChallengeLeftTime,
            ["133220053", "111167", "101", "60", ""],
            10,
        );
        harness.add(ID, &watcher);
        let late = ChallengeSuccess {
            left_time_s: 59,
            ..success()
        };

        harness.feed(WatcherEvent::ChallengeSucceeded(success()));
        harness.feed(WatcherEvent::ChallengeSucceeded(late));

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
    }
}
