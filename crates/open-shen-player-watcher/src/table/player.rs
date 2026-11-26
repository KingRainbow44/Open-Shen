use open_shen_player_core::basic::daily::{DailyReset, DailyRules, last_boundary};
use open_shen_player_core::basic::prop;
use open_shen_player_core::basic::props::PlayerProp;

use super::{Cx, crossed};
use crate::api::Step;
use crate::input::WatcherEvent;
use crate::state::WatcherConfig;

/// Official `LoginWatcher` and `AccumulateDailyLoginWatcher`, but only a later reset day counts.
pub(super) fn login(cx: &Cx, _: &WatcherConfig, event: &WatcherEvent) -> Option<Step> {
    let WatcherEvent::LoggedIn { last, now } = *event else {
        return None;
    };
    let rules = cx
        .world
        .get_resource::<DailyRules>()
        .copied()
        .unwrap_or_default();
    let today = last_boundary(now, rules);
    // An online refresh at a shifted clock counted that day; no login was stamped there.
    let reset_held = cx
        .world
        .get::<DailyReset>(cx.player)
        .is_some_and(|reset| reset.last_boundary > today);

    let new_day = last_boundary(last, rules) < today;
    (new_day && !reset_held).then_some(Step::Add(1))
}

/// Both refreshes count the login a watcher was added in, once.
pub(super) fn login_refresh(cx: &Cx, _: &WatcherConfig) -> Option<Step> {
    (cx.cur == 0).then_some(Step::Add(1))
}

/// Official `WorldLevelUpWatcher`: p0 the world level limit to reach.
pub(super) fn world_level_up(_: &Cx, config: &WatcherConfig, event: &WatcherEvent) -> Option<Step> {
    let WatcherEvent::WorldLevelLimitChanged { old, new } = *event else {
        return None;
    };
    let target = config.param(0).unwrap_or(0);
    crossed(old, new, target).then_some(Step::Add(1))
}

