//! The player's birthday: official `tryGrantBirthdayBenefit`'s mail and `is_login_on_birthday_`.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::ActionReasonType;
use open_shen_resources::{ResourcePack, effective_birthday_mail, reward};
use open_shen_types::{ItemLimitType, TimeZone, Uid, UnixMillis};
use tracing::{error, warn};

use super::daily::{DailyRules, local_date};
use super::profile::{Birthday, Profile};
use crate::avatar::fetter::{self, FetterFact};
use crate::event::{PlayerEvent, PlayerEventKind};
use crate::intent::{MailAttachment, MailContent, MailImportance, OutgoingMail, SendKeyedMail};

/// Player entity: official `last_grant_benefit_year_`, the calendar year last mailed, 0 never.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BirthdayBenefit {
    pub last_year: u32,
}

/// Runtime only: official `birthday_timer_`, set for midnight when tomorrow is the birthday.
#[derive(Component)]
struct BirthdayTimer(TimerId);

/// Official `is_login_on_birthday_`: a login, reset or birthday set on the day marks it for good.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LoginOnBirthday;

pub(crate) fn register(registrar: &mut Registrar) {
    registrar.on_player(PlayerPhase::Login, try_grant);
    registrar.on_event::<PlayerEvent>(on_player_event);
}

/// Official `isTodayBirthday(false)`: a Feb 29 birthday falls on Feb 28 in a common year.
pub(crate) fn is_birthday(birthday: Birthday, (year, month, day): (i64, u32, u32)) -> bool {
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let falls_back = !leap && (birthday.month(), birthday.day()) == (2, 29);
    (birthday.month(), birthday.day()) == (month, day) || falls_back && (month, day) == (2, 28)
}

/// Official `onDailyRefresh`.
fn on_player_event(world: &mut World, event: &PlayerEvent) {
    if matches!(event.kind, PlayerEventKind::DailyRefresh { .. }) {
        try_grant(world, event.player);
    }
}

/// Official `onLogin` and `onDailyRefresh`; also run by `SetPlayerBirthdayReq` (`setBirthday`).
pub(crate) fn try_grant(world: &mut World, player: Entity) {
    let profile = world.get::<Profile>(player);
    let Some(birthday) = profile.and_then(|profile| profile.birthday) else {
        return;
    };
    let rules = *world.resource::<DailyRules>();
    let now = world.resource::<WallClock>().now();
    if !is_birthday(birthday, local_date(now, rules)) {
        return arm_midnight(world, player, birthday, now, rules);
    }

    mark_login_on_birthday(world, player);
    grant_benefit(world, player, birthday);
}

/// Official `onBirthdayTimer`: the mail alone, `LoginOnBirthday` waits for a login or reset.
fn on_midnight(world: &mut World, fired: Fired) {
    let player = fired.owner;
    let profile = world.get::<Profile>(player);
    let Some(birthday) = profile.and_then(|profile| profile.birthday) else {
        return;
    };
    let rules = *world.resource::<DailyRules>();
    let now = world.resource::<WallClock>().now();
    if is_birthday(birthday, local_date(now, rules)) {
        grant_benefit(world, player, birthday);
    }
}

/// Official `tryGrantBirthdayBenefit`: this year's mail, once.
fn grant_benefit(world: &mut World, player: Entity, birthday: Birthday) {
    let rules = *world.resource::<DailyRules>();
    let now = world.resource::<WallClock>().now();
    let year = u32::try_from(local_date(now, rules).0).unwrap_or(0);
    let benefit = world.get::<BirthdayBenefit>(player);
    if benefit.is_some_and(|benefit| benefit.last_year == year) {
        return;
    }
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };

    let data = world.resource::<GameData>().0.clone();
    let Some(mail) = birthday_mail(&data, now, rules.timezone, birthday) else {
        return;
    };
    let key = birthday_mail_key(uid, year);
    request(world, SendKeyedMail { to: uid, mail, key });
    world
        .entity_mut(player)
        .insert(BirthdayBenefit { last_year: year });
}

