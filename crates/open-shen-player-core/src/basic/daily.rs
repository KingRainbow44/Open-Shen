use open_shen_ecs::prelude::*;
use open_shen_proto::game::ServerTimeNotify;
use open_shen_types::{TimeZone, UnixMillis};
use tracing::{error, warn};

use super::audit;
use super::resin::{self, ResinRecord};
use crate::event::{PlayerEventKind, emit_player};

/// The last reset boundary the player passed; 0 before the first.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DailyReset {
    pub last_boundary: UnixMillis,
}

/// Runtime only: this login passed a reset boundary.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct FirstLoginToday;

/// From `[game.daily]`; one value per region, so all its players roll over together.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct DailyRules {
    pub reset_hour: u8,
    pub timezone: TimeZone,
}

impl Default for DailyRules {
    fn default() -> Self {
        Self { reset_hour: 4, timezone: TimeZone::default() }
    }
}

/// The first reset boundary strictly after `now`.
pub fn next_boundary(now: UnixMillis, rules: DailyRules) -> UnixMillis {
    boundary_of(boundary_day(now, rules) + 1, rules)
}

/// The last reset boundary at or before `at`.
pub fn last_boundary(at: UnixMillis, rules: DailyRules) -> UnixMillis {
    boundary_of(boundary_day(at, rules), rules)
}

/// Whole boundaries crossed in `(last, now]`; none for a `last` on a later day.
pub fn boundaries_crossed(last: UnixMillis, now: UnixMillis, rules: DailyRules) -> u32 {
    let crossed = boundary_day(now, rules) - boundary_day(last, rules);
    crossed.clamp(0, i64::from(u32::MAX)) as u32
}

/// Official `getBeginTimeByOpenDay`: the begin for day 1, else the reset starting that day.
pub fn begin_secs_by_open_day(open_day: u32, begin: UnixMillis, rules: DailyRules) -> u32 {
    let at = if open_day <= 1 {
        begin
    } else {
        let first = last_boundary(begin, rules);
        (1..open_day).fold(first, |at, _| next_boundary(at, rules))
    };

    u32::try_from(at.as_secs()).unwrap_or(u32::MAX)
}

/// Calendar month, `year * 12 + month`, of the local date at `at`.
pub(crate) fn local_month(at: UnixMillis, rules: DailyRules) -> u32 {
    let (year, month, _) = local_date(at, rules);
    (year * 12 + i64::from(month)).max(0) as u32
}

/// Year, month and day of the local calendar date at `at`, turning at midnight.
pub(crate) fn local_date(at: UnixMillis, rules: DailyRules) -> (i64, u32, u32) {
    civil_date(rules.timezone.local_day(at, 0))
}

/// The local day of the Monday whose reset opens `at`'s week.
pub(crate) fn local_week(at: UnixMillis, rules: DailyRules) -> i64 {
    rules.timezone.monday(at, reset_ms(rules))
}

/// Index of the last boundary at or before `at`, counted in local days.
fn boundary_day(at: UnixMillis, rules: DailyRules) -> i64 {
    rules.timezone.local_day(at, reset_ms(rules))
}

fn boundary_of(day: i64, rules: DailyRules) -> UnixMillis {
    rules.timezone.day_start(day, reset_ms(rules))
}

fn reset_ms(rules: DailyRules) -> i64 {
    i64::from(rules.reset_hour) * 3_600_000
}

/// Howard Hinnant's `civil_from_days`.
fn civil_date(days: i64) -> (i64, u32, u32) {
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month as u32, day as u32)
}

pub(crate) fn on_spawned(world: &mut World, player: Entity) {
    if refresh(world, player) > 0 {
        world.entity_mut(player).insert(FirstLoginToday);
    }
    schedule_next(world, player);
}

/// The reset itself; a new account only stamps, a saved boundary after now holds.
fn refresh(world: &mut World, player: Entity) -> u32 {
    let rules = *world.resource::<DailyRules>();
    let now = world.resource::<WallClock>().now();
    let Some(reset) = world.get::<DailyReset>(player).copied() else {
        return 0;
    };
    let last_boundary = last_boundary(now, rules);
    if reset.last_boundary == UnixMillis(0) {
        stamp_new_account(world, player, last_boundary);
        return 0;
    }
    if reset.last_boundary > last_boundary {
        warn!(
            "daily reset of {player} was at {} ms, after now; held until the clock passes it",
            reset.last_boundary.0
        );
    }
    let boundaries = boundaries_crossed(reset.last_boundary, now, rules);
    if boundaries == 0 {
        return 0;
    }
    roll_over(world, player, last_boundary, boundaries);
    boundaries
}

