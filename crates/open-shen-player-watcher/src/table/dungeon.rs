use open_shen_ecs::prelude::{Avatar, owner_of};
use open_shen_player_core::avatar::AvatarCore;
use open_shen_player_core::dungeon_records::{DungeonRecords, FirstPass, RunMode};
use open_shen_player_core::team::facts::FieldAvatars;
use open_shen_types::DungeonId;

use super::{Cx, id_set};
use crate::api::Step;
use crate::input::{WatcherEvent, WeeklyBoss};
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

/// Official `WeeklyBossKillWatcher`: any weekly boss domain run, or a listed `group:config` kill.
pub(super) fn weekly_boss_kill(
    _: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::WeeklyBossKilled(boss) = *event else {
        return None;
    };
    let WeeklyBoss::World {
        group_id,
        config_id,
    } = boss
    else {
        return Some(Step::Add(1));
    };

    let listed = config.params[0].split(';').any(|entry| {
        let pair = entry.trim().split_once(':');
        pair.is_some_and(|(group, config)| {
            group.trim().parse() == Ok(group_id.0) && config.trim().parse() == Ok(config_id.0)
        })
    });
    listed.then_some(Step::Add(1))
}

/// Official `WorldBossRewardWatcher`: each open-world boss chest take.
pub(super) fn world_boss_reward(_: &Cx, _: &WatcherConfig, event: &WatcherEvent) -> Option<Step> {
    (*event == WatcherEvent::BossChestTaken).then_some(Step::Add(1))
}

/// With p0 `is_trace_back`, the lifetime takes; official adds `progress - total`, which wraps.
pub(super) fn world_boss_reward_refresh(cx: &Cx, config: &WatcherConfig) -> Option<Step> {
    if config.param(0).unwrap_or(0) == 0 {
        return None;
    }
    let records = cx.world.get::<DungeonRecords>(cx.player)?;

    Some(Step::Max(records.boss_chests.total))
}

/// Official `DoneDungeonWithSameElementAvatarsWatcher`: p0 the avatars of one element.
pub(super) fn done_dungeon_with_same_element_avatars(
    _: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::DungeonTeamDone {
        most_of_one_element,
    } = *event
    else {
        return None;
    };
    (most_of_one_element >= config.param(0)?).then_some(Step::Add(1))
}

/// Official `LevelAvatarFinishDungeonCountWatcher`; assumed p0 level, p1 avatars, p2 dungeons.
pub(super) fn level_avatar_finish_dungeon_count(
    cx: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::DungeonFinished { dungeon_id, .. } = *event else {
        return None;
    };
    if !id_set(config, 2).contains(&dungeon_id.0) {
        return None;
    }

    let level = config.param(0).unwrap_or(0);
    let avatars = id_set(config, 1);
    let field = cx.world.get_resource::<FieldAvatars>()?;
    let satisfied = field.0.iter().any(|&avatar| {
        let own = owner_of(cx.world, avatar).is_some_and(|(owner, _)| owner == cx.player);
        let at_level = cx
            .world
            .get::<AvatarCore>(avatar)
            .is_some_and(|core| core.level >= level);
        let listed = cx
            .world
            .get::<Avatar>(avatar)
            .is_some_and(|row| avatars.contains(&row.avatar_id.0));
        own && at_level && listed
    });

    satisfied.then_some(Step::Add(1))
}