/// Official `isTimeBirthday(now + 1 day)`: the next local midnight runs `on_midnight`.
fn arm_midnight(
    world: &mut World,
    player: Entity,
    birthday: Birthday,
    now: UnixMillis,
    rules: DailyRules,
) {
    let tomorrow = rules.timezone.local_day(now, 0) + 1;
    let midnight = rules.timezone.day_start(tomorrow, 0);
    if !is_birthday(birthday, local_date(midnight, rules)) {
        return;
    }

    if let Some(BirthdayTimer(id)) = world.entity_mut(player).take::<BirthdayTimer>() {
        cancel(world, id);
    }
    let spec = TimerSpec {
        clock: Clock::Wall,
        delay: midnight.saturating_since(now),
        repeat: Repeat::Once,
        owner: player,
        callback: on_midnight,
        payload: 0,
    };
    match schedule(world, spec) {
        Ok(id) => {
            world.entity_mut(player).insert(BirthdayTimer(id));
        }
        Err(error) => error!("birthday timer for {player} not scheduled: {error}"),
    }
}

/// Official `checkRefreshLoginOnBirthday`; the first mark rechecks the birthday fetter entries.
fn mark_login_on_birthday(world: &mut World, player: Entity) {
    if world.get::<LoginOnBirthday>(player).is_some() {
        return;
    }

    world.entity_mut(player).insert(LoginOnBirthday);
    fetter::refresh_related(world, player, FetterFact::PlayerBirthday);
}

/// One per player and year, so a mail replayed before its year is saved lands once.
fn birthday_mail_key(uid: Uid, year: u32) -> u64 {
    (u64::from(uid.0) << 32) | u64::from(year)
}