/// Official `Player::login` skips a new player's refresh; `onFirstLogin` stamps its time.
fn stamp_new_account(world: &mut World, player: Entity, last_boundary: UnixMillis) {
    let month = local_month(last_boundary, *world.resource::<DailyRules>());

    let mut entity = world.entity_mut(player);
    entity.insert(DailyReset { last_boundary });
    if let Some(mut audits) = entity.get_mut::<audit::ContentAudits>() {
        audits.month = month;
    }
}

/// The console's `daily refresh`: today's reset now, a later saved boundary pulled back to now's.
pub fn force_refresh(world: &mut World, player: Entity) -> Option<UnixMillis> {
    let held = world.get::<DailyReset>(player)?.last_boundary;
    let rules = *world.resource::<DailyRules>();
    let now = world.resource::<WallClock>().now();

    roll_over(world, player, last_boundary(now, rules), 1);
    announce_refresh(world, player);
    audit::auto_pass(world, player, now);

    Some(held)
}

fn roll_over(world: &mut World, player: Entity, last_boundary: UnixMillis, boundaries: u32) {
    let month = local_month(last_boundary, *world.resource::<DailyRules>());

    let mut entity = world.entity_mut(player);
    entity.insert(DailyReset { last_boundary });
    if let Some(mut resin) = entity.get_mut::<ResinRecord>() {
        resin.bought_today = 0;
    }

    audit::monthly_refresh(world, player, month);
    emit_player(world, player, PlayerEventKind::DailyRefresh { boundaries });
}

/// What a player online at a boundary is sent: the resin buy count, then the server time.
fn announce_refresh(world: &mut World, player: Entity) {
    resin::on_changed(world, player);

    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };
    let server_time = world.resource::<WallClock>().now().0;
    let notify = ServerTimeNotify { server_time, ..Default::default() };
    send(world, Recipient::Player(uid), notify);
}

fn schedule_next(world: &mut World, player: Entity) {
    let rules = *world.resource::<DailyRules>();
    let now = world.resource::<WallClock>().now();
    let spec = TimerSpec {
        clock: Clock::Wall,
        delay: next_boundary(now, rules).saturating_since(now),
        repeat: Repeat::Once,
        owner: player,
        callback: on_boundary,
        payload: 0,
    };
    if let Err(error) = schedule(world, spec) {
        error!("daily reset timer for {player} not scheduled: {error}");
    }
}

fn on_boundary(world: &mut World, fired: Fired) {
    let player = fired.owner;
    if refresh(world, player) > 0 {
        announce_refresh(world, player);
    }
    let now = world.resource::<WallClock>().now();
    audit::auto_pass(world, player, now);
    schedule_next(world, player);
}

#[cfg(test)]
mod tests {
    use open_shen_proto::MessageKind;
    use open_shen_proto::game::{ActionReasonType, ResinChangeNotify};
    use open_shen_types::ItemCount;

    use super::*;
    use crate::basic::audit::{AuditKind, AuditRules, ContentAudits};
    use crate::basic::profile::Profile;
    use crate::basic::resin::ResinRules;
    use crate::basic::testing::{Harness, NOW};
    use crate::item::Currency;

    const HOUR: u64 = 3_600_000;
    /// 2026-11-18 00:00 UTC.
    const MIDNIGHT: UnixMillis = UnixMillis(NOW.0 - 12 * HOUR);

    fn hours(base: UnixMillis, hours: i64) -> UnixMillis {
        UnixMillis(base.0.checked_add_signed(hours * HOUR as i64).unwrap())
    }

