use open_shen_ecs::prelude::*;
use open_shen_player_core::dungeon_records::{DungeonRecords, FirstPass, RunMode, WeeklyBossRules};
use open_shen_types::DungeonId;

use super::{Cx, id_set};
use crate::api::Step;
use crate::input::WatcherEvent;
use crate::state::WatcherConfig;

/// Official `FinishDungeonWatcher`: p0 the dungeons, empty for any.
pub(super) fn finish_dungeon(_: &Cx, config: &WatcherConfig, event: &WatcherEvent) -> Option<Step> {
    let WatcherEvent::DungeonFinished { dungeon_id, .. } = *event else {
        return None;
    };
    let dungeons = id_set(config, 0);

    (dungeons.is_empty() || dungeons.contains(&dungeon_id.0)).then_some(Step::Add(1))
}

/// Official `TakeDungeonFirstPassRewardWatcher`: a listed first pass rechecks every p0 dungeon.
pub(super) fn take_dungeon_first_pass_reward(
    cx: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::DungeonFinished {
        dungeon_id,
        first_pass: FirstPass::Yes,
        ..
    } = *event
    else {
        return None;
    };
    if !id_set(config, 0).contains(&dungeon_id.0) {
        return None;
    }

    take_dungeon_first_pass_reward_refresh(cx, config)
}

/// Raises to 1, not official's add of 1, so the re-add at each login cannot count twice.
pub(super) fn take_dungeon_first_pass_reward_refresh(
    cx: &Cx,
    config: &WatcherConfig,
) -> Option<Step> {
    let records = cx.world.get::<DungeonRecords>(cx.player)?;
    let all_passed = id_set(config, 0)
        .into_iter()
        .all(|dungeon| records.passed.contains(&DungeonId(dungeon)));

    all_passed.then_some(Step::Max(1))
}

/// Official `MpDungeonSucceedWatcher`: p0 the dungeon, 0 for any; co-op runs only.
pub(super) fn mp_dungeon_times(
    _: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::DungeonFinished {
        dungeon_id,
        mode: RunMode::Multi,
        ..
    } = *event
    else {
        return None;
    };
    let dungeon = config.param(0).unwrap_or(0);

    (dungeon == 0 || dungeon == dungeon_id.0).then_some(Step::Add(1))
}

/// Official `WeeklyBossKillWatcher` on a dungeon run: any weekly boss dungeon, params unread.
pub(super) fn weekly_boss_kill(cx: &Cx, _: &WatcherConfig, event: &WatcherEvent) -> Option<Step> {
    let WatcherEvent::DungeonFinished { dungeon_id, .. } = *event else {
        return None;
    };
    let data = &cx.world.resource::<GameData>().0;
    let rules = WeeklyBossRules::from_pack(data);

    rules.dungeons.contains(&dungeon_id).then_some(Step::Add(1))
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::dungeon_records::{DungeonRecords, FirstPass, RunMode};
    use open_shen_resources::WatcherTriggerType;
    use open_shen_types::DungeonId;

    use crate::input::WatcherEvent;
    use crate::state::{WatcherId, WatcherKind};
    use crate::testing::{Harness, WEEKLY_BOSS_DUNGEON, config};

    const ID: WatcherId = WatcherId::new(WatcherKind::BattlePass, 1);
    const DOMAIN: DungeonId = DungeonId(4022);
    const OTHER_DOMAIN: DungeonId = DungeonId(4023);

    fn finished(
        harness: &mut Harness,
        dungeon_id: DungeonId,
        first_pass: FirstPass,
        mode: RunMode,
    ) {
        harness.feed(WatcherEvent::DungeonFinished {
            dungeon_id,
            first_pass,
            mode,
        });
    }

    fn pass(harness: &mut Harness, dungeon: DungeonId) {
        harness.run(|world, player| {
            let mut entity = world.entity_mut(player);
            let mut records = entity.entry::<DungeonRecords>().or_default().into_mut();
            records.passed.insert(dungeon);
        });
    }

    #[test]
    fn finish_dungeon_counts_any_run_or_only_the_listed_dungeons() {
        let mut harness = Harness::new();
        let listed = WatcherId::new(WatcherKind::Investigation, 2);
        harness.add(
            ID,
            &config(WatcherTriggerType::FinishDungeon, ["", "", "", "", ""], 9),
        );
        harness.add(
            listed,
            &config(
                WatcherTriggerType::FinishDungeon,
                ["4022;4300", "", "", "", ""],
                9,
            ),
        );

        finished(&mut harness, DOMAIN, FirstPass::No, RunMode::Single);
        finished(&mut harness, OTHER_DOMAIN, FirstPass::No, RunMode::Multi);

        assert_eq!(harness.progress(ID).unwrap().cur, 2);
        assert_eq!(harness.progress(listed).unwrap().cur, 1);
    }

    #[test]
    fn take_dungeon_first_pass_reward_waits_for_every_listed_dungeon() {
        let mut harness = Harness::new();
        let watcher = config(
            WatcherTriggerType::TakeDungeonFirstPassReward,
            ["4022,4023", "", "", "", ""],
            1,
        );
        harness.add(ID, &watcher);

        pass(&mut harness, DOMAIN);
        finished(&mut harness, DOMAIN, FirstPass::Yes, RunMode::Single);
        assert_eq!(harness.progress(ID).unwrap().cur, 0);
        pass(&mut harness, OTHER_DOMAIN);
        finished(&mut harness, OTHER_DOMAIN, FirstPass::No, RunMode::Single);
        assert_eq!(harness.progress(ID).unwrap().cur, 0);
        finished(&mut harness, OTHER_DOMAIN, FirstPass::Yes, RunMode::Single);

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
    }

    #[test]
    fn take_dungeon_first_pass_reward_refreshes_from_the_passed_dungeons() {
        let mut harness = Harness::new();
        pass(&mut harness, DOMAIN);
        pass(&mut harness, OTHER_DOMAIN);

        harness.add(
            ID,
            &config(
                WatcherTriggerType::TakeDungeonFirstPassReward,
                ["4022,4023", "", "", "", ""],
                1,
            ),
        );

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
    }

    #[test]
    fn mp_dungeon_times_counts_co_op_runs_of_its_dungeon() {
        let mut harness = Harness::new();
        let any = WatcherId::new(WatcherKind::Achievement, 2);
        harness.add(
            ID,
            &config(
                WatcherTriggerType::MpDungeonTimes,
                ["4022", "", "", "", ""],
                5,
            ),
        );
        harness.add(
            any,
            &config(WatcherTriggerType::MpDungeonTimes, ["0", "", "", "", ""], 5),
        );

        finished(&mut harness, DOMAIN, FirstPass::No, RunMode::Multi);
        finished(&mut harness, OTHER_DOMAIN, FirstPass::No, RunMode::Multi);
        finished(&mut harness, DOMAIN, FirstPass::Yes, RunMode::Single);

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
        assert_eq!(harness.progress(any).unwrap().cur, 2);
    }

    #[test]
    fn weekly_boss_kill_counts_a_run_of_any_weekly_boss_dungeon() {
        let mut harness = Harness::new();
        let watcher = config(
            WatcherTriggerType::WeeklyBossKill,
            ["133002259:954", "", "", "", ""],
            3,
        );
        harness.add(ID, &watcher);

        finished(
            &mut harness,
            WEEKLY_BOSS_DUNGEON,
            FirstPass::No,
            RunMode::Multi,
        );
        finished(&mut harness, DOMAIN, FirstPass::No, RunMode::Single);

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
    }
}