/// The row in effect at `now`, its reward attached and the birthday as its arguments.
fn birthday_mail(
    data: &ResourcePack,
    now: UnixMillis,
    zone: TimeZone,
    birthday: Birthday,
) -> Option<OutgoingMail> {
    let rows = &data.drops().birthday_mails;
    let Some(row) = effective_birthday_mail(rows, now, zone) else {
        warn!("no birthday mail is in effect, none sent");
        return None;
    };
    let items = reward::items(data, row.reward_id)
        .inspect_err(|error| warn!("birthday mail {} not sent: {error}", row.mail_id))
        .ok()?;

    let items = items.into_iter().map(|line| MailAttachment {
        item: line.item,
        count: line.count,
        level: 0,
        promote_level: 0,
    });
    let content = MailContent::Template {
        config_id: row.mail_id,
        arguments: vec![birthday.month().to_string(), birthday.day().to_string()],
    };
    Some(OutgoingMail {
        content,
        items: items.collect(),
        expire_days: None,
        importance: MailImportance::Normal,
        reason: ActionReasonType::GRANT_BIRTHDAY_BENEFIT,
        item_limit: ItemLimitType::BIRTHDAY_BENEFIT,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::basic::profile::on_set_birthday;
    use crate::basic::testing::{BIRTHDAY_MAIL, BIRTHDAY_REWARD_ITEM, Harness, NOW, UID};
    use open_shen_proto::game::{Birthday as BirthdayProto, SetPlayerBirthdayReq};

    const DAY_MS: u64 = 86_400_000;
    const YEAR_MS: u64 = 365 * DAY_MS;
    const HOUR_MS: u64 = 3_600_000;
    /// 2026-11-19 00:00 UTC.
    const NEXT_MIDNIGHT: UnixMillis = UnixMillis(NOW.0 + 12 * HOUR_MS);

    fn birthday_mail(month: u32, day: u32, year: u32) -> SendKeyedMail {
        let content = MailContent::Template {
            config_id: BIRTHDAY_MAIL,
            arguments: vec![month.to_string(), day.to_string()],
        };
        let item = MailAttachment {
            item: BIRTHDAY_REWARD_ITEM,
            count: 1,
            level: 0,
            promote_level: 0,
        };
        let mail = OutgoingMail {
            content,
            items: vec![item],
            expire_days: None,
            importance: MailImportance::Normal,
            reason: ActionReasonType::GRANT_BIRTHDAY_BENEFIT,
            item_limit: ItemLimitType::BIRTHDAY_BENEFIT,
        };
        SendKeyedMail {
            to: UID,
            mail,
            key: birthday_mail_key(UID, year),
        }
    }

    fn set_birthday(harness: &mut Harness, month: u32, day: u32) {
        let ctx = harness.ctx();
        let birthday = BirthdayProto {
            month,
            day,
            ..BirthdayProto::default()
        };
        let req = SetPlayerBirthdayReq {
            birthday: Some(birthday),
            ..SetPlayerBirthdayReq::default()
        };
        on_set_birthday(&mut harness.world, &ctx, req);
    }

    fn last_year(harness: &Harness) -> Option<u32> {
        let benefit = harness.world.get::<BirthdayBenefit>(harness.player);
        benefit.map(|benefit| benefit.last_year)
    }

    #[test]
    fn a_birthday_set_on_the_day_is_mailed_once_that_year() {
        let mut harness = Harness::spawned();

        set_birthday(&mut harness, 11, 18);

        assert_eq!(harness.keyed_posted(), [birthday_mail(11, 18, 2026)]);
        assert_eq!(last_year(&harness), Some(2026));
        harness.login();
        assert!(harness.keyed_posted().is_empty());
    }

    #[test]
    fn a_login_on_the_birthday_mails_it_and_the_next_year_mails_it_again() {
        let mut harness = Harness::spawned();
        set_birthday(&mut harness, 11, 19);
        assert!(harness.keyed_posted().is_empty());

        harness.set_now(UnixMillis(NOW.0 + DAY_MS));
        harness.login();
        assert_eq!(harness.keyed_posted(), [birthday_mail(11, 19, 2026)]);

        harness.set_now(UnixMillis(NOW.0 + DAY_MS + YEAR_MS));
        harness.login();
        assert_eq!(harness.keyed_posted(), [birthday_mail(11, 19, 2027)]);
        assert_eq!(last_year(&harness), Some(2027));
    }

    #[test]
    fn the_daily_refresh_on_the_birthday_mails_it() {
        let mut harness = Harness::spawned();
        set_birthday(&mut harness, 11, 19);
        harness.set_now(UnixMillis(NOW.0 + DAY_MS));
        let event = PlayerEvent {
            uid: UID,
            player: harness.player,
            kind: PlayerEventKind::DailyRefresh { boundaries: 1 },
        };

        on_player_event(&mut harness.world, &event);

        assert_eq!(harness.keyed_posted(), [birthday_mail(11, 19, 2026)]);
    }

    fn fire_at(harness: &mut Harness, at: UnixMillis) {
        harness.set_now(at);
        fire_due(&mut harness.world, &mut |_| {});
        harness.settle();
    }

    #[test]
    fn a_player_online_across_midnight_into_the_birthday_is_mailed_at_midnight() {
        let mut harness = Harness::spawned();
        set_birthday(&mut harness, 11, 19);
        assert!(harness.keyed_posted().is_empty());

        fire_at(&mut harness, NEXT_MIDNIGHT);

        assert_eq!(harness.keyed_posted(), [birthday_mail(11, 19, 2026)]);
    }

    #[test]
    fn the_midnight_mail_leaves_the_birthday_login_mark_to_the_next_login() {
        let mut harness = Harness::spawned();
        set_birthday(&mut harness, 11, 19);
        let player = harness.player;

        fire_at(&mut harness, NEXT_MIDNIGHT);
        assert_eq!(harness.keyed_posted(), [birthday_mail(11, 19, 2026)]);
        assert!(harness.world.get::<LoginOnBirthday>(player).is_none());
        harness.login();

        assert!(harness.world.get::<LoginOnBirthday>(player).is_some());
        assert!(harness.keyed_posted().is_empty());
    }

    fn midnight_timer(harness: &Harness) -> TimerId {
        harness
            .world
            .get::<BirthdayTimer>(harness.player)
            .unwrap()
            .0
    }

    #[test]
    fn a_second_login_the_day_before_replaces_the_midnight_timer() {
        let mut harness = Harness::spawned();
        set_birthday(&mut harness, 11, 19);
        let first = midnight_timer(&harness);

        harness.login();

        assert_ne!(midnight_timer(&harness), first);
        assert!(!cancel(&mut harness.world, first));
    }

    #[test]
    fn a_login_the_day_before_sets_the_midnight_mail() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let mut profile = harness.world.get_mut::<Profile>(player).unwrap();
        profile.birthday = Some(Birthday::new(11, 19).unwrap());
        harness.login();

        fire_at(&mut harness, NEXT_MIDNIGHT);

        assert_eq!(harness.keyed_posted(), [birthday_mail(11, 19, 2026)]);
    }

    #[test]
    fn the_reset_the_day_before_sets_the_midnight_mail_and_none_comes_earlier() {
        let mut harness = Harness::spawned();
        set_birthday(&mut harness, 11, 20);

        fire_at(&mut harness, NEXT_MIDNIGHT);
        assert!(harness.keyed_posted().is_empty());
        fire_at(&mut harness, UnixMillis(NEXT_MIDNIGHT.0 + 4 * HOUR_MS));
        fire_at(&mut harness, UnixMillis(NEXT_MIDNIGHT.0 + DAY_MS));

        assert_eq!(harness.keyed_posted(), [birthday_mail(11, 20, 2026)]);
    }

    #[test]
    fn a_birthday_mail_replayed_before_its_year_is_saved_carries_the_same_key() {
        let mut harness = Harness::spawned();
        set_birthday(&mut harness, 11, 18);
        let first = harness.keyed_posted();
        assert_eq!(first.len(), 1);

        let player = harness.player;
        harness
            .world
            .entity_mut(player)
            .insert(BirthdayBenefit::default());
        harness.login();

        assert_eq!(harness.keyed_posted(), first);
    }

    fn logged_in_on_birthday(harness: &Harness) -> bool {
        let player = harness.player;
        harness.world.get::<LoginOnBirthday>(player).is_some()
    }

    #[test]
    fn a_login_on_the_birthday_marks_it_for_good() {
        let mut harness = Harness::spawned();
        set_birthday(&mut harness, 11, 19);
        harness.login();
        assert!(!logged_in_on_birthday(&harness));

        harness.set_now(UnixMillis(NOW.0 + DAY_MS));
        harness.login();
        assert!(logged_in_on_birthday(&harness));

        harness.set_now(UnixMillis(NOW.0 + 2 * DAY_MS));
        harness.login();
        assert!(logged_in_on_birthday(&harness));
    }

    #[test]
    fn a_birthday_set_on_the_day_marks_it() {
        let mut harness = Harness::spawned();

        set_birthday(&mut harness, 11, 18);

        assert!(logged_in_on_birthday(&harness));
    }

    #[test]
    fn birthday_mail_keys_differ_per_player_and_year() {
        let key = birthday_mail_key(UID, 2026);

        assert_ne!(key, 0);
        assert_ne!(key, birthday_mail_key(Uid(UID.0 + 1), 2026));
        assert_ne!(key, birthday_mail_key(UID, 2027));
    }

    #[test]
    fn a_feb_29_birthday_falls_on_feb_28_in_a_common_year_only() {
        let leap_day = Birthday::new(2, 29).unwrap();

        assert!(is_birthday(leap_day, (2027, 2, 28)));
        assert!(!is_birthday(leap_day, (2028, 2, 28)));
        assert!(is_birthday(leap_day, (2028, 2, 29)));
        assert!(!is_birthday(Birthday::new(3, 1).unwrap(), (2027, 2, 28)));
    }

    #[test]
    fn no_mail_goes_out_without_a_birthday() {
        let mut harness = Harness::spawned();

        try_grant(&mut harness.world, harness.player);

        assert!(harness.keyed_posted().is_empty());
        assert!(harness.posted().is_empty());
        assert_eq!(last_year(&harness), Some(0));
    }
}