    #[test]
    fn next_boundary_is_four_in_the_morning_in_the_configured_zone() {
        let utc = DailyRules::default();
        assert_eq!(next_boundary(MIDNIGHT, utc), hours(MIDNIGHT, 4));
        assert_eq!(next_boundary(hours(MIDNIGHT, 4), utc), hours(MIDNIGHT, 28));
        assert_eq!(next_boundary(NOW, utc), hours(MIDNIGHT, 28));

        let asia = DailyRules {
            reset_hour: 4,
            timezone: "Asia/Shanghai".parse().unwrap(),
        };
        assert_eq!(next_boundary(MIDNIGHT, asia), hours(MIDNIGHT, 20));
        let america = DailyRules {
            reset_hour: 4,
            timezone: "Etc/GMT+5".parse().unwrap(),
        };
        assert_eq!(next_boundary(MIDNIGHT, america), hours(MIDNIGHT, 9));
    }

    #[test]
    fn the_reset_stays_at_four_local_across_both_dst_changes() {
        let new_york = DailyRules {
            reset_hour: 4,
            timezone: "America/New_York".parse().unwrap(),
        };
        // 2026-03-08 and 2026-11-01, 00:00 UTC; New York springs forward, then falls back.
        let spring = UnixMillis(1_772_928_000_000);
        let fall = UnixMillis(1_793_491_200_000);

        assert_eq!(last_boundary(spring, new_york), hours(spring, 9 - 24));
        assert_eq!(next_boundary(spring, new_york), hours(spring, 8));
        assert_eq!(next_boundary(hours(spring, 8), new_york), hours(spring, 32));
        assert_eq!(last_boundary(fall, new_york), hours(fall, 8 - 24));
        assert_eq!(next_boundary(fall, new_york), hours(fall, 9));
        assert_eq!(
            boundaries_crossed(hours(fall, 8 - 24), hours(fall, 9), new_york),
            1
        );
    }

    #[test]
    fn a_week_offline_crosses_seven_boundaries_and_emits_one_refresh() {
        let rules = DailyRules::default();
        let last = hours(MIDNIGHT, 4 - 7 * 24);
        assert_eq!(boundaries_crossed(last, NOW, rules), 7);

        let mut harness = Harness::spawned();
        harness.settle();
        let envelope = harness.snapshot();
        let week_later = hours(NOW, 7 * 24);
        let mut harness = Harness::restored(&envelope, week_later, false);
        harness.settle();
        assert_eq!(
            harness
                .events()
                .iter()
                .filter(|kind| matches!(kind, PlayerEventKind::DailyRefresh { .. }))
                .cloned()
                .collect::<Vec<_>>(),
            [PlayerEventKind::DailyRefresh { boundaries: 7 }]
        );
        assert!(
            harness
                .world
                .get::<FirstLoginToday>(harness.player)
                .is_some()
        );
    }

    #[test]
    fn a_login_on_the_same_day_crosses_nothing() {
        let rules = DailyRules::default();
        assert_eq!(boundaries_crossed(hours(MIDNIGHT, 4), NOW, rules), 0);
        assert_eq!(boundaries_crossed(hours(MIDNIGHT, 3), NOW, rules), 1);

        let mut harness = Harness::spawned();
        let envelope = harness.snapshot();
        let mut harness = Harness::restored(&envelope, hours(NOW, 2), false);
        harness.settle();
        assert!(
            !harness
                .events()
                .iter()
                .any(|kind| matches!(kind, PlayerEventKind::DailyRefresh { .. }))
        );
        assert!(
            harness
                .world
                .get::<FirstLoginToday>(harness.player)
                .is_none()
        );
    }

    #[test]
    fn a_stamp_on_a_later_day_crosses_no_boundary() {
        let rules = DailyRules::default();
        let (tomorrow, next_week) = (hours(MIDNIGHT, 28), hours(MIDNIGHT, 4 + 7 * 24));

        assert_eq!(boundaries_crossed(tomorrow, NOW, rules), 0);
        assert_eq!(boundaries_crossed(next_week, NOW, rules), 0);
    }

    fn refreshes(harness: &Harness) -> usize {
        let events = harness.events().into_iter();
        events
            .filter(|kind| matches!(kind, PlayerEventKind::DailyRefresh { .. }))
            .count()
    }

    #[test]
    fn a_login_before_a_later_saved_boundary_holds_it_and_refreshes_nothing() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let future = hours(MIDNIGHT, 4 + 10 * 24);
        harness
            .world
            .entity_mut(player)
            .insert(DailyReset { last_boundary: future });
        let envelope = harness.snapshot();

