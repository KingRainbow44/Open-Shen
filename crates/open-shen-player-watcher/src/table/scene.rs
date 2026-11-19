use open_shen_player_core::team::facts::WorldFacts;

use super::{Cx, id_set};
use crate::api::Step;
use crate::input::{SceneClass, WatcherEvent};
use crate::state::WatcherConfig;

/// Official `KillGroupMonsterWatcher`: p0 lists the groups; the killer alone gets the event.
pub(super) fn kill_group(_: &Cx, config: &WatcherConfig, event: &WatcherEvent) -> Option<Step> {
    let WatcherEvent::MonsterKilled { group_id, .. } = *event else {
        return None;
    };
    id_set(config, 0)
        .contains(&group_id.0)
        .then_some(Step::Add(1))
}

/// Official `KillGroupSpecificMonsterWatcher`: p0 the group, p1 the config id.
pub(super) fn kill_group_specific(
    _: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::MonsterKilled {
        group_id,
        config_id,
    } = *event
    else {
        return None;
    };
    let matches = config.param(0) == Some(group_id.0) && config.param(1) == Some(config_id.0);
    matches.then_some(Step::Add(1))
}

/// Official `KilledByCertainMonsterWatcher`: p0 lists monster describe ids.
pub(super) fn killed_by_monster(
    _: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::AvatarKilled { describe_id } = *event else {
        return None;
    };
    id_set(config, 0)
        .contains(&describe_id)
        .then_some(Step::Add(1))
}

/// Official `EnterSceneNotDungeonWatcher`; entering a dungeon never takes it back.
pub(super) fn enter_scene_not_dungeon(
    _: &Cx,
    _: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::SceneEntered { scene } = *event else {
        return None;
    };
    (scene == SceneClass::Other).then_some(Step::Max(1))
}

pub(super) fn enter_scene_not_dungeon_refresh(cx: &Cx, _: &WatcherConfig) -> Option<Step> {
    let in_dungeon = cx
        .world
        .get::<WorldFacts>(cx.player)
        .is_some_and(|facts| facts.in_dungeon);
    (!in_dungeon).then_some(Step::Max(1))
}

#[cfg(test)]
mod tests {
    use open_shen_resources::WatcherTriggerType;
    use open_shen_types::{ConfigId, GroupId};

    use crate::input::{SceneClass, WatcherEvent};
    use crate::state::{WatcherId, WatcherKind};
    use crate::testing::{Harness, config};

    const ID: WatcherId = WatcherId::new(WatcherKind::MpPlay, 1);

    fn kill(harness: &mut Harness, group: u32, config_id: u32) {
        harness.feed(WatcherEvent::MonsterKilled {
            group_id: GroupId(group),
            config_id: ConfigId(config_id),
        });
    }

    #[test]
    fn kill_group_monster_counts_kills_in_the_listed_groups() {
        let mut harness = Harness::new();
        let watcher = config(
            WatcherTriggerType::KillGroupMonster,
            ["133002418,133002419", "", "", "", ""],
            5,
        );
        harness.add(ID, &watcher);

        kill(&mut harness, 133_002_418, 1);
        kill(&mut harness, 133_002_419, 2);
        kill(&mut harness, 133_002_420, 3);

        assert_eq!(harness.progress(ID).unwrap().cur, 2);
    }

    #[test]
    fn kill_group_specific_monster_needs_group_and_config() {
        let mut harness = Harness::new();
        let watcher = config(
            WatcherTriggerType::KillGroupSpecificMonster,
            ["133002418", "418001", "", "", ""],
            1,
        );
        harness.add(ID, &watcher);

        kill(&mut harness, 133_002_418, 418_002);
        assert_eq!(harness.progress(ID).unwrap().cur, 0);
        kill(&mut harness, 133_002_418, 418_001);

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
    }

    #[test]
    fn entering_a_dungeon_does_not_count_as_leaving_one() {
        let mut harness = Harness::new();
        harness.enter_dungeon();
        let watcher = config(
            WatcherTriggerType::EnterSceneNotDungeon,
            ["", "", "", "", ""],
            1,
        );
        harness.add(ID, &watcher);

        harness.feed(WatcherEvent::SceneEntered {
            scene: SceneClass::Dungeon,
        });
        assert_eq!(harness.progress(ID).unwrap().cur, 0);
        harness.feed(WatcherEvent::SceneEntered {
            scene: SceneClass::Other,
        });

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
    }
}