/// Official `DungeonEntryToBeExploredWatcher`: p0 the entrance's scene point.
pub(super) fn dungeon_entry_to_be_explored(
    _: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::DungeonEntryToBeExplored { point_id } = *event else {
        return None;
    };
    (config.param(0)? == point_id.0).then_some(Step::Add(1))
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::avatar::AvatarCore;
    use open_shen_player_core::dungeon_records::{DungeonRecords, FirstPass, RunMode};
    use open_shen_player_core::event::{PlayerEventKind, emit_player};
    use open_shen_player_core::team::facts::FieldAvatars;
    use open_shen_resources::WatcherTriggerType;
    use open_shen_types::{ConfigId, DungeonId, GroupId, PointId};

    use crate::input::{WatcherEvent, WeeklyBoss};
    use crate::state::{WatcherId, WatcherKind};
    use crate::testing::{BOWMAN, Harness, SWORDSMAN, WEEKLY_BOSS_DUNGEON, config};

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

    fn domain_run(harness: &mut Harness, dungeon_id: DungeonId) {
        let kind = PlayerEventKind::DungeonFinished {
            dungeon_id,
            first_pass: FirstPass::No,
            mode: RunMode::Single,
        };
        harness.run(|world, player| emit_player(world, player, kind));
    }

    fn weekly_boss_watcher(harness: &mut Harness) {
        let watcher = config(
            WatcherTriggerType::WeeklyBossKill,
            ["133002259:954", "", "", "", ""],
            3,
        );
        harness.add(ID, &watcher);
    }

    #[test]
    fn weekly_boss_kill_counts_a_run_of_any_weekly_boss_dungeon() {
        let mut harness = Harness::new();
        weekly_boss_watcher(&mut harness);

        domain_run(&mut harness, WEEKLY_BOSS_DUNGEON);
        domain_run(&mut harness, DOMAIN);

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
    }

    #[test]
    fn weekly_boss_kill_counts_only_a_listed_open_world_boss() {
        let mut harness = Harness::new();
        weekly_boss_watcher(&mut harness);
        let kill = |config_id| {
            WatcherEvent::WeeklyBossKilled(WeeklyBoss::World {
                group_id: GroupId(133_002_259),
                config_id: ConfigId(config_id),
            })
        };

        harness.feed(kill(954));
        harness.feed(kill(955));
        harness.feed(WatcherEvent::WeeklyBossKilled(WeeklyBoss::World {
            group_id: GroupId(133_002_260),
            config_id: ConfigId(954),
        }));

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
    }

    fn take_boss_chests(harness: &mut Harness, total: u32) {
        harness.run(|world, player| {
            let mut entity = world.entity_mut(player);
            let mut records = entity.entry::<DungeonRecords>().or_default().into_mut();
            records.boss_chests.total = total;
        });
    }

    #[test]
    fn world_boss_reward_counts_each_take_and_a_trace_back_one_starts_at_the_lifetime_takes() {
        let mut harness = Harness::new();
        let traced = WatcherId::new(WatcherKind::Investigation, 2);
        take_boss_chests(&mut harness, 3);
        let watcher = |trace_back| {
            config(
                WatcherTriggerType::WorldBossReward,
                [trace_back, "", "", "", ""],
                9,
            )
        };

        harness.add(ID, &watcher("0"));
        harness.add(traced, &watcher("1"));
        assert_eq!(harness.progress(ID).unwrap().cur, 0);
        assert_eq!(harness.progress(traced).unwrap().cur, 3);
        harness.emit(PlayerEventKind::BossChestTaken);

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
        assert_eq!(harness.progress(traced).unwrap().cur, 4);
    }

    fn same_element(count: &str) -> crate::WatcherConfig {
        config(
            WatcherTriggerType::DoneDungeonWithSameElementAvatars,
            [count, "", "", "", ""],
            1,
        )
    }

    #[test]
    fn a_domain_won_with_enough_avatars_of_one_element_counts() {
        let mut harness = Harness::new();
        harness.obtain_avatar(BOWMAN);
        harness.obtain_avatar(SWORDSMAN);
        let field = vec![harness.avatar(BOWMAN), harness.avatar(SWORDSMAN)];
        harness.world.insert_resource(FieldAvatars(field));
        let three = WatcherId::new(WatcherKind::Investigation, 2);
        harness.add(ID, &same_element("2"));
        harness.add(three, &same_element("3"));

        let kind = PlayerEventKind::DungeonFinished {
            dungeon_id: DOMAIN,
            first_pass: FirstPass::No,
            mode: RunMode::Single,
        };
        harness.emit(kind);

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
        assert_eq!(harness.progress(three).unwrap().cur, 0);
    }

    fn level_avatar(avatars: &str, dungeons: &str) -> crate::WatcherConfig {
        config(
            WatcherTriggerType::LevelAvatarFinishDungeonCount,
            ["20", avatars, dungeons, "", ""],
            3,
        )
    }

    #[test]
    fn a_listed_domain_won_with_a_listed_avatar_at_the_level_counts() {
        let mut harness = Harness::new();
        harness.obtain_avatar(BOWMAN);
        harness.obtain_avatar(SWORDSMAN);
        let (bowman, swordsman) = (harness.avatar(BOWMAN), harness.avatar(SWORDSMAN));
        harness.world.get_mut::<AvatarCore>(bowman).unwrap().level = 19;
        harness
            .world
            .get_mut::<AvatarCore>(swordsman)
            .unwrap()
            .level = 20;
        harness
            .world
            .insert_resource(FieldAvatars(vec![bowman, swordsman]));
        let both = format!("{};{}", BOWMAN.0, SWORDSMAN.0);
        let bowman_only = WatcherId::new(WatcherKind::Investigation, 2);
        let no_domain = WatcherId::new(WatcherKind::Investigation, 3);
        harness.add(ID, &level_avatar(&both, "4022;4300"));
        harness.add(bowman_only, &level_avatar(&BOWMAN.0.to_string(), "4022"));
        harness.add(no_domain, &level_avatar(&both, ""));

        domain_run(&mut harness, OTHER_DOMAIN);
        assert_eq!(harness.progress(ID).unwrap().cur, 0);
        domain_run(&mut harness, DOMAIN);

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
        assert_eq!(harness.progress(bowman_only).unwrap().cur, 0);
        assert_eq!(harness.progress(no_domain).unwrap().cur, 0);
    }

    #[test]
    fn a_listed_avatar_off_the_field_does_not_count() {
        let mut harness = Harness::new();
        harness.obtain_avatar(BOWMAN);
        harness.obtain_avatar(SWORDSMAN);
        let (bowman, swordsman) = (harness.avatar(BOWMAN), harness.avatar(SWORDSMAN));
        harness
            .world
            .get_mut::<AvatarCore>(swordsman)
            .unwrap()
            .level = 90;
        harness.world.insert_resource(FieldAvatars(vec![bowman]));
        harness.add(ID, &level_avatar(&SWORDSMAN.0.to_string(), "4022"));

        domain_run(&mut harness, DOMAIN);

        assert_eq!(harness.progress(ID).unwrap().cur, 0);
    }

    #[test]
    fn dungeon_entry_to_be_explored_counts_its_entrance() {
        let mut harness = Harness::new();
        let watcher = config(
            WatcherTriggerType::DungeonEntryToBeExplored,
            ["50", "", "", "", ""],
            1,
        );
        harness.add(ID, &watcher);

        for point_id in [131, 50] {
            harness.feed(WatcherEvent::DungeonEntryToBeExplored {
                point_id: PointId(point_id),
            });
        }

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
    }
}