/// Reads the stored limit, which `level::refresh` raises at login, for `calcWorldLevelLimit`.
pub(super) fn world_level_up_refresh(cx: &Cx, config: &WatcherConfig) -> Option<Step> {
    let limit = prop(cx.world, cx.player, PlayerProp::WorldLevelLimit);
    let target = config.param(0).unwrap_or(0);
    (cx.cur == 0 && limit >= i64::from(target)).then_some(Step::Add(1))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use open_shen_ecs::prelude::WallClock;
    use open_shen_player_core::basic::daily::{DailyReset, DailyRules, last_boundary};
    use open_shen_player_core::basic::props::PlayerProp;
    use open_shen_player_core::basic::set_prop;
    use open_shen_resources::WatcherTriggerType;
    use open_shen_types::UnixMillis;

    use crate::input::WatcherEvent;
    use crate::state::{WatcherId, WatcherKind};
    use crate::testing::{Harness, config};

    const ID: WatcherId = WatcherId::new(WatcherKind::Reunion, 52001);
    /// 2026-11-17 12:00 UTC, past the 04:00 reset.
    const NOON: UnixMillis = UnixMillis(1_795_003_200_000);

    fn hours_after(hours: u64) -> UnixMillis {
        NOON.saturating_add(Duration::from_secs(hours * 3_600))
    }

    fn logged_in(harness: &mut Harness, last: UnixMillis, now: UnixMillis) {
        harness.feed(WatcherEvent::LoggedIn { last, now });
    }

    fn log_in_at(harness: &mut Harness, at: UnixMillis) {
        harness.world.insert_resource(WallClock::new(at));
        harness.login();
    }

    fn add_login_watcher(harness: &mut Harness) {
        harness.add(
            ID,
            &config(WatcherTriggerType::Login, ["", "", "", "", ""], 7),
        );
    }

    #[test]
    fn login_counts_its_own_add_then_each_login_on_another_reset_day() {
        for kind in [
            WatcherTriggerType::Login,
            WatcherTriggerType::AccumulateDailyLogin,
        ] {
            let mut harness = Harness::new();
            harness.add(ID, &config(kind, ["", "", "", "", ""], 7));
            assert_eq!(harness.progress(ID).unwrap().cur, 1, "{kind:?}");

            logged_in(&mut harness, NOON, hours_after(15));
            assert_eq!(harness.progress(ID).unwrap().cur, 1, "{kind:?}");
            logged_in(&mut harness, NOON, hours_after(16));
            logged_in(&mut harness, hours_after(16), hours_after(40));

            assert_eq!(harness.progress(ID).unwrap().cur, 3, "{kind:?}");
        }
    }

    #[test]
    fn a_login_after_a_rewind_counts_no_day_until_a_later_one() {
        let mut harness = Harness::new();
        harness.add(
            ID,
            &config(WatcherTriggerType::Login, ["", "", "", "", ""], 7),
        );

        logged_in(&mut harness, hours_after(40), hours_after(20));
        let rewound = harness.progress(ID).unwrap().cur;
        logged_in(&mut harness, hours_after(20), hours_after(40));

        assert_eq!((rewound, harness.progress(ID).unwrap().cur), (1, 2));
    }

    #[test]
    fn a_relog_after_a_shift_and_a_reset_counts_no_second_day() {
        let mut harness = Harness::new();
        log_in_at(&mut harness, NOON);
        add_login_watcher(&mut harness);
        log_in_at(&mut harness, hours_after(48));
        let shifted = harness.progress(ID).unwrap().cur;

        log_in_at(&mut harness, NOON);
        log_in_at(&mut harness, hours_after(24));

        assert_eq!((shifted, harness.progress(ID).unwrap().cur), (2, 2));
    }

    #[test]
    fn a_login_while_the_daily_reset_holds_a_later_day_counts_nothing() {
        let mut harness = Harness::new();
        log_in_at(&mut harness, NOON);
        add_login_watcher(&mut harness);
        let shifted_reset = DailyReset {
            last_boundary: last_boundary(hours_after(48), DailyRules::default()),
        };
        harness
            .world
            .entity_mut(harness.player)
            .insert(shifted_reset);

        log_in_at(&mut harness, hours_after(24));

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
    }

    #[test]
    fn a_login_watcher_added_during_a_login_counts_that_login_once() {
        let yesterday = UnixMillis(NOON.0 - 10 * 3_600_000);
        let restored = WatcherId::new(WatcherKind::Reunion, 52002);
        let mut harness = Harness::new();
        harness.set_dormant(restored, 1);

        for id in [ID, restored] {
            harness.add(
                id,
                &config(WatcherTriggerType::Login, ["", "", "", "", ""], 7),
            );
        }
        logged_in(&mut harness, yesterday, NOON);

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
        assert_eq!(harness.progress(restored).unwrap().cur, 2);
    }

    #[test]
    fn a_login_watcher_re_added_with_progress_gains_nothing_from_the_add() {
        let mut harness = Harness::new();
        harness.set_dormant(ID, 4);

        harness.add(
            ID,
            &config(WatcherTriggerType::Login, ["", "", "", "", ""], 7),
        );

        assert_eq!(harness.progress(ID).unwrap().cur, 4);
    }

    #[test]
    fn world_level_up_counts_the_limit_crossing_its_level() {
        let mut harness = Harness::new();
        let watcher = config(WatcherTriggerType::WorldLevelUp, ["3", "", "", "", ""], 1);
        harness.add(ID, &watcher);

        harness.feed(WatcherEvent::WorldLevelLimitChanged { old: 1, new: 2 });
        assert_eq!(harness.progress(ID).unwrap().cur, 0);
        harness.feed(WatcherEvent::WorldLevelLimitChanged { old: 2, new: 4 });

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
    }

    #[test]
    fn world_level_up_refreshes_from_the_stored_limit_and_follows_its_prop() {
        let mut harness = Harness::new();
        harness.run(|world, player| set_prop(world, player, PlayerProp::WorldLevelLimit, 3));
        let reached = WatcherId::new(WatcherKind::Achievement, 3003);
        let above = WatcherId::new(WatcherKind::Achievement, 3004);

        harness.add(
            reached,
            &config(WatcherTriggerType::WorldLevelUp, ["3", "", "", "", ""], 1),
        );
        harness.add(
            above,
            &config(WatcherTriggerType::WorldLevelUp, ["4", "", "", "", ""], 1),
        );
        assert_eq!(harness.progress(reached).unwrap().cur, 1);
        assert_eq!(harness.progress(above).unwrap().cur, 0);
        harness.run(|world, player| set_prop(world, player, PlayerProp::WorldLevelLimit, 4));

        assert_eq!(harness.progress(above).unwrap().cur, 1);
    }
}