        let mut harness = Harness::restored(&envelope, NOW, false);
        harness.settle();

        let reset = harness.world.get::<DailyReset>(harness.player).unwrap();
        assert_eq!(reset.last_boundary, future);
        assert_eq!(refreshes(&harness), 0);
        let first_today = harness.world.get::<FirstLoginToday>(harness.player);
        assert!(first_today.is_none());
    }

    #[test]
    fn the_boundary_timer_waits_for_the_clock_to_pass_a_later_saved_boundary() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        harness.settle();
        let future = hours(MIDNIGHT, 4 + 2 * 24);
        harness
            .world
            .entity_mut(player)
            .insert(DailyReset { last_boundary: future });

        let mut seen = Vec::new();
        for at in [28, 52, 76] {
            harness.set_now(hours(MIDNIGHT, at));
            fire_due(&mut harness.world, &mut |_| {});
            harness.settle();
            let reset = harness.world.get::<DailyReset>(player).unwrap();
            seen.push((refreshes(&harness), reset.last_boundary));
        }

        let expected = [(0, future), (0, future), (1, hours(MIDNIGHT, 76))];
        assert_eq!(seen, expected);
        assert_eq!(next_deadline(&harness.world), Some(hours(MIDNIGHT, 100)));
    }

    #[test]
    fn a_relog_after_a_shift_and_a_reset_refreshes_only_once_the_shifted_day_passed() {
        let mut harness = Harness::spawned();
        harness.settle();
        harness.set_now(hours(NOW, 24));
        fire_due(&mut harness.world, &mut |_| {});
        harness.settle();
        let resin = harness.world.get_mut::<ResinRecord>(harness.player);
        resin.unwrap().bought_today = 2;
        rewind_wall_clock(&mut harness.world, NOW);
        let envelope = harness.snapshot();

        let mut relogged = Harness::restored(&envelope, NOW, false);
        let bought = |harness: &Harness| {
            let resin = harness.world.get::<ResinRecord>(harness.player).unwrap();
            resin.bought_today
        };
        let mut seen = vec![(refreshes(&relogged), bought(&relogged))];
        for at in [28, 52] {
            relogged.set_now(hours(MIDNIGHT, at));
            fire_due(&mut relogged.world, &mut |_| {});
            relogged.settle();
            seen.push((refreshes(&relogged), bought(&relogged)));
        }

        assert_eq!(seen, [(0, 2), (0, 2), (1, 0)]);
    }

    #[test]
    fn a_forced_refresh_pulls_a_later_saved_boundary_back_and_refreshes_once() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let future = hours(MIDNIGHT, 4 + 10 * 24);
        harness
            .world
            .entity_mut(player)
            .insert(DailyReset { last_boundary: future });
        let mut resin = harness.world.get_mut::<ResinRecord>(player).unwrap();
        resin.bought_today = 2;
        harness.settle();
        harness.sent();
        let before = refreshes(&harness);

        let held = force_refresh(&mut harness.world, player);
        harness.settle();

        let reset = harness.world.get::<DailyReset>(player).unwrap();
        let resin = harness.world.get::<ResinRecord>(player).unwrap();
        assert_eq!(held, Some(future));
        assert_eq!(reset.last_boundary, hours(MIDNIGHT, 4));
        assert_eq!(resin.bought_today, 0);
        assert_eq!(refreshes(&harness), before + 1);
        let mut events = harness.events().into_iter();
        let last = events.rfind(|kind| matches!(kind, PlayerEventKind::DailyRefresh { .. }));
        assert_eq!(last, Some(PlayerEventKind::DailyRefresh { boundaries: 1 }));
        let kinds: Vec<_> = harness.sent().iter().map(|packet| packet.kind()).collect();
        assert_eq!(
            kinds,
            [
                MessageKind::ResinChangeNotify,
                MessageKind::ServerTimeNotify
            ]
        );

        harness.set_now(hours(MIDNIGHT, 28));
        fire_due(&mut harness.world, &mut |_| {});
        harness.settle();
        let reset = harness.world.get::<DailyReset>(player).unwrap();
        assert_eq!(reset.last_boundary, hours(MIDNIGHT, 28));
        assert_eq!(refreshes(&harness), before + 2);
    }

    #[test]
    fn a_new_account_skips_the_login_refresh_but_stamps_today() {
        let mut harness = Harness::spawned();
        harness.settle();
        let player = harness.player;

        assert_eq!(refreshes(&harness), 0);
        assert!(harness.world.get::<FirstLoginToday>(player).is_none());
        let reset = harness.world.get::<DailyReset>(player).unwrap();
        assert_eq!(reset.last_boundary, hours(MIDNIGHT, 4));
        let audits = harness.world.get::<ContentAudits>(player).unwrap();
        assert_eq!(audits.month, 2026 * 12 + 11);

        let envelope = harness.snapshot();
        let harness = Harness::restored(&envelope, hours(NOW, 24), false);
        let refresh = PlayerEventKind::DailyRefresh { boundaries: 1 };
        assert!(harness.events().contains(&refresh));
    }

    #[test]
    fn the_boundary_timer_refreshes_a_player_who_stays_online() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let full_resin = ItemCount {
            item: Currency::Resin.item_id(),
            count: ResinRules::default().regen_cap,
        };
        let reason = ActionReasonType::GM.into();
        crate::item::grant(&mut harness.world, player, &[full_resin], reason);
        harness
            .world
            .get_mut::<ResinRecord>(player)
            .unwrap()
            .bought_today = 3;
        harness.settle();
        harness.sent();
        harness.set_now(hours(MIDNIGHT, 28));
        fire_due(&mut harness.world, &mut |_| {});
        harness.settle();

        let refreshes = harness
            .events()
            .into_iter()
            .filter(|kind| matches!(kind, PlayerEventKind::DailyRefresh { .. }))
            .count();
        assert_eq!(refreshes, 1);
        let sent = harness.sent();
        let kinds: Vec<_> = sent.iter().map(|packet| packet.kind()).collect();
        assert_eq!(
            kinds,
            [
                MessageKind::ResinChangeNotify,
                MessageKind::ServerTimeNotify
            ]
        );
        let change = ResinChangeNotify::try_from(sent[0].clone()).unwrap();
        assert_eq!((change.cur_value, change.cur_buy_count), (200, 0));
        assert!(next_deadline(&harness.world) == Some(hours(MIDNIGHT, 52)));
    }

    #[test]
    fn a_login_in_a_new_month_resets_the_submit_counts() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let mut audits = harness.world.get_mut::<ContentAudits>(player).unwrap();
        audits.month = 2026 * 12 + 10;
        audits.nickname.submit_count = 3;
        audits.signature.submit_count = 2;
        let october = hours(MIDNIGHT, 4 - 30 * 24);
        harness
            .world
            .entity_mut(player)
            .insert(DailyReset { last_boundary: october });
        let envelope = harness.snapshot();

        let harness = Harness::restored(&envelope, NOW, false);
        let audits = harness.world.get::<ContentAudits>(harness.player).unwrap();
        assert_eq!(audits.month, 2026 * 12 + 11);
        assert_eq!(audits.nickname.submit_count, 0);
        assert_eq!(audits.signature.submit_count, 0);
    }

    #[test]
    fn a_waiting_audit_auto_passes_at_a_boundary_while_online() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        harness.world.resource_mut::<AuditRules>().enabled = true;
        let kind = AuditKind::Nickname;
        audit::submit(&mut harness.world, player, kind, "Lumine", NOW).unwrap();
        harness.settle();

        harness.set_now(hours(MIDNIGHT, 4 + 4 * 24));
        fire_due(&mut harness.world, &mut |_| {});
        harness.settle();
        let profile = harness.world.get::<Profile>(player).unwrap();
        assert_eq!(profile.nickname, "Lumine");
    }

    #[test]
    fn local_month_follows_the_zone() {
        let utc = DailyRules::default();
        assert_eq!(local_month(NOW, utc), 2026 * 12 + 11);
        let new_year_utc = UnixMillis(1_798_761_600_000);
        assert_eq!(local_month(new_year_utc, utc), 2027 * 12 + 1);
        let behind = DailyRules {
            reset_hour: 4,
            timezone: "Etc/GMT+1".parse().unwrap(),
        };
        assert_eq!(local_month(new_year_utc, behind), 2026 * 12 + 12);
    }
}
