use open_shen_player_core::scene_progress;
use open_shen_player_core::team::facts::WorldFacts;
use open_shen_types::{PointId, SceneId};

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

/// Official `BattleForMonsterDieOrWatcher`: p0 lists monster ids; each hated kill of one counts.
pub(super) fn battle_for_monster_die_or(
    _: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::BossKilledByHate { monster_id } = *event else {
        return None;
    };
    id_set(config, 0)
        .contains(&monster_id.0)
        .then_some(Step::Add(1))
}

/// Official `BattleForMonsterDieAndWatcher`: done once every monster p0 lists fell to a hate kill.
pub(super) fn battle_for_monster_die_and(
    cx: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::BossKilledByHate { monster_id } = *event else {
        return None;
    };
    let listed = id_set(config, 0);
    let key = monster_id.0;
    let all_fell = listed
        .iter()
        .all(|id| *id == key || cx.vars.contains_key(id));
    let then = all_fell.then_some(1);

    if listed.contains(&key) {
        Some(Step::Mark { key, then })
    } else {
        then.map(Step::Set)
    }
}

/// Official `UnlockSpecificTransPointWatcher`: p0 the scene, p1 the point.
pub(super) fn unlock_specific_trans_point(
    _: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::PointUnlocked { scene_id, point_id } = *event else {
        return None;
    };
    let matches = config.param(0) == Some(scene_id.0) && config.param(1) == Some(point_id.0);
    matches.then_some(Step::Add(1))
}

/// Official reads the saved unlocks only; no live row names a point unlocked from the start.
pub(super) fn unlock_specific_trans_point_refresh(cx: &Cx, config: &WatcherConfig) -> Option<Step> {
    let scene = SceneId(config.param(0)?);
    let point = PointId(config.param(1)?);
    let unlocked = scene_progress::is_point_unlocked(cx.world, cx.player, scene, point);
    (cx.cur == 0 && unlocked).then_some(Step::Add(1))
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
    use open_shen_types::{ConfigId, GroupId, MonsterId};

    use crate::input::{SceneClass, WatcherEvent};
    use crate::state::{WatcherId, WatcherKind};
    use crate::testing::{Harness, OTHER_WAYPOINT, TEYVAT, WAYPOINT, config};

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

    const FIRST_BOSS: u32 = 21_020_101;
    const SECOND_BOSS: u32 = 22_010_101;

    fn hate_kill(harness: &mut Harness, monster_id: u32) {
        harness.feed(WatcherEvent::BossKilledByHate {
            monster_id: MonsterId(monster_id),
        });
    }

    #[test]
    fn battle_for_monster_die_or_counts_every_listed_kill() {
        let mut harness = Harness::new();
        let watcher = config(
            WatcherTriggerType::BattleForMonsterDieOr,
            ["21020101,22010101", "", "", "", ""],
            3,
        );
        harness.add(ID, &watcher);

        hate_kill(&mut harness, FIRST_BOSS);
        hate_kill(&mut harness, 21_010_101);
        hate_kill(&mut harness, FIRST_BOSS);
        hate_kill(&mut harness, SECOND_BOSS);

        assert_eq!(harness.progress(ID).unwrap().cur, 3);
    }

    #[test]
    fn battle_for_monster_die_and_waits_for_every_listed_monster() {
        let mut harness = Harness::new();
        let watcher = config(
            WatcherTriggerType::BattleForMonsterDieAnd,
            ["21020101,22010101", "", "", "", ""],
            1,
        );
        harness.add(ID, &watcher);

        hate_kill(&mut harness, FIRST_BOSS);
        hate_kill(&mut harness, FIRST_BOSS);
        hate_kill(&mut harness, 21_010_101);
        assert_eq!(harness.progress(ID).unwrap().cur, 0);
        hate_kill(&mut harness, SECOND_BOSS);

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
    }

    #[test]
    fn battle_for_monster_die_and_keeps_its_kills_while_dormant() {
        let mut harness = Harness::new();
        let watcher = config(
            WatcherTriggerType::BattleForMonsterDieAnd,
            ["21020101,22010101", "", "", "", ""],
            1,
        );
        harness.add(ID, &watcher);
        hate_kill(&mut harness, FIRST_BOSS);

        harness.run(|world, player| {
            let saved = crate::api::take(world, player, ID).unwrap();
            let mut watchers = world.get_mut::<crate::Watchers>(player).unwrap();
            watchers.dormant.insert(ID, saved);
        });
        harness.add(ID, &watcher);
        hate_kill(&mut harness, SECOND_BOSS);

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
    }

    fn waypoint_watcher() -> crate::WatcherConfig {
        config(
            WatcherTriggerType::UnlockSpecificTransPoint,
            ["3", "547", "", "", ""],
            1,
        )
    }

    #[test]
    fn unlock_specific_trans_point_counts_only_its_point() {
        let mut harness = Harness::new();
        harness.add(ID, &waypoint_watcher());

        harness.unlock_point(TEYVAT, OTHER_WAYPOINT);
        assert_eq!(harness.progress(ID).unwrap().cur, 0);
        harness.unlock_point(TEYVAT, WAYPOINT);

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
    }

    #[test]
    fn unlock_specific_trans_point_refreshes_from_an_unlocked_point() {
        let mut harness = Harness::new();
        harness.unlock_point(TEYVAT, WAYPOINT);

        harness.add(ID, &waypoint_watcher());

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
